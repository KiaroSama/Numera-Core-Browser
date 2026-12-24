#![forbid(unsafe_code)]
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

use core_client::{CoreClient, CredentialRef, LocalEndpoint};
use core_contracts::{
    CapabilityQuery, EmptyRequest, LaunchPlan, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION,
    NCB_WIRE_MAJOR, NetworkPolicy, OperationAccepted, OperationPayload as P, OperationView,
    PackageRequest, ProfileRegistration, ProfileSnapshotRequest, RequestEnvelope,
    SessionLaunchRequest, SessionView, UpdatePolicyRequest, UpdateSelection,
};
use core_daemon::{
    ipc::{Authentication, PrincipalRole, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    DeviceMode, EngineFamily, ErrorCode, HostPlatform, OperationState, PackageDigest, ProfileId,
    RequestId, ResourceGrantRef, SessionId, SessionLifecycle,
};
use core_gui::{CoreClientActions, LauncherApp, LauncherMessage};
use core_updater::UpdateComponent;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const OWNER: &str = "runtime-fixture";
const BEARER: &str = "fixture-only-runtime-bearer-for-local-tests";

struct Harness {
    daemon: Arc<DaemonService>,
    root: tempfile::TempDir,
}

impl Harness {
    fn start() -> Test<Self> {
        let root = tempfile::tempdir()?;
        let path = root.path().canonicalize()?;
        let (engine_host_bin, engine_host_prefix_args) = worker_bin()?;
        let daemon = DaemonService::new(
            Journal::open(&path.join("journal.sqlite"))?,
            DaemonConfig {
                profile_root: path,
                engine_host_bin,
                engine_host_prefix_args,
                test_worker: true,
                chromium_bin: None,
                chromium_digest: Some(digest(EngineFamily::Chromium)?),
                grants: Default::default(),
            },
        )
        .with_firefox_digest(digest(EngineFamily::Firefox)?);
        Ok(Self {
            daemon: Arc::new(daemon),
            root,
        })
    }

    fn call(&self, payload: P) -> Test<Value> {
        Ok(self.daemon.dispatch(OWNER, request(payload, None))?)
    }

    fn register(&self, engine: EngineFamily) -> Test<ProfileId> {
        let id = ProfileId::new_v4();
        let reg = ProfileRegistration {
            profile_id: id.clone(),
            resource_grant: ResourceGrantRef::parse(id.as_str())?,
        };
        self.daemon.dispatch(
            OWNER,
            request(
                P::ProfileRegister(reg),
                Some(BTreeMap::from([(
                    "numera.engine_family".into(),
                    json!(engine),
                )])),
            ),
        )?;
        Ok(id)
    }

    fn data(&self, profile: &ProfileId) -> PathBuf {
        self.root.path().join(profile.as_str()).join("data")
    }

    fn launch(&self, snapshot: LaunchSnapshot) -> Test<SessionId> {
        let id = snapshot.profile_id.clone();
        let plan: LaunchPlan = serde_json::from_value(self.call(P::LaunchPlan(snapshot.clone()))?)?;
        let accepted: OperationAccepted =
            serde_json::from_value(self.call(P::SessionLaunch(SessionLaunchRequest {
                snapshot,
                plan_digest: plan.plan_digest,
            }))?)?;
        let operation: OperationView = serde_json::from_value(self.call(P::OperationGet(
            core_contracts::OperationRequest {
                operation_id: accepted.operation_id,
            },
        ))?)?;
        assert_eq!(operation.state, OperationState::Succeeded);
        let lock = core_profiles::read_profile_lock(&self.data(&id))?
            .ok_or_else(|| io::Error::other("Missing live worker lock"))?;
        let session: SessionView =
            serde_json::from_value(self.call(P::SessionGet(core_contracts::SessionRequest {
                session_id: lock.session_id.clone(),
            }))?)?;
        assert_eq!(session.lifecycle, SessionLifecycle::Running);
        Ok(lock.session_id)
    }

    fn stop(&self, session_id: SessionId, profile: &ProfileId) -> Test {
        let accepted: OperationAccepted = serde_json::from_value(self.call(P::SessionStop(
            core_contracts::SessionStopRequest {
                session_id: session_id.clone(),
                stop_policy: "graceful".into(),
            },
        ))?)?;
        let operation: OperationView = serde_json::from_value(self.call(P::OperationGet(
            core_contracts::OperationRequest {
                operation_id: accepted.operation_id,
            },
        ))?)?;
        assert_eq!(operation.state, OperationState::Succeeded);
        let view: SessionView = serde_json::from_value(
            self.call(P::SessionGet(core_contracts::SessionRequest { session_id }))?,
        )?;
        assert_eq!(view.lifecycle, SessionLifecycle::Stopped);
        assert!(core_profiles::read_profile_lock(&self.data(profile))?.is_none());
        Ok(())
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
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

fn worker_bin() -> Test<(PathBuf, Vec<String>)> {
    if let Some(path) = std::env::var_os("NUMERA_CORE_MULTI_CALL_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    let executable = std::env::current_exe()?;
    let cli_name = format!("Numera-Browser-core-cli{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = executable
        .ancestors()
        .skip(1)
        .take(6)
        .map(|p| p.join(&cli_name))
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
        "Build Numera-Browser-core-cli before running the runtime integration tests.",
    )
    .into())
}

fn contained_file(root: &Path, relative: &str) -> Test<PathBuf> {
    let mut candidate = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.contains(['\\', ':'])
            || part.chars().any(char::is_control)
        {
            return Err(io::Error::other("Unsafe relative path in test profile.").into());
        }
        candidate.push(part);
    }
    let canon_root = root.canonicalize()?;
    let canon_file = candidate.canonicalize()?;
    if !canon_file.starts_with(&canon_root) || !canon_file.is_file() {
        return Err(io::Error::other("Test file escapes profile directory.").into());
    }
    Ok(canon_file)
}

fn digest(engine: EngineFamily) -> Test<PackageDigest> {
    let digit = match engine {
        EngineFamily::Chromium => "4",
        EngineFamily::Firefox => "5",
    };
    Ok(PackageDigest::parse(format!(
        "sha256:{}",
        digit.repeat(64)
    ))?)
}

fn request(payload: P, extensions: Option<BTreeMap<String, Value>>) -> RequestEnvelope {
    RequestEnvelope {
        namespace: NCB_NAMESPACE.into(),
        wire_major: NCB_WIRE_MAJOR,
        schema_revision: NCB_SCHEMA_REVISION,
        request_id: RequestId::new_v4(),
        deadline_ms: 5_000,
        operation: payload.operation(),
        payload,
        extensions,
    }
}

fn snapshot(profile: &ProfileId, engine: EngineFamily) -> Test<LaunchSnapshot> {
    Ok(serde_json::from_value(json!({
        "profile_id":profile,"launch_id":uuid::Uuid::new_v4(),"idempotency_key":uuid::Uuid::new_v4(),"authority_ref":"local",
        "engine":engine,"build_policy":"approved_stable","device_mode":"desktop","required_capabilities":[],
        "identity":{"schema_revision":1,"seed":"12".repeat(32),"strict":false},"startup_urls":[],"extension_refs":[],
        "chrome_theme":{"token_revision":"1.0.0","mode":"dark"},"website_appearance":"follow_profile_default",
        "resource_grant":profile,"network_policy":"direct","lifetime_policy":"retain_until_explicit_stop"
    }))?)
}

fn rejected(h: &Harness, payload: P, code: ErrorCode) {
    let result = h.daemon.dispatch(OWNER, request(payload, None));
    assert!(matches!(result, Err(error) if error.code == code));
}

#[test]
fn firefox_profile_plans_launches_writes_managed_prefs_and_stops_cleanly() -> Test {
    let h = Harness::start()?;
    let profile = h.register(EngineFamily::Firefox)?;
    let session = h.launch(snapshot(&profile, EngineFamily::Firefox)?)?;
    let prefs = fs::read_to_string(contained_file(&h.data(&profile), "user.js")?)?;
    assert!(prefs.contains("user_pref("));
    assert!(core_profiles::read_profile_lock(&h.data(&profile))?.is_some());
    h.stop(session, &profile)
}

#[test]
fn mobile_responsive_and_strict_rejection() -> Test {
    let h = Harness::start()?;
    let chromium = h.register(EngineFamily::Chromium)?;
    let mut android = snapshot(&chromium, EngineFamily::Chromium)?;
    android.device_mode = DeviceMode::AndroidEmulated;
    h.daemon.dispatch(
        OWNER,
        request(
            P::LaunchPlan(android.clone()),
            Some(BTreeMap::from([(
                "numera.device_preset_id".into(),
                json!("android-pixel-9"),
            )])),
        ),
    )?;
    let session = h.launch(android)?;
    h.stop(session, &chromium)?;
    let firefox = h.register(EngineFamily::Firefox)?;
    let mut strict_ios = snapshot(&firefox, EngineFamily::Firefox)?;
    strict_ios.device_mode = DeviceMode::IosEmulated;
    strict_ios.identity.strict = true;
    rejected(
        &h,
        P::LaunchPlan(strict_ios),
        ErrorCode::UnsupportedCapability,
    );
    assert!(core_profiles::read_profile_lock(&h.data(&firefox))?.is_none());
    Ok(())
}

#[test]
fn required_proxy_starts_worker_loopback_relay_without_leaking_credentials() -> Test {
    let h = Harness::start()?;
    let profile = h.register(EngineFamily::Firefox)?;
    let upstream = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let mut launch = snapshot(&profile, EngineFamily::Firefox)?;
    launch.network_policy = serde_json::from_value::<NetworkPolicy>(json!({"required_proxy":{
        "scheme":"http", "host":"127.0.0.1", "port":upstream.local_addr()?.port(),
        "dns_mode":"remote", "bypass_policy":"none", "secret_ref":null
    }}))?;
    let session = h.launch(launch)?;
    let prefs = fs::read_to_string(contained_file(&h.data(&profile), "user.js")?)?;
    let prefix = "user_pref(\"network.proxy.http_port\", ";
    let port = prefs
        .lines()
        .find_map(|line| {
            line.strip_prefix(prefix)
                .and_then(|value| value.strip_suffix(");"))
        })
        .ok_or_else(|| io::Error::other("Missing worker relay port"))?
        .parse::<u16>()?;
    assert_ne!(port, upstream.local_addr()?.port());
    let mut relay = std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        Duration::from_secs(2),
    )?;
    use std::io::{Read, Write};
    relay.set_read_timeout(Some(Duration::from_secs(2)))?;
    relay
        .write_all(b"CONNECT fixture.invalid:443 HTTP/1.1\r\nHost: fixture.invalid:443\r\n\r\n")?;
    upstream.set_nonblocking(true)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut proxy = loop {
        match upstream.accept() {
            Ok((socket, _)) => break socket,
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.into()),
        }
    };
    proxy.set_nonblocking(false)?;
    proxy.set_read_timeout(Some(Duration::from_secs(2)))?;
    let expected = b"CONNECT fixture.invalid:443 HTTP/1.1\r\nHost: fixture.invalid:443\r\n\r\n";
    let mut header = vec![0; expected.len()];
    proxy.read_exact(&mut header)?;
    assert_eq!(header.as_slice(), expected);
    proxy.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    let mut reply = [0; 12];
    relay.read_exact(&mut reply)?;
    assert_eq!(&reply, b"HTTP/1.1 200");
    drop(proxy);
    drop(relay);
    let diagnostics = h.call(P::DiagnosticsCollect(EmptyRequest {}))?.to_string();
    assert!(!prefs.contains(BEARER) && !diagnostics.contains(BEARER));
    h.stop(session, &profile)
}

