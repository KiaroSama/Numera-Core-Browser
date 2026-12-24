#![forbid(unsafe_code)]

use core_client::{CoreClient, CredentialRef, LocalEndpoint};
use core_contracts::{
    AutomationAttachRequest, ErrorEnvelope, LaunchPlan, LaunchSnapshot, OperationAccepted,
    OperationView, PackageRequest, ProfileRegistration, SessionLaunchRequest, SessionView,
    SuccessEnvelope,
};
use core_daemon::{
    ipc::{Authentication, PrincipalRole, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    ErrorCode, OperationId, OperationState, PackageDigest, ProfileId, RequestId, ResourceGrantRef,
    SessionLifecycle,
};
use core_profiles::{ProfileLockRecord, read_profile_lock};
use engine_chromium::{AutomationAttachment, AutomationProtocol, validate_automation_endpoint_url};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    task::JoinHandle,
    time::{sleep, timeout},
};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const ADMIN: &str = "admin";
const ADMIN_TOKEN: &str = "fixture-only-manager-admin-bearer-2026-test";
const USER_TOKEN: &str = "fixture-only-manager-session-bearer-2026-test";

struct Harness {
    _temp: TempDir,
    root: PathBuf,
    daemon: Arc<DaemonService>,
    endpoint: LocalEndpoint,
    server: JoinHandle<io::Result<()>>,
}

