#![forbid(unsafe_code)]

use core_client::{CoreClient, CredentialRef, LocalEndpoint};
use core_contracts::decode_request;
use core_daemon::{
    ipc::{Authentication, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::ErrorCode;
use core_engine_host::worker_protocol::{WorkerCommand, send_worker_command};
use serde_json::{Value, json};
use std::{collections::BTreeMap, error::Error, io, path::PathBuf, sync::Arc, time::Duration};
use tempfile::TempDir;
use tokio::{task::JoinHandle, time::sleep};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const TOKEN: &str = "fixture-only-local-bearer-token-2026-test";
const PROFILE_A: &str = "19246c44-de2f-49f8-8d6a-bf033fcfe361";
const PROFILE_B: &str = "54270c1b-b253-4111-be48-836c4a909f4e";

struct Harness {
    temp: TempDir,
    config: DaemonConfig,
    endpoint: LocalEndpoint,
    server: JoinHandle<io::Result<()>>,
    daemon: Arc<DaemonService>,
}

impl Harness {
    fn start(alias: bool) -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = std::fs::canonicalize(temp.path())?;
        let (worker, engine_host_prefix_args) = worker_bin()?;
        let mut grants = BTreeMap::new();
        if alias {
            grants.insert(
                "alias-storage".into(),
                (
                    root.join(PROFILE_A).join("data"),
                    root.join(PROFILE_B).join("cache"),
                ),
            );
        }
        let config = DaemonConfig {
            profile_root: root.clone(),
            engine_host_bin: worker,
            engine_host_prefix_args,
            test_worker: true,
            chromium_bin: None,
            chromium_digest: Some(format!("sha256:{}", "4".repeat(64)).parse()?),
            grants,
        };
        let endpoint = endpoint(&temp);
        let daemon = Arc::new(DaemonService::new(
            Journal::open(&root.join("journal.sqlite"))?,
            config.clone(),
        ));
        let server = spawn_server(&endpoint, daemon.clone())?;
        Ok(Self {
            temp,
            config,
            endpoint,
            server,
            daemon,
        })
    }

    async fn connect(&self) -> TestResult<CoreClient> {
        for _ in 0..50 {
            if let Ok(client) =
                CoreClient::connect(self.endpoint.clone(), CredentialRef::new(TOKEN.into())?).await
            {
                return Ok(client);
            }
            if self.server.is_finished() {
                return Err(io::Error::other("Test daemon stopped before connection.").into());
            }
            sleep(Duration::from_millis(20)).await;
        }
        Err(io::Error::other("Test daemon did not accept local connections.").into())
    }

    async fn register(client: &mut CoreClient, profile: &str, grant: &str) -> TestResult<Value> {
        call(
            client,
            "profile.register",
            json!({"profile_id":profile,"resource_grant":grant}),
            &Uuid::new_v4().to_string(),
        )
        .await
    }

    async fn launch_request(
        client: &mut CoreClient,
        profile: &str,
    ) -> TestResult<core_contracts::RequestEnvelope> {
        let snapshot = json!({
            "profile_id":profile,"launch_id":Uuid::new_v4(),"idempotency_key":Uuid::new_v4().to_string(),"authority_ref":"local",
            "engine":"chromium","build_policy":"approved_stable","device_mode":"desktop","required_capabilities":[],
            "identity":{"schema_revision":1,"seed":"ab".repeat(32),"strict":false},"startup_urls":[],"extension_refs":[],
            "chrome_theme":{"token_revision":"1.0.0","mode":"dark"},"website_appearance":"light","resource_grant":profile,
            "network_policy":"direct","lifetime_policy":"retain_until_explicit_stop"
        });
        let plan = call(
            client,
            "launch.plan",
            snapshot.clone(),
            &Uuid::new_v4().to_string(),
        )
        .await?;
        request(
            "session.launch",
            json!({"snapshot":snapshot,"plan_digest":plan["plan_digest"]}),
            &Uuid::new_v4().to_string(),
        )
    }

    async fn launch(client: &mut CoreClient, profile: &str) -> TestResult<Value> {
        let frame = Self::launch_request(client, profile).await?;
        Ok(client.call(&frame).await.map_err(|e| e.error)?.result)
    }

    fn lock(&self, profile: &str) -> TestResult<core_profiles::ProfileLockRecord> {
        core_profiles::read_profile_lock(&self.config.profile_root.join(profile).join("data"))?
            .ok_or_else(|| io::Error::other("Worker lock is missing.").into())
    }

    fn reopen(&self) -> TestResult<DaemonService> {
        Ok(DaemonService::new(
            Journal::open(&self.temp.path().join("journal.sqlite"))?,
            self.config.clone(),
        ))
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
        for profile in [PROFILE_A, PROFILE_B] {
            if let Ok(lock) = self.lock(profile) {
                let _ = send_worker_command(
                    &lock.control_endpoint,
                    &WorkerCommand::Stop {
                        nonce: lock.lease_nonce,
                        grace_ms: 1000,
                    },
                    Duration::from_secs(3),
                );
            }
        }
        self.daemon.reap_test_workers();
    }
}

fn prefix_for(path: &std::path::Path) -> Vec<String> {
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
        .filter(|p| p.is_file())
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
        .find(|p| p.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    if let Some(path) = std::env::var_os("CARGO_BIN_EXE_numera-core-engine-host")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    Err(io::Error::other(
        "Build Numera-Browser-core-cli or set NUMERA_CORE_MULTI_CALL_BIN before running lifecycle tests.",
    )
    .into())
}

fn endpoint(temp: &TempDir) -> LocalEndpoint {
    #[cfg(windows)]
    {
        let _ = temp;
        LocalEndpoint::new(format!(r"\\.\pipe\numera-core-test-{}", Uuid::new_v4()))
    }
    #[cfg(unix)]
    {
        LocalEndpoint::new(
            temp.path()
                .join("daemon.sock")
                .to_string_lossy()
                .into_owned(),
        )
    }
}

fn spawn_server(
    endpoint: &LocalEndpoint,
    daemon: Arc<DaemonService>,
) -> TestResult<JoinHandle<io::Result<()>>> {
    let name = endpoint.as_str().to_owned();
    let auth = Authentication::new("local", TOKEN)?;
    Ok(tokio::spawn(
        async move { serve(&name, auth, daemon).await },
    ))
}

fn request(op: &str, payload: Value, id: &str) -> TestResult<core_contracts::RequestEnvelope> {
    let bytes = serde_json::to_vec(
        &json!({"namespace":"numera.core","wire_major":2,"schema_revision":1,"request_id":id,"deadline_ms":15000,"operation":op,"payload":payload}),
    )?;
    decode_request(&bytes).map_err(|e| e.error.into())
}

async fn call(client: &mut CoreClient, op: &str, payload: Value, id: &str) -> TestResult<Value> {
    Ok(client
        .call(&request(op, payload, id)?)
        .await
        .map_err(|e| e.error)?
        .result)
}

async fn session(client: &mut CoreClient, session_id: &str) -> TestResult<Value> {
    call(
        client,
        "session.get",
        json!({"session_id":session_id}),
        &Uuid::new_v4().to_string(),
    )
    .await
}

#[tokio::test]
async fn same_profile_conflicts() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    Harness::launch(&mut c, PROFILE_A).await?;
    let conflicting = Harness::launch_request(&mut c, PROFILE_A).await?;
    assert!(
        matches!(c.call(&conflicting).await,Err(e) if e.error.code==ErrorCode::OwnershipConflict)
    );
    Ok(())
}

#[tokio::test]
async fn aliased_native_path_conflicts() -> TestResult {
    let h = Harness::start(true)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    Harness::launch(&mut c, PROFILE_A).await?;
    let alias = request(
        "profile.register",
        json!({"profile_id":PROFILE_B,"resource_grant":"alias-storage"}),
        &Uuid::new_v4().to_string(),
    )?;
    assert!(matches!(c.call(&alias).await,Err(e) if e.error.code==ErrorCode::OwnershipConflict));
    Ok(())
}

#[tokio::test]
async fn rejected_profile_registration_leaves_unowned_storage_untouched() -> TestResult {
    let h = Harness::start(true)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    let unused = h.config.profile_root.join(PROFILE_B);
    assert!(!unused.exists());
    let alias = request(
        "profile.register",
        json!({"profile_id":PROFILE_B,"resource_grant":"alias-storage"}),
        &Uuid::new_v4().to_string(),
    )?;
    assert!(matches!(c.call(&alias).await,Err(e) if e.error.code==ErrorCode::OwnershipConflict));
    assert!(
        !unused.exists(),
        "Rejected ownership must not create cache or data directories"
    );

    // The legitimate independent registration remains possible afterwards.
    Harness::register(&mut c, PROFILE_B, PROFILE_B).await?;
    assert!(unused.join("data").is_dir());
    assert!(unused.join("cache").is_dir());
    Harness::register(&mut c, PROFILE_B, PROFILE_B).await?;
    Ok(())
}

#[tokio::test]
async fn different_profiles_are_independent() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    for profile in [PROFILE_A, PROFILE_B] {
        Harness::register(&mut c, profile, profile).await?;
        Harness::launch(&mut c, profile).await?;
    }
    assert_ne!(h.lock(PROFILE_A)?.pid, h.lock(PROFILE_B)?.pid);
    Ok(())
}