#[test]
fn validated_startup_urls_launch_and_malicious_urls_fail_closed() -> Test {
    let h = Harness::start()?;
    let profile = h.register(EngineFamily::Chromium)?;
    let mut launch = snapshot(&profile, EngineFamily::Chromium)?;
    launch.startup_urls = vec!["https://example.invalid/start".into(), "about:blank".into()];
    let session = h.launch(launch.clone())?;
    h.stop(session, &profile)?;
    for invalid in ["--no-sandbox", "file:///etc/passwd"] {
        launch.startup_urls = vec![invalid.into()];
        rejected(
            &h,
            P::LaunchPlan(launch.clone()),
            ErrorCode::InvalidConfiguration,
        );
    }
    Ok(())
}

#[test]
fn all_ncb2_daemon_operations_execute_with_admin_enforcement() -> Test {
    let h = Harness::start()?;
    let engine = EngineFamily::Chromium;
    let digest = digest(engine)?;
    let package = PackageRequest {
        package_digest: digest.clone(),
    };
    let selection = UpdateSelection {
        engine_family: engine,
        package_digest: Some(digest.clone()),
    };
    let policy = UpdatePolicyRequest {
        engine_family: engine,
        automatic_updates: false,
    };
    let host = HostPlatform::current()
        .ok_or_else(|| io::Error::other("Unsupported integration test host"))?;
    let caps = h.call(P::CapabilitiesGet(CapabilityQuery {
        engine_family: engine,
        package_digest: Some(digest.clone()),
        host_platform: host,
        device_mode: DeviceMode::Desktop,
        transport: "local".into(),
    }))?;
    assert!(
        caps["features"]
            .as_array()
            .is_some_and(|features| !features.is_empty())
    );
    assert!(!h.call(P::EnginesList(EmptyRequest {}))?.is_null());
    h.call(P::EnginesVerify(package.clone()))?;
    h.call(P::EnginesInstall(package.clone()))?;
    h.call(P::UpdatesPolicySet(policy.clone()))?;
    h.call(P::UpdatesCheck(selection.clone()))?;
    h.call(P::UpdatesApply(selection.clone()))?;
    rejected(
        &h,
        P::UpdatesRollback(selection.clone()),
        ErrorCode::UpdateBlocked,
    );
    let profile = h.register(engine)?;
    let session = h.launch(snapshot(&profile, engine)?)?;
    rejected(
        &h,
        P::EnginesRemove(package.clone()),
        ErrorCode::OwnershipConflict,
    );
    h.stop(session, &profile)?;
    h.call(P::ProfileSnapshot(ProfileSnapshotRequest {
        profile_id: profile,
        consistency_policy: "stopped_only".into(),
    }))?;
    let diagnostics = h.call(P::DiagnosticsCollect(EmptyRequest {}))?;
    assert!(!diagnostics.to_string().contains(BEARER));
    for operation in [
        P::EnginesInstall(package.clone()),
        P::EnginesRemove(package.clone()),
        P::UpdatesApply(selection.clone()),
        P::UpdatesRollback(selection),
        P::UpdatesPolicySet(policy),
    ] {
        assert!(
            matches!(h.daemon.dispatch_with_role(OWNER, PrincipalRole::SessionClient, request(operation, None)), Err(error) if error.code == ErrorCode::AuthorizationDenied)
        );
    }
    h.call(P::EnginesRemove(package))?;
    Ok(())
}