impl Harness {
    fn start() -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = fs::canonicalize(temp.path())?;
        let auth = Authentication::with_principals(&[
            (ADMIN, ADMIN_TOKEN, PrincipalRole::Admin),
            ("session-user", USER_TOKEN, PrincipalRole::SessionClient),
        ])?;
        let (engine_host_bin, engine_host_prefix_args) = worker_bin()?;
        let daemon = Arc::new(DaemonService::new(
            Journal::open(&root.join("journal.sqlite"))?,
            DaemonConfig {
                profile_root: root.clone(),
                engine_host_bin,
                engine_host_prefix_args,
                test_worker: true,
                chromium_bin: None,
                chromium_digest: Some(PackageDigest::parse(format!("sha256:{}", "4".repeat(64)))?),
                grants: BTreeMap::new(),
            },
        ));
        let endpoint = endpoint(&root);
        let address = endpoint.as_str().to_owned();
        let service = Arc::clone(&daemon);
        let server = tokio::spawn(async move { serve(&address, auth, service).await });
        Ok(Self {
            _temp: temp,
            root,
            daemon,
            endpoint,
            server,
        })
    }

    async fn connect(&self, token: &str) -> TestResult<CoreClient> {
        timeout(Duration::from_secs(5), async {
            loop {
                if self.server.is_finished() {
                    return Err(
                        io::Error::other("Daemon stopped before accepting local IPC.").into(),
                    );
                }
                match CoreClient::connect(self.endpoint.clone(), CredentialRef::new(token.into())?)
                    .await
                {
                    Ok(client) => return Ok(client),
                    Err(error) if error.code == ErrorCode::UnsupportedCapability => {
                        sleep(Duration::from_millis(20)).await
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        })
        .await?
    }

    fn profile_dir(&self, profile: &ProfileId) -> PathBuf {
        self.root.join(profile.as_str()).join("data")
    }

    fn worker(&self, profile: &ProfileId) -> TestResult<ProfileLockRecord> {
        let lock = read_profile_lock(&self.profile_dir(profile))?
            .ok_or_else(|| io::Error::other("Expected a profile worker lease."))?;
        assert!(lock.pid > 0);
        assert_eq!(
            self.daemon.sessions.reconcile(&lock.session_id)?.lifecycle,
            SessionLifecycle::Running
        );
        Ok(lock)
    }

    async fn stop(
        &self,
        client: &mut CoreClient,
        profile: &ProfileId,
        worker: &ProfileLockRecord,
    ) -> TestResult {
        let id = worker.session_id.clone();
        let accepted: OperationAccepted = decode(client.stop_session(id, "graceful").await)?;
        let operation = operation(client, accepted.operation_id).await?;
        assert_eq!(operation.state, OperationState::Succeeded);
        assert_eq!(
            session(client, worker.session_id.clone()).await?.lifecycle,
            SessionLifecycle::Stopped
        );
        assert!(read_profile_lock(&self.profile_dir(profile))?.is_none());
        Ok(())
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
        self.daemon.reap_test_workers();
    }
}

fn prefix_for(path: &Path) -> Vec<String> {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("Numera-Browser-core-cli"))
    {
        vec!["__engine-host".into()]
    } else {
        Vec::new()
    }
}

fn worker_bin() -> TestResult<(PathBuf, Vec<String>)> {
    if let Some(path) = std::env::var_os("NUMERA_CORE_MULTI_CALL_BIN")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    let exe = std::env::current_exe()?;
    let cli_name = format!("Numera-Browser-core-cli{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = exe
        .ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join(&cli_name))
        .find(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    if let Some(path) = std::env::var_os("CARGO_BIN_EXE_numera-core-engine-host")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    Err(
        io::Error::other("Build Numera-Browser-core-cli before running Manager acceptance tests.")
            .into(),
    )
}

fn loopback_socket_addr(authority: &str) -> TestResult<std::net::SocketAddr> {
    let addr: std::net::SocketAddr = authority.parse()?;
    if !addr.ip().is_loopback() {
        return Err(io::Error::other("Expected a loopback test socket address.").into());
    }
    Ok(addr)
}

fn contained_file(root: &Path, relative: &str) -> TestResult<PathBuf> {
    let mut candidate = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.contains(['\\', ':'])
            || part.chars().any(char::is_control)
        {
            return Err(io::Error::other("Unsafe relative path in test bundle.").into());
        }
        candidate.push(part);
    }
    let canon_root = root.canonicalize()?;
    let canon_file = candidate.canonicalize()?;
    if !canon_file.starts_with(&canon_root) || !canon_file.is_file() {
        return Err(io::Error::other("Bundle file escapes repository root.").into());
    }
    Ok(canon_file)
}

fn decode<T>(reply: Result<SuccessEnvelope, ErrorEnvelope>) -> TestResult<T>
where
    T: for<'de> serde::Deserialize<'de>,
{
    Ok(serde_json::from_value(result(reply)?)?)
}

fn result(reply: Result<SuccessEnvelope, ErrorEnvelope>) -> Result<Value, Box<dyn Error>> {
    Ok(reply.map_err(|failure| failure.error)?.result)
}

fn endpoint(root: &Path) -> LocalEndpoint {
    #[cfg(windows)]
    {
        let _ = root;
        LocalEndpoint::new(format!(r"\\.\pipe\numera-manager-test-{}", Uuid::new_v4()))
    }
    #[cfg(unix)]
    LocalEndpoint::new(root.join("daemon.sock").to_string_lossy().into_owned())
}

async fn register(client: &mut CoreClient) -> TestResult<ProfileId> {
    let profile_id = ProfileId::new_v4();
    client
        .register_profile(ProfileRegistration {
            profile_id: profile_id.clone(),
            resource_grant: ResourceGrantRef::parse(profile_id.as_str())?,
        })
        .await
        .map_err(|reply| reply.error)?;
    Ok(profile_id)
}

async fn launch_request(
    client: &mut CoreClient,
    profile: &ProfileId,
) -> TestResult<SessionLaunchRequest> {
    let snapshot: LaunchSnapshot = serde_json::from_value(json!({
        "profile_id": profile, "launch_id": Uuid::new_v4(), "idempotency_key": Uuid::new_v4(), "authority_ref": ADMIN,
        "engine": "chromium", "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": {"schema_revision": 1, "seed": "ab".repeat(32), "strict": false}, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.0.0", "mode": "dark"}, "website_appearance": "light",
        "resource_grant": profile, "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    }))?;
    let plan: LaunchPlan = decode(client.plan(snapshot.clone()).await)?;
    Ok(SessionLaunchRequest {
        snapshot,
        plan_digest: plan.plan_digest,
    })
}

async fn operation(client: &mut CoreClient, id: OperationId) -> TestResult<OperationView> {
    decode(client.get_operation(id).await)
}

async fn session(client: &mut CoreClient, id: core_domain::SessionId) -> TestResult<SessionView> {
    decode(client.get_session(id).await)
}

async fn sessions(client: &mut CoreClient) -> TestResult<Vec<SessionView>> {
    decode(client.list_sessions(None).await)
}

#[tokio::test]
async fn contract_major_mismatch_refuses_spawn() -> TestResult {
    let harness = Harness::start()?;
    let mut valid = harness.connect(ADMIN_TOKEN).await?;
    let profile = register(&mut valid).await?;
    let rejected = CoreClient::connect_with_range(
        harness.endpoint.clone(),
        CredentialRef::new(ADMIN_TOKEN.into())?,
        1,
        1,
    )
    .await;
    assert!(matches!(rejected, Err(error) if error.code == ErrorCode::ProtocolMismatch));
    assert!(sessions(&mut valid).await?.is_empty());
    assert!(harness.daemon.sessions.reconcile_all()?.is_empty());
    assert!(read_profile_lock(&harness.profile_dir(&profile))?.is_none());
    Ok(())
}

#[tokio::test]
async fn manager_lost_reply_reconciles_operation() -> TestResult {
    let harness = Harness::start()?;
    let mut manager = harness.connect(ADMIN_TOKEN).await?;
    let profile = register(&mut manager).await?;
    let request = launch_request(&mut manager, &profile).await?;
    let request_id = RequestId::new_v4();
    // Keep the first reply only as a test witness; the reconnecting manager does not use it.
    let first: OperationAccepted = decode(
        manager
            .launch_with_request_id(request_id.clone(), request.clone())
            .await,
    )?;
    manager.disconnect();
    let before = harness.worker(&profile)?;
    let mut manager = harness.connect(ADMIN_TOKEN).await?;
    let replay: OperationAccepted =
        decode(manager.launch_with_request_id(request_id, request).await)?;
    let recovered = operation(&mut manager, replay.operation_id).await?;
    assert_eq!(recovered.operation_id, first.operation_id);
    assert_eq!(recovered.state, OperationState::Succeeded);
    let observed = session(&mut manager, before.session_id.clone()).await?;
    assert_eq!(observed.session_id, before.session_id);
    assert_eq!(observed.lifecycle, SessionLifecycle::Running);
    assert_eq!(sessions(&mut manager).await?, vec![observed]);
    assert_eq!(harness.worker(&profile)?, before);
    harness.stop(&mut manager, &profile, &before).await
}

#[tokio::test]
async fn manager_restart_reconnects_manual_session() -> TestResult {
    let harness = Harness::start()?;
    let mut standalone = harness.connect(ADMIN_TOKEN).await?;
    let profile = register(&mut standalone).await?;
    let request = launch_request(&mut standalone, &profile).await?;
    standalone
        .launch(request)
        .await
        .map_err(|reply| reply.error)?;
    let before = harness.worker(&profile)?;
    standalone.disconnect();
    let mut manager = harness.connect(ADMIN_TOKEN).await?;
    let observed = session(&mut manager, before.session_id.clone()).await?;
    assert_eq!(observed.session_id, before.session_id);
    assert_eq!(observed.profile_id, profile);
    assert_eq!(observed.lifecycle, SessionLifecycle::Running);
    assert_eq!(sessions(&mut manager).await?, vec![observed.clone()]);
    let attached: SessionView = decode(
        manager
            .attach_session(before.session_id.clone(), "observe")
            .await,
    )?;
    assert_eq!(attached, observed);
    assert_eq!(harness.worker(&profile)?, before);
    harness.stop(&mut manager, &profile, &before).await
}

#[tokio::test]
async fn unprivileged_session_cannot_install_package() -> TestResult {
    let harness = Harness::start()?;
    let mut admin = harness.connect(ADMIN_TOKEN).await?;
    let before = result(admin.list_engines().await)?;
    assert!(before.as_array().is_some_and(|engines| !engines.is_empty()));
    let mut user = harness.connect(USER_TOKEN).await?;
    let request = PackageRequest {
        package_digest: PackageDigest::parse(format!("sha256:{}", "7".repeat(64)))?,
    };
    let denied = user.install_engine(request).await;
    assert!(matches!(denied, Err(reply) if reply.error.code == ErrorCode::AuthorizationDenied));
    assert_eq!(result(user.list_engines().await)?, before);
    assert_eq!(result(admin.list_engines().await)?, before);
    assert!(sessions(&mut user).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn automation_attach_never_puts_credentials_in_url() -> TestResult {
    let harness = Harness::start()?;
    let mut manager = harness.connect(ADMIN_TOKEN).await?;
    let profile = register(&mut manager).await?;
    let request = launch_request(&mut manager, &profile).await?;
    manager.launch(request).await.map_err(|reply| reply.error)?;
    let worker = harness.worker(&profile)?;
    let attachment: AutomationAttachment = decode(
        manager
            .attach_automation(AutomationAttachRequest {
                session_id: worker.session_id.clone(),
                protocol: "cdp".into(),
                client_version: "playwright-cdp-1.50".into(),
                access_scope: "session_control".into(),
            })
            .await,
    )?;
    assert_eq!(attachment.protocol, AutomationProtocol::Cdp);
    validate_automation_endpoint_url(&attachment.endpoint_url)?;
    let url = attachment.endpoint_url.to_ascii_lowercase();
    for forbidden in ["@", "token", "key", "secret", "#"] {
        assert!(
            !url.contains(forbidden),
            "Credential marker in automation endpoint."
        );
    }
    assert!(
        attachment
            .attachment_ref
            .as_str()
            .starts_with("numera-attachment:")
    );
    assert!(!attachment.fidelity_note.trim().is_empty());
    let authority = attachment
        .endpoint_url
        .strip_prefix("http://")
        .or_else(|| attachment.endpoint_url.strip_prefix("ws://"))
        .and_then(|url| url.split_once('/').map(|(authority, _)| authority))
        .ok_or_else(|| io::Error::other("Missing automation listener address."))?;
    assert_ne!(
        authority,
        worker.control_endpoint.trim_start_matches("tcp://")
    );
    let bearer = harness
        .daemon
        .broker_token_for_ref(ADMIN, &worker.session_id, &attachment.attachment_ref)
        .ok_or_else(|| {
            io::Error::other("The automation credential reference was not registered.")
        })?;
    assert!(!attachment.endpoint_url.contains(&bearer));
    assert!(
        harness
            .daemon
            .broker_token_for_ref(
                "session-user",
                &worker.session_id,
                &attachment.attachment_ref
            )
            .is_none()
    );
    let (status, _) = automation_http(authority, None).await?;
    assert_eq!(status, "HTTP/1.1 401 Unauthorized");
    let (status, body) = automation_http(authority, Some(&bearer)).await?;
    assert_eq!(status, "HTTP/1.1 200 OK");
    let report: Value = serde_json::from_str(&body)?;
    assert_eq!(
        report["session_id"].as_str(),
        Some(worker.session_id.as_str())
    );
    harness.stop(&mut manager, &profile, &worker).await?;
    assert!(
        harness
            .daemon
            .broker_token_for_ref(ADMIN, &worker.session_id, &attachment.attachment_ref)
            .is_none()
    );
    let loopback = loopback_socket_addr(authority)?;
    timeout(Duration::from_secs(3), async {
        loop {
            match TcpStream::connect(loopback).await {
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    return Ok::<_, io::Error>(());
                }
                Err(error) => return Err(error),
                Ok(_) => sleep(Duration::from_millis(20)).await,
            }
        }
    })
    .await??;
    Ok(())
}

async fn automation_http(authority: &str, bearer: Option<&str>) -> TestResult<(String, String)> {
    let loopback = loopback_socket_addr(authority)?;
    let response = timeout(Duration::from_secs(3), async {
        let mut stream = TcpStream::connect(loopback).await?;
        let mut request =
            format!("GET /json/version HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
        if let Some(bearer) = bearer {
            request.push_str(&format!("Authorization: Bearer {bearer}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut response = String::new();
        stream.take(8193).read_to_string(&mut response).await?;
        Ok::<_, io::Error>(response)
    })
    .await??;
    assert!(
        response.len() <= 8192,
        "Automation discovery response exceeds bound."
    );
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| io::Error::other("Malformed automation discovery response."))?;
    let status = headers
        .lines()
        .next()
        .ok_or_else(|| io::Error::other("Missing HTTP status."))?;
    Ok((status.into(), body.into()))
}

#[test]
fn conformance_bundle_verifies_exact_revision() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let contract = "contracts/ncb-2";
    let bundle: Value = serde_json::from_slice(&fs::read(
        root.join(contract).join("conformance/bundle.json"),
    )?)?;
    assert_eq!(bundle["namespace"], "numera.core");
    assert_eq!(bundle["wire_major"], 2);
    assert_eq!(bundle["schema_revision"], 1);
    for client in ["cli", "gui", "manager"] {
        assert_eq!(bundle["compatible_client_ranges"][client], "2.1");
    }
    let files: BTreeMap<String, String> = serde_json::from_value(bundle["files"].clone())?;
    let mut expected = vec![format!("{contract}/theme-tokens-v1.json")];
    for dir in ["schemas", "fixtures/positive", "fixtures/negative"] {
        let relative = format!("{contract}/{dir}");
        let before = expected.len();
        for entry in fs::read_dir(root.join(&relative))? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|ext| ext == "json") {
                assert!(
                    entry.file_type()?.is_file(),
                    "Contract entry is not a regular file."
                );
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| io::Error::other("Invalid contract file name."))?;
                expected.push(format!("{relative}/{name}"));
            }
        }
        assert!(
            expected.len() > before,
            "Contract directory is empty: {dir}"
        );
    }
    expected.sort_unstable();
    assert!(
        files.keys().eq(expected.iter()),
        "Bundle lists the wrong contract files."
    );
    let mut bundle_hash = Sha256::new();
    for (path, checksum) in &files {
        let safe_path = contained_file(&root, path)?;
        let actual = hex::encode(Sha256::digest(fs::read(safe_path)?));
        assert_eq!(actual, *checksum, "Contract checksum mismatch: {path}");
        bundle_hash.update(format!("{path}:{actual}\n"));
    }
    assert_eq!(bundle["bundle_digest"], hex::encode(bundle_hash.finalize()));
    Ok(())
}