#[tokio::test]
async fn lost_launch_reply_creates_one_browser() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    let frame = Harness::launch_request(&mut c, PROFILE_A).await?;
    // Discard the reply at the authenticated service boundary before the reconnect.
    let id = h.daemon.dispatch("local", frame.clone())?["operation_id"].clone();
    let original = h.lock(PROFILE_A)?;
    c.disconnect();
    let mut c = h.connect().await?;
    let replay = c.call(&frame).await.map_err(|e| e.error)?.result;
    assert_eq!(replay["operation_id"], id);
    assert_eq!(h.lock(PROFILE_A)?, original);
    let sessions = call(
        &mut c,
        "session.list",
        json!({}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(sessions.as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn client_detach_preserves_session() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    Harness::launch(&mut c, PROFILE_A).await?;
    let lock = h.lock(PROFILE_A)?;
    call(
        &mut c,
        "session.detach",
        json!({"session_id":lock.session_id}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    c.disconnect();
    let mut c = h.connect().await?;
    assert_eq!(
        session(&mut c, lock.session_id.as_str()).await?["lifecycle"],
        "running"
    );
    assert_eq!(h.lock(PROFILE_A)?, lock);
    Ok(())
}

#[tokio::test]
async fn daemon_restart_reconciles_live_worker() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    Harness::launch(&mut c, PROFILE_A).await?;
    let lock = h.lock(PROFILE_A)?;
    c.disconnect();
    h.server.abort();
    let reopened = h.reopen()?;
    let session = reopened.sessions.reconcile(&lock.session_id)?;
    assert_eq!(session.lifecycle, core_domain::SessionLifecycle::Running);
    assert_eq!(h.lock(PROFILE_A)?, lock);
    Ok(())
}

#[tokio::test]
async fn stop_one_profile_preserves_other() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    for profile in [PROFILE_A, PROFILE_B] {
        Harness::register(&mut c, profile, profile).await?;
        Harness::launch(&mut c, profile).await?;
    }
    let stopped = h.lock(PROFILE_A)?;
    let live = h.lock(PROFILE_B)?;
    call(
        &mut c,
        "session.stop",
        json!({"session_id":stopped.session_id,"stop_policy":"graceful"}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(
        session(&mut c, stopped.session_id.as_str()).await?["lifecycle"],
        "stopped"
    );
    assert!(
        core_profiles::read_profile_lock(&h.config.profile_root.join(PROFILE_A).join("data"))?
            .is_none()
    );
    assert_eq!(
        session(&mut c, live.session_id.as_str()).await?["lifecycle"],
        "running"
    );
    assert_eq!(h.lock(PROFILE_B)?, live);
    Ok(())
}

#[tokio::test]
async fn ambiguous_owner_requires_recovery() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    Harness::launch(&mut c, PROFILE_A).await?;
    let original = h.lock(PROFILE_A)?;
    // Keep the worker's lock intact so teardown can authenticate and reap it.
    let db = rusqlite::Connection::open(h.temp.path().join("journal.sqlite"))?;
    db.execute(
        "UPDATE sessions SET worker_pid=0 WHERE session_id=?1",
        [original.session_id.as_str()],
    )?;
    let reopened = h.reopen()?;
    assert!(
        matches!(reopened.sessions.reconcile(&original.session_id),Err(e) if e.code==ErrorCode::RecoveryRequired)
    );
    let retry = Harness::launch_request(&mut c, PROFILE_A).await?;
    assert!(matches!(c.call(&retry).await,Err(e) if e.error.code==ErrorCode::OwnershipConflict));
    assert_eq!(h.lock(PROFILE_A)?, original);
    Ok(())
}

#[tokio::test]
async fn cache_inspect_and_purge_work_and_enforce_admin() -> TestResult {
    let h = Harness::start(false)?;
    let mut c = h.connect().await?;
    let state_dir = h.config.profile_root.join(".numera-state");
    let tmp_dir = state_dir.join("tmp");
    let logs_dir = state_dir.join("logs");
    let profile_file = h.config.profile_root.join(PROFILE_A).join("data/Cookies");
    std::fs::create_dir_all(&tmp_dir)?;
    std::fs::create_dir_all(&logs_dir)?;
    if let Some(parent) = profile_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(tmp_dir.join("stale.tmp"), b"123456")?;
    std::fs::write(logs_dir.join("old.log"), b"abcd")?;
    std::fs::write(&profile_file, b"KEEP")?;

    let inspected = call(
        &mut c,
        "cache.inspect",
        json!({}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(inspected["total_bytes"], 10);
    assert_eq!(inspected["file_count"], 2);

    let dry = call(
        &mut c,
        "cache.purge",
        json!({"categories":["temp_scratch"],"dry_run":true}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["deleted_files"], 0);
    assert!(tmp_dir.join("stale.tmp").is_file());

    let denied_frame = request(
        "cache.purge",
        json!({"categories":["temp_scratch"],"dry_run":false}),
        &Uuid::new_v4().to_string(),
    )?;
    let denied = h.daemon.dispatch_with_role(
        "session-client",
        core_daemon::ipc::PrincipalRole::SessionClient,
        denied_frame,
    );
    assert!(matches!(denied, Err(e) if e.code == ErrorCode::AuthorizationDenied));

    let purged = call(
        &mut c,
        "cache.purge",
        json!({"categories":["temp_scratch"],"dry_run":false}),
        &Uuid::new_v4().to_string(),
    )
    .await?;
    assert_eq!(purged["deleted_files"], 1);
    assert_eq!(purged["reclaimed_bytes"], 6);
    assert!(!tmp_dir.join("stale.tmp").exists());
    assert!(logs_dir.join("old.log").is_file());
    assert_eq!(std::fs::read(&profile_file)?, b"KEEP");

    // Exercise typed CoreClient operations end-to-end.
    assert!(c.inspect_cache().await.is_ok());
    assert!(
        c.purge_cache(core_contracts::CachePurgeRequest {
            categories: Some(vec![core_contracts::CacheCategory::TempScratch]),
            dry_run: true,
        })
        .await
        .is_ok()
    );
    assert!(c.list_engines().await.is_ok());
    assert!(
        c.set_theme(core_contracts::ThemeSetRequest {
            theme: core_domain::ChromeTheme {
                token_revision: "1.0.0".into(),
                mode: core_domain::ChromeThemeMode::Dark,
                profile_color_hex: None,
                profile_avatar_id: None,
            },
            profile_id: None,
        })
        .await
        .is_ok()
    );
    assert!(
        c.capabilities(core_contracts::CapabilityQuery {
            engine_family: core_domain::EngineFamily::Chromium,
            package_digest: None,
            host_platform: core_domain::HostPlatform::LinuxX8664,
            device_mode: core_domain::DeviceMode::Desktop,
            transport: "cdp".into(),
        })
        .await
        .is_ok()
    );
    Harness::register(&mut c, PROFILE_A, PROFILE_A).await?;
    assert!(c.inspect_profile(PROFILE_A.parse()?).await.is_ok());
    let op_id = core_domain::OperationId::new_v4();
    let _ = c.get_operation(op_id.clone()).await;
    let _ = c.cancel_operation(op_id).await;
    Ok(())
}
