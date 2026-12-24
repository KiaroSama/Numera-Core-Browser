#![forbid(unsafe_code)]

use core_contracts::{
    CoreError, IdentityRequest, LaunchPlan, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION,
    NCB_WIRE_MAJOR, OperationPayload, ProfileRegistration, ProxyBypassPolicy, ProxySpec,
    RequestEnvelope,
};
use core_daemon::{
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    DesktopOsProfile, EngineFamily, ErrorCode, HostPlatform, PackageDigest, ProfileId,
    ProxyDnsMode, ProxyScheme, RequestId, ResourceGrantRef, SecretRef, SessionId,
};
use core_identity::{
    ContextObservation, EffectiveIdentity, EngineCapabilities, ExecutionContextKind,
    GraphicsBackend, GraphicsBackendReport, HostFacts, IdentityMismatch, ObservationSet,
    resolve_identity, verify_observed_identity,
};
use core_network::{
    MemoryCredentialStore, RouteTest, UnencryptedAuthPolicy, prepare_network, verify_route,
};
use engine_firefox::{
    FIREFOX_PROFILE_FORMAT, FirefoxAutomationProtocol, FirefoxPrefValue,
    build_firefox_automation_attachment, build_firefox_identity_prefs, build_firefox_launch_spec,
    build_firefox_network_prefs, firefox_backend_capabilities, render_user_js,
    validate_firefox_profile_dir,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    error::Error,
    fs, io,
    net::SocketAddr,
    num::NonZeroU16,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinSet,
    time::timeout,
};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const PRINCIPAL: &str = "firefox-fixture";

fn identity_request() -> TestResult<IdentityRequest> {
    Ok(serde_json::from_value(json!({
        "schema_revision": 1, "seed": "ab".repeat(32), "strict": false,
        "desktop_os_profile": "linux", "language": "en-US", "timezone": "UTC",
        "screen": {"width": 1920, "height": 1080}, "viewport": {"width": 1280, "height": 720},
        "device_pixel_ratio": 1.5
    }))?)
}

fn resolve_firefox() -> TestResult<EffectiveIdentity> {
    let request = identity_request()?;
    assert_eq!(request.desktop_os_profile, Some(DesktopOsProfile::Linux));
    let mut capabilities = EngineCapabilities::chromium_default();
    capabilities.engine_family = EngineFamily::Firefox;
    let host = HostFacts {
        host_platform: HostPlatform::LinuxX8664,
        default_language: "en-GB".into(),
        default_timezone: "UTC".into(),
        graphics: GraphicsBackendReport {
            backend: GraphicsBackend::SoftwareCpu,
            vendor: "fixture".into(),
            renderer: "fixture".into(),
            hardware_accelerated: false,
            fallback_reason: Some("No GPU is measured in this fixture.".into()),
        },
    };
    Ok(resolve_identity(&request, &capabilities, &host, &[])?)
}

fn digest(digit: &str) -> Result<PackageDigest, core_domain::IdError> {
    PackageDigest::parse(format!("sha256:{}", digit.repeat(64)))
}

fn daemon(root: &Path, data: &Path, firefox: bool) -> TestResult<DaemonService> {
    let config = DaemonConfig {
        profile_root: root.to_path_buf(),
        engine_host_bin: root.join("unused-engine-host"),
        engine_host_prefix_args: Vec::new(),
        test_worker: false,
        chromium_bin: None,
        chromium_digest: Some(digest("4")?),
        grants: BTreeMap::from([(
            "fixture-firefox-grant".into(),
            (data.to_path_buf(), root.join("cache")),
        )]),
    };
    let daemon = DaemonService::new(Journal::open(&root.join("journal.sqlite"))?, config);
    Ok(if firefox {
        daemon.with_firefox_digest(digest("5")?)
    } else {
        daemon
    })
}

fn call(
    daemon: &DaemonService,
    payload: OperationPayload,
    extensions: Option<BTreeMap<String, Value>>,
) -> Result<Value, CoreError> {
    daemon.dispatch(
        PRINCIPAL,
        RequestEnvelope {
            namespace: NCB_NAMESPACE.into(),
            wire_major: NCB_WIRE_MAJOR,
            schema_revision: NCB_SCHEMA_REVISION,
            request_id: RequestId::new_v4(),
            deadline_ms: 15_000,
            operation: payload.operation(),
            payload,
            extensions,
        },
    )
}

fn register(daemon: &DaemonService, profile: &ProfileId) -> TestResult<Result<Value, CoreError>> {
    let grant = ResourceGrantRef::parse("fixture-firefox-grant")?;
    let request = ProfileRegistration {
        profile_id: profile.clone(),
        resource_grant: grant,
    };
    let extensions = BTreeMap::from([("numera.engine_family".into(), json!("firefox"))]);
    Ok(call(
        daemon,
        OperationPayload::ProfileRegister(request),
        Some(extensions),
    ))
}

