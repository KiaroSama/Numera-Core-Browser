use core_client::{CoreClient, CredentialRef, LocalEndpoint};
use core_contracts::{
    ErrorEnvelope, LaunchPlan, LaunchSnapshot, OperationAccepted, OperationView,
    ProfileRegistration, SessionLaunchRequest, SessionView, SuccessEnvelope,
};
use core_daemon::{
    ipc::{Authentication, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    EffectiveConfig, ErrorCode, IdentitySeed, OperationState, PackageDigest, ProfileId,
    ResourceGrantRef, SessionId, SessionLifecycle,
};
use core_identity::EffectiveIdentity;
use core_profiles::{ProfileLockRecord, read_profile_lock};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};
use uuid::Uuid;

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const PRINCIPAL: &str = "local";
const TOKEN: &str = "fixture-only-identity-daemon-bearer-2026-test";

pub(crate) struct Harness {
    _temp: tempfile::TempDir,
    root: PathBuf,
    daemon: Arc<DaemonService>,
    endpoint: LocalEndpoint,
    server: JoinHandle<io::Result<()>>,
}

impl Harness {
    pub(crate) fn start() -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = fs::canonicalize(temp.path())?;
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
                grants: Default::default(),
            },
        ));
        let endpoint = endpoint(&root);
        let name = endpoint.as_str().to_owned();
        let service = Arc::clone(&daemon);
        let auth = Authentication::new(PRINCIPAL, TOKEN)?;
        let server = tokio::spawn(async move { serve(&name, auth, service).await });
        Ok(Self {
            _temp: temp,
            root,
            daemon,
            endpoint,
            server,
        })
    }

    pub(crate) async fn connect(&self) -> TestResult<CoreClient> {
        timeout(Duration::from_secs(5), async {
            loop {
                if self.server.is_finished() {
                    return Err(io::Error::other(
                        "Identity test daemon stopped before accepting IPC.",
                    )
                    .into());
                }
                match CoreClient::connect(self.endpoint.clone(), CredentialRef::new(TOKEN.into())?)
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

    pub(crate) fn lock(&self, profile: &ProfileId) -> TestResult<Option<ProfileLockRecord>> {
        Ok(read_profile_lock(
            &self.root.join(profile.as_str()).join("data"),
        )?)
    }

    pub(crate) async fn launch(
        &self,
        client: &mut CoreClient,
        profile: &ProfileId,
        seed: &IdentitySeed,
    ) -> TestResult<(ProfileLockRecord, EffectiveIdentity)> {
        let snapshot = snapshot(profile, seed)?;
        let plan: LaunchPlan = decode(client.plan(snapshot.clone()).await)?;
        let accepted: OperationAccepted = decode(
            client
                .launch(SessionLaunchRequest {
                    snapshot,
                    plan_digest: plan.plan_digest,
                })
                .await,
        )?;
        let op: OperationView = decode(client.get_operation(accepted.operation_id).await)?;
        assert_eq!(op.state, OperationState::Succeeded);
        let lock = self
            .lock(profile)?
            .ok_or_else(|| io::Error::other("Launched worker is missing its lease."))?;
        assert!(lock.pid > 0);
        assert_eq!(
            self.daemon.sessions.reconcile(&lock.session_id)?.lifecycle,
            SessionLifecycle::Running
        );
        let frozen = self
            .daemon
            .session_effective_config(PRINCIPAL, &lock.session_id)?;
        assert_eq!(frozen, plan.effective_config);
        Ok((lock, effective_identity(&frozen)?))
    }

    pub(crate) fn frozen_identity(&self, session: &SessionId) -> TestResult<EffectiveIdentity> {
        effective_identity(&self.daemon.session_effective_config(PRINCIPAL, session)?)
    }

    pub(crate) async fn stop(
        &self,
        client: &mut CoreClient,
        profile: &ProfileId,
        worker: &ProfileLockRecord,
    ) -> TestResult {
        let id = worker.session_id.clone();
        let accepted: OperationAccepted =
            decode(client.stop_session(id.clone(), "graceful").await)?;
        let operation: OperationView = decode(client.get_operation(accepted.operation_id).await)?;
        assert_eq!(operation.state, OperationState::Succeeded);
        let session: SessionView = decode(client.get_session(id).await)?;
        assert_eq!(session.lifecycle, SessionLifecycle::Stopped);
        assert!(self.lock(profile)?.is_none());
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
        io::Error::other("Build Numera-Browser-core-cli before running identity acceptance tests.")
            .into(),
    )
}

fn endpoint(root: &Path) -> LocalEndpoint {
    #[cfg(windows)]
    {
        let _ = root;
        LocalEndpoint::new(format!(r"\\.\pipe\numera-identity-test-{}", Uuid::new_v4()))
    }
    #[cfg(unix)]
    LocalEndpoint::new(root.join("daemon.sock").to_string_lossy().into_owned())
}

pub(crate) async fn register(client: &mut CoreClient) -> TestResult<ProfileId> {
    let profile_id = ProfileId::new_v4();
    let registration = ProfileRegistration {
        profile_id: profile_id.clone(),
        resource_grant: ResourceGrantRef::parse(profile_id.as_str())?,
    };
    client
        .register_profile(registration)
        .await
        .map_err(|reply| reply.error)?;
    Ok(profile_id)
}

pub(crate) fn snapshot(profile: &ProfileId, seed: &IdentitySeed) -> TestResult<LaunchSnapshot> {
    Ok(serde_json::from_value(json!({
        "profile_id": profile, "launch_id": Uuid::new_v4(), "idempotency_key": Uuid::new_v4(), "authority_ref": "local",
        "engine": "chromium", "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": {"schema_revision": 1, "seed": seed, "strict": false}, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.0.0", "mode": "dark"}, "website_appearance": "follow_profile_default",
        "resource_grant": profile, "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    }))?)
}

pub(crate) fn decode<T: DeserializeOwned>(
    reply: Result<SuccessEnvelope, ErrorEnvelope>,
) -> TestResult<T> {
    Ok(serde_json::from_value(
        reply.map_err(|reply| reply.error)?.result,
    )?)
}

fn effective_identity(config: &EffectiveConfig) -> TestResult<EffectiveIdentity> {
    let field = |name| {
        config
            .fields
            .get(name)
            .map(|field| field.value.as_str())
            .ok_or_else(|| io::Error::other("Missing effective identity field."))
    };
    let identity: EffectiveIdentity = serde_json::from_str(field("effective_identity")?)?;
    assert_eq!(field("profile_seed_digest")?, identity.profile_seed_digest);
    Ok(identity)
}