struct Server(tokio::task::JoinHandle<io::Result<()>>);
impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn endpoint(root: &Path) -> LocalEndpoint {
    if cfg!(windows) {
        LocalEndpoint::new(format!(r"\\.\pipe\numera-runtime-{}", uuid::Uuid::new_v4()))
    } else {
        LocalEndpoint::new(root.join("runtime.sock").to_string_lossy().into_owned())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_gui_actions_connect_discover_launch_and_update_over_ipc() -> Test {
    let h = Harness::start()?;
    let profile = h.register(EngineFamily::Chromium)?;
    let endpoint = endpoint(h.root.path());
    let name = endpoint.as_str().to_owned();
    let service = Arc::clone(&h.daemon);
    let auth = Authentication::new(OWNER, BEARER)?;
    let _server = Server(tokio::spawn(
        async move { serve(&name, auth, service).await },
    ));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match CoreClient::connect(endpoint.clone(), CredentialRef::new(BEARER.into())?).await {
                Ok(client) => {
                    client.disconnect();
                    return Ok::<_, core_contracts::CoreError>(());
                }
                Err(err) if err.code == ErrorCode::UnsupportedCapability => {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                Err(err) => return Err(err),
            }
        }
    })
    .await??;
    let diagnostics = h.root.path().join("diagnostics");
    fs::create_dir(&diagnostics)?;
    let snapshot = snapshot(&profile, EngineFamily::Chromium)?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let map = |error: core_contracts::CoreError| error.to_string();
        let credential = CredentialRef::new(BEARER.into()).map_err(map)?;
        let mut actions = CoreClientActions::new(Some(endpoint), Some(credential));
        actions.set_diagnostics_dir(diagnostics.clone());
        let profiles = actions.sync_profiles_from_daemon().map_err(map)?;
        assert_eq!(profiles.len(), 1);
        actions.set_launch_snapshot(snapshot);
        let mut gui = LauncherApp::new(profiles, false).map_err(map)?;
        for message in [
            LauncherMessage::SelectProfile(profile),
            LauncherMessage::LaunchSelectedProfile,
            LauncherMessage::StopSelectedProfile,
            LauncherMessage::CheckComponentUpdate(UpdateComponent::Chromium),
            LauncherMessage::CheckComponentUpdate(UpdateComponent::Core),
            LauncherMessage::ExportDiagnostics,
        ] {
            gui.apply_message_with_actions(message, &mut actions)
                .map_err(map)?;
        }
        let exports = fs::read_dir(diagnostics)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        assert_eq!(exports.len(), 1);
        Ok(())
    })
    .await?
    .map_err(io::Error::other)?;
    Ok(())
}
