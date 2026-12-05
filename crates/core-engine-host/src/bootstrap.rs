//! Bounded worker configuration received once through private stdin.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::{Read, Write},
    path::Path,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use core_contracts::ProxySpec;
use core_domain::{EngineFamily, SessionId};
use core_network::{
    CredentialLease, MemoryCredentialStore, PreparedNetwork, ProtectedCredential,
    UnencryptedAuthPolicy, prepare_network, validate_proxy_spec,
};
use engine_firefox::{FirefoxPrefValue, launch::validate_firefox_env, render_user_js};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use zeroize::{Zeroize, Zeroizing};

pub const MAX_BOOTSTRAP_BYTES: usize = 64 * 1024;
const RELAY_PRINCIPAL: &str = "engine-host";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootstrapProxy {
    pub spec: ProxySpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

impl Eq for BootstrapProxy {}

impl fmt::Debug for BootstrapProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BootstrapProxy")
            .field("scheme", &self.spec.scheme)
            .field("username", &self.username.as_ref().map(|_| "[REDACTED]"))
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .finish_non_exhaustive()
    }
}

impl Drop for BootstrapProxy {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerBootstrap {
    pub engine_family: EngineFamily,
    #[serde(default)]
    pub startup_urls: Vec<String>,
    #[serde(default)]
    pub chromium_extra_args: Vec<String>,
    #[serde(default)]
    pub firefox_prefs: BTreeMap<String, FirefoxPrefValue>,
    #[serde(default)]
    pub firefox_env: BTreeMap<String, String>,
    #[serde(default)]
    pub chromium_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<BootstrapProxy>,
}

pub fn validate_startup_urls(urls: &[String]) -> Result<(), String> {
    engine_chromium::launch::validate_startup_urls(urls).map_err(|error| error.message)
}

pub fn validate_chromium_extra_args(args: &[String]) -> Result<(), String> {
    engine_chromium::launch::validate_chromium_extra_args(args).map_err(|error| error.message)
}

pub fn validate_bootstrap(
    bootstrap: &WorkerBootstrap,
    expected_engine: Option<EngineFamily>,
) -> Result<(), String> {
    if expected_engine.is_some_and(|engine| engine != bootstrap.engine_family) {
        return Err("Worker bootstrap engine does not match the executable.".into());
    }
    validate_startup_urls(&bootstrap.startup_urls)?;
    match bootstrap.engine_family {
        EngineFamily::Chromium => {
            if !bootstrap.firefox_prefs.is_empty() || !bootstrap.firefox_env.is_empty() {
                return Err("Chromium bootstrap cannot carry Firefox settings.".into());
            }
            validate_chromium_extra_args(&bootstrap.chromium_extra_args)?;
            engine_chromium::launch::validate_chromium_env(&bootstrap.chromium_env)
                .map_err(|error| error.message)?;
            if bootstrap.chromium_extra_args.iter().any(|arg| {
                [
                    "--proxy-server=",
                    "--proxy-bypass-list=",
                    "--host-resolver-rules=",
                ]
                .into_iter()
                .any(|prefix| arg.starts_with(prefix))
            }) {
                return Err("The worker must configure Chromium proxy switches itself.".into());
            }
        }
        EngineFamily::Firefox => {
            if !bootstrap.chromium_extra_args.is_empty() || !bootstrap.chromium_env.is_empty() {
                return Err("Firefox bootstrap cannot carry Chromium switches.".into());
            }
            if bootstrap
                .firefox_prefs
                .keys()
                .any(|key| key.to_ascii_lowercase().starts_with("network.proxy."))
            {
                return Err("The worker must configure Firefox proxy preferences itself.".into());
            }
            validate_firefox_prefs(&bootstrap.firefox_prefs)?;
            validate_firefox_env(&bootstrap.firefox_env).map_err(|error| error.message)?;
        }
    }
    if let Some(proxy) = &bootstrap.proxy {
        proxy_credentials(proxy)?;
    }
    Ok(())
}

pub fn read_bootstrap_from_reader<R: Read>(
    reader: R,
    expected_engine: Option<EngineFamily>,
) -> Result<WorkerBootstrap, String> {
    let mut data = Zeroizing::new(Vec::new());
    reader
        .take((MAX_BOOTSTRAP_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read worker bootstrap.")?;
    if data.len() > MAX_BOOTSTRAP_BYTES {
        return Err("Worker bootstrap exceeds the size limit.".into());
    }
    let bootstrap = serde_json::from_slice(&data).map_err(|_| "Invalid worker bootstrap JSON.")?;
    validate_bootstrap(&bootstrap, expected_engine)?;
    Ok(bootstrap)
}

/// Keeps the relay active while the worker blocks on its control socket.
#[derive(Debug)]
pub struct ActiveRelay {
    thread: Option<JoinHandle<()>>,
    shutdown: Option<oneshot::Sender<()>>,
    pub prepared: PreparedNetwork,
}

impl ActiveRelay {
    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for ActiveRelay {
    fn drop(&mut self) {
        if let Some(signal) = self.shutdown.take() {
            let _ = signal.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn start_bootstrap_relay(
    proxy: &BootstrapProxy,
    session_id: &SessionId,
) -> Result<ActiveRelay, String> {
    let store = MemoryCredentialStore::new();
    if let Some((secret_ref, credential)) = proxy_credentials(proxy)? {
        store
            .insert(
                CredentialLease {
                    secret_ref,
                    principal: RELAY_PRINCIPAL.into(),
                    session_id: session_id.clone(),
                },
                credential,
            )
            .map_err(|error| error.message)?;
    }
    let spec = proxy.spec.clone();
    let session_id = session_id.clone();
    let (ready, response) = mpsc::sync_channel(1);
    let (shutdown, stop) = oneshot::channel();
    let thread = thread::Builder::new()
        .name("session-relay".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(_) => {
                    let _ = ready.send(Err("Could not start the session relay runtime.".into()));
                    return;
                }
            };
            runtime.block_on(async {
                match prepare_network(
                    &spec,
                    UnencryptedAuthPolicy::Reject,
                    RELAY_PRINCIPAL,
                    session_id,
                    Arc::new(store),
                    None,
                )
                .await
                {
                    Ok(relay) => {
                        if ready.send(Ok(relay.prepared().clone())).is_ok() {
                            let _ = stop.await;
                        }
                        relay.shutdown().await;
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error.message));
                    }
                }
            });
            // A canceled platform DNS lookup may outlive its async task.
            runtime.shutdown_background();
        })
        .map_err(|_| "Could not start the session relay thread.")?;
    match response.recv() {
        Ok(Ok(prepared)) => Ok(ActiveRelay {
            thread: Some(thread),
            shutdown: Some(shutdown),
            prepared,
        }),
        failure => {
            let _ = thread.join();
            match failure {
                Ok(Err(error)) => Err(error),
                _ => Err("Session relay stopped before becoming ready.".into()),
            }
        }
    }
}

fn proxy_credentials(
    proxy: &BootstrapProxy,
) -> Result<Option<(core_domain::SecretRef, ProtectedCredential)>, String> {
    validate_proxy_spec(&proxy.spec, UnencryptedAuthPolicy::Reject)
        .map_err(|error| error.message)?;
    match (&proxy.spec.secret_ref, &proxy.username, &proxy.password) {
        (None, None, None) => Ok(None),
        (Some(reference), Some(username), Some(password)) => {
            let credential = ProtectedCredential::new(username.clone(), password.clone())
                .map_err(|error| error.message)?;
            Ok(Some((reference.clone(), credential)))
        }
        _ => Err(
            "Proxy credentials require a protected reference, username, and password together."
                .into(),
        ),
    }
}

fn validate_firefox_prefs(prefs: &BTreeMap<String, FirefoxPrefValue>) -> Result<String, String> {
    if prefs.keys().any(|key| {
        let key = key.to_ascii_lowercase();
        key.starts_with("security.")
            || key.starts_with("network.trr.")
            || (key.starts_with("devtools.")
                && key != "devtools.responsive.touchsimulation.enabled")
    }) {
        return Err("Firefox bootstrap cannot override security, remote debugging, or DNS-over-HTTPS preferences.".into());
    }
    render_user_js(prefs).map_err(|error| error.message)
}

pub fn write_firefox_user_js(
    profile_dir: &Path,
    prefs: &BTreeMap<String, FirefoxPrefValue>,
) -> Result<(), String> {
    let rendered = validate_firefox_prefs(prefs)?;
    let dest = profile_dir.join("user.js");
    let temp = profile_dir.join(format!(
        ".numera-user-js-{}.tmp",
        core_domain::RequestId::new_v4()
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut handle = options
        .open(&temp)
        .map_err(|_| "Could not stage Firefox user.js.")?;
    let result = handle
        .write_all(rendered.as_bytes())
        .and_then(|()| handle.sync_all());
    drop(handle);
    if result.and_then(|()| fs::rename(&temp, &dest)).is_err() {
        let _ = fs::remove_file(temp);
        return Err("Could not replace Firefox user.js.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_bounded_bootstrap_and_rejects_an_engine_mismatch() -> Result<(), String> {
        let bytes = br#"{"engine_family":"chromium","startup_urls":["about:blank","https://example.invalid/"]}"#;
        let bootstrap = read_bootstrap_from_reader(bytes.as_slice(), Some(EngineFamily::Chromium))?;
        assert_eq!(bootstrap.startup_urls.len(), 2);
        assert!(read_bootstrap_from_reader(bytes.as_slice(), Some(EngineFamily::Firefox)).is_err());
        assert!(
            read_bootstrap_from_reader(vec![b' '; MAX_BOOTSTRAP_BYTES + 1].as_slice(), None)
                .is_err()
        );
        let firefox = br#"{"engine_family":"firefox","firefox_prefs":{"devtools.responsive.touchSimulation.enabled":true}}"#;
        let bootstrap =
            read_bootstrap_from_reader(firefox.as_slice(), Some(EngineFamily::Firefox))?;
        assert_eq!(bootstrap.firefox_prefs.len(), 1);
        Ok(())
    }

    #[test]
    fn rejects_malicious_switches_urls_and_preferences() {
        for bytes in [
            r#"{"engine_family":"chromium","chromium_extra_args":["--no-sandbox"]}"#,
            r#"{"engine_family":"firefox","firefox_prefs":{"security.sandbox.content.level":0}}"#,
            r#"{"engine_family":"firefox","firefox_env":{"MOZ_DISABLE_CONTENT_SANDBOX":"1"}}"#,
            r#"{"engine_family":"firefox","chromium_env":{"TZ":"UTC"}}"#,
            r#"{"engine_family":"chromium","chromium_env":{"LD_PRELOAD":"/tmp/x.so"}}"#,
            r#"{"engine_family":"chromium","startup_urls":["file:///tmp/local"]}"#,
            r#"{"engine_family":"chromium","unexpected":"do not echo"}"#,
        ] {
            let failure = read_bootstrap_from_reader(bytes.as_bytes(), None).err();
            assert!(failure.is_some_and(|message| !message.contains("do not echo")));
        }
        assert!(validate_startup_urls(&vec!["about:blank".into(); 17]).is_err());
        assert!(validate_startup_urls(&["https://example.invalid/a b".into()]).is_err());
    }

    #[test]
    fn atomically_replaces_firefox_preferences() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("user.js");
        fs::write(&path, "previous")?;
        let prefs = BTreeMap::from([(
            "intl.accept_languages".into(),
            FirefoxPrefValue::Str("en-US".into()),
        )]);
        write_firefox_user_js(dir.path(), &prefs)?;
        assert_eq!(
            fs::read_to_string(path)?,
            "user_pref(\"intl.accept_languages\", \"en-US\");\n"
        );
        Ok(())
    }
}