fn plan(daemon: &DaemonService, profile: &ProfileId) -> TestResult<Result<Value, CoreError>> {
    let snapshot: LaunchSnapshot = serde_json::from_value(json!({
        "profile_id": profile, "launch_id": Uuid::new_v4(), "idempotency_key": Uuid::new_v4(), "authority_ref": PRINCIPAL,
        "engine": "firefox", "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": identity_request()?, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.0.0", "mode": "system"}, "website_appearance": "follow_profile_default",
        "resource_grant": "fixture-firefox-grant", "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    }))?;
    Ok(call(daemon, OperationPayload::LaunchPlan(snapshot), None))
}

#[tokio::test]
async fn firefox_profile_rejects_chromium_data() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let chromium = root.join("chromium");
    fs::create_dir_all(chromium.join("Default"))?;
    fs::write(chromium.join("Local State"), b"{}")?;
    fs::write(chromium.join("Default/Preferences"), b"{}")?;
    assert!(
        matches!(validate_firefox_profile_dir(&chromium), Err(error) if error.code == ErrorCode::IncompatibleProfileData)
    );
    let resolved = daemon(&root, &chromium, true)?;
    let profile = ProfileId::new_v4();
    assert!(
        matches!(register(&resolved, &profile)?, Err(error) if error.code == ErrorCode::IncompatibleProfileData)
    );
    assert!(resolved.sessions.reconcile_all()?.is_empty());
    assert_eq!(fs::read(chromium.join("Default/Preferences"))?, b"{}");

    let separate = tempfile::tempdir()?;
    let root = separate.path().canonicalize()?;
    let data = root.join("firefox");
    fs::create_dir(&data)?;
    let missing = daemon(&root, &data, false)?;
    let profile = ProfileId::new_v4();
    register(&missing, &profile)??;
    assert!(
        matches!(plan(&missing, &profile)?, Err(error) if error.code == ErrorCode::MissingPackage)
    );
    assert!(missing.sessions.reconcile_all()?.is_empty());
    Ok(())
}

#[tokio::test]
async fn firefox_native_window_and_persistence() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let data = root.join("firefox profile");
    fs::create_dir(&data)?;
    let daemon = daemon(&root, &data, true)?;
    let profile = ProfileId::new_v4();
    let registered = register(&daemon, &profile)??;
    assert_eq!(registered["engine_family"], "firefox");
    assert_eq!(registered["native_profile_format"], FIREFOX_PROFILE_FORMAT);
    let plan: LaunchPlan = serde_json::from_value(plan(&daemon, &profile)??)?;
    assert_eq!(plan.package_digest, digest("5")?);
    assert_eq!(plan.effective_config.engine_family, EngineFamily::Firefox);
    assert_eq!(plan.effective_config.native_profile_format, "firefox-v1");

    // This fixture validates the launch descriptor and profile file, not a native window.
    let executable = root.join(format!("firefox{}", std::env::consts::EXE_SUFFIX));
    fs::write(&executable, b"fixture; not executable")?;
    let identity = build_firefox_identity_prefs(&resolve_firefox()?)?;
    let launch = build_firefox_launch_spec(&executable, &data, &identity.env_overrides)?;
    assert_eq!(launch.executable, executable);
    assert_eq!(launch.profile_dir, data);
    let path = data.to_str().ok_or("Profile path is not UTF-8.")?;
    assert_eq!(launch.args, ["-no-remote", "-profile", path]);
    let user_js = render_user_js(&identity.prefs)?;
    let file = data.join("user.js");
    fs::write(&file, &user_js)?;
    assert_eq!(fs::read_to_string(&file)?, user_js);
    validate_firefox_profile_dir(&data)?;
    build_firefox_launch_spec(&executable, &data, &identity.env_overrides)?;
    assert_eq!(fs::read_to_string(&file)?, user_js);

    let caps = firefox_backend_capabilities();
    assert_eq!(caps.engine_family, EngineFamily::Firefox);
    assert_eq!(
        caps.supported_automation,
        ["webdriver_bi_di", "webdriver_classic"]
    );
    let handle = SecretRef::parse("numera-attachment:firefox-fixture")?;
    let endpoint = "ws://127.0.0.1:12345/session";
    assert!(
        matches!(build_firefox_automation_attachment(FirefoxAutomationProtocol::PlaywrightJuggler, endpoint, handle), Err(error) if error.code == ErrorCode::UnsupportedCapability)
    );
    Ok(())
}

#[test]
fn firefox_identity_workers_match() -> TestResult {
    use ExecutionContextKind::{
        CrossOriginFrame, DedicatedWorker, Popup, ServiceWorker, SharedWorker, TopDocument,
    };
    let identity = resolve_firefox()?;
    assert!(identity.user_agent.contains("Gecko/20100101 Firefox"));
    assert!(!identity.user_agent.contains("Chrome/"));
    let prefs = build_firefox_identity_prefs(&identity)?;
    assert!(prefs.gpu_acceleration_preserved);
    assert_eq!(
        prefs.prefs.get("layers.acceleration.disabled"),
        Some(&FirefoxPrefValue::Bool(false))
    );
    assert!(render_user_js(&prefs.prefs)?.contains("Gecko/20100101 Firefox"));

    let contexts = [
        TopDocument,
        CrossOriginFrame,
        Popup,
        DedicatedWorker,
        SharedWorker,
        ServiceWorker,
    ];
    let mut set = ObservationSet {
        observations: contexts
            .into_iter()
            .map(|context| ContextObservation {
                context,
                language: "en-US".into(),
                timezone: "UTC".into(),
                user_agent: identity.user_agent.clone(),
                screen_width: 1920,
                screen_height: 1080,
                viewport_width: 1280,
                viewport_height: 720,
                device_pixel_ratio: 1.5,
                hardware_concurrency: identity.hardware_concurrency,
                device_memory_gib: identity.device_memory_gib,
                graphics_backend: GraphicsBackend::SoftwareCpu,
            })
            .collect(),
    };
    let evidence = verify_observed_identity(&identity, &set)?;
    assert!(evidence.passed && evidence.mismatches.is_empty());
    assert_eq!(evidence.checked_contexts, 6);
    for item in &mut set.observations {
        if item.context == DedicatedWorker {
            item.language = "fr-FR".into();
        }
    }
    let drift = verify_observed_identity(&identity, &set)?;
    assert!(!drift.passed);
    assert_eq!(
        drift.mismatches,
        [IdentityMismatch {
            context: DedicatedWorker,
            field: "language".into(),
            expected: "en-US".into(),
            observed: "fr-FR".into()
        }]
    );
    Ok(())
}

fn port(addr: SocketAddr) -> io::Result<NonZeroU16> {
    NonZeroU16::new(addr.port()).ok_or_else(|| io::Error::other("Missing bound port."))
}

#[tokio::test]
async fn firefox_required_proxy_failure_is_closed() -> TestResult {
    let direct = TcpListener::bind("127.0.0.1:0").await?;
    let target = direct.local_addr()?;
    let refusing = TcpListener::bind("127.0.0.1:0").await?;
    let upstream = refusing.local_addr()?;
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    let mut direct_task = JoinSet::new();
    direct_task.spawn(async move {
        let _ = direct.accept().await?;
        counter.fetch_add(1, Ordering::SeqCst);
        Ok::<(), io::Error>(())
    });
    let mut proxy_task = JoinSet::new();
    proxy_task.spawn(async move {
        let (mut stream, _) = refusing.accept().await?;
        let mut greeting = [0; 3];
        stream.read_exact(&mut greeting).await?;
        assert_eq!(greeting, [5, 1, 0]);
        stream.write_all(&[5, 0xff]).await
    });
    let spec = ProxySpec {
        scheme: ProxyScheme::Socks5h,
        host: upstream.ip().to_string(),
        port: port(upstream)?,
        dns_mode: ProxyDnsMode::Remote,
        bypass_policy: ProxyBypassPolicy::None,
        secret_ref: None,
    };
    let relay = prepare_network(
        &spec,
        UnencryptedAuthPolicy::Reject,
        PRINCIPAL,
        SessionId::new_v4(),
        Arc::new(MemoryCredentialStore::new()),
        None,
    )
    .await?;
    let network = build_firefox_network_prefs(relay.prepared())?;
    for (key, expected) in [
        ("network.proxy.type", FirefoxPrefValue::Int(1)),
        (
            "network.proxy.http",
            FirefoxPrefValue::Str("127.0.0.1".into()),
        ),
        (
            "network.proxy.socks_remote_dns",
            FirefoxPrefValue::Bool(true),
        ),
        ("network.dns.disablePrefetch", FirefoxPrefValue::Bool(true)),
        (
            "media.peerconnection.ice.proxy_only_if_behind_proxy",
            FirefoxPrefValue::Bool(true),
        ),
    ] {
        assert_eq!(network.prefs.get(key), Some(&expected));
    }
    let rendered = render_user_js(&network.prefs)?;
    for marker in ["@", "password", "credential", "username", "secret"] {
        assert!(!rendered.to_ascii_lowercase().contains(marker));
    }
    let test = RouteTest {
        target_host: target.ip().to_string(),
        target_port: port(target)?,
    };
    let evidence = verify_route(&relay, &test).await;
    timeout(Duration::from_secs(5), proxy_task.join_next())
        .await?
        .ok_or_else(|| io::Error::other("Missing SOCKS fixture outcome."))???;
    relay.shutdown().await;
    assert!(!evidence.routed_via_proxy);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(evidence.error_code, Some(ErrorCode::ProxyFailed));
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    Ok(())
}
