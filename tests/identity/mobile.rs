#![forbid(unsafe_code)]

use core_contracts::{
    CoreError, IdentityRequest, LaunchPlan, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION,
    NCB_WIRE_MAJOR, OperationPayload, ProfileRegistration, RequestEnvelope,
};
use core_daemon::{
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    DeviceMode, EngineFamily, ErrorCode, HostPlatform, PackageDigest, ProfileId, RequestId,
    ResourceGrantRef,
};
use core_identity::{
    ContextObservation, DeviceOrientation, DevicePresetId, DeviceStrictness, EffectiveDevice,
    EngineBuild, EngineCapabilities, ExecutionContextKind, HostFacts, HoverCapability,
    IdentityMismatch, InteractionCapabilities, ObservationSet, PointerAccuracy, builtin_catalog,
    resolve_device, resolve_device_with_overrides, resolve_identity, verify_observed_identity,
};
use engine_chromium::build_chromium_mobile_policy;
use engine_firefox::{FirefoxPrefValue, build_firefox_mobile_policy, render_user_js};
use serde_json::{Value, json};
use std::{collections::BTreeMap, error::Error};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const ENGINES: [EngineFamily; 2] = [EngineFamily::Chromium, EngineFamily::Firefox];
const IPHONE: &str = "iphone-16-pro-sim";
const LIMITS: [&str; 4] = [
    "non_safari_runtime",
    "desktop_tls_stack",
    "no_hardware_attestation",
    "desktop_media_and_drm",
];
const PRINCIPAL: &str = "mobile-fixture";

fn build(engine: EngineFamily) -> EngineBuild {
    EngineBuild {
        engine_family: engine,
        engine_version: match engine {
            EngineFamily::Chromium => "158.0.8127.88",
            EngineFamily::Firefox => "161.0",
        }
        .into(),
        host_platform: HostPlatform::LinuxX8664,
    }
}

fn android(engine: EngineFamily) -> &'static str {
    match engine {
        EngineFamily::Chromium => "android-pixel-9",
        EngineFamily::Firefox => "android-galaxy-s24",
    }
}

fn device(
    engine: EngineFamily,
    preset: &str,
    strictness: DeviceStrictness,
) -> Result<EffectiveDevice, CoreError> {
    resolve_device(&DevicePresetId::parse(preset)?, &build(engine), strictness)
}

fn dispatch(
    daemon: &DaemonService,
    payload: OperationPayload,
    key: &str,
    value: Value,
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
            extensions: Some(BTreeMap::from([(key.into(), value)])),
        },
    )
}

struct Planner {
    daemon: DaemonService,
    profile: ProfileId,
    engine: EngineFamily,
    _temp: tempfile::TempDir,
}

impl Planner {
    fn new(engine: EngineFamily) -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let config = DaemonConfig {
            profile_root: root.clone(),
            engine_host_bin: root.join("unused-worker"),
            engine_host_prefix_args: Vec::new(),
            test_worker: true,
            chromium_bin: None,
            chromium_digest: Some(PackageDigest::parse(format!("sha256:{}", "4".repeat(64)))?),
            grants: BTreeMap::new(),
        };
        let daemon = DaemonService::new(Journal::open(&root.join("journal.sqlite"))?, config)
            .with_firefox_digest(PackageDigest::parse(format!("sha256:{}", "5".repeat(64)))?);
        let profile = ProfileId::new_v4();
        let registration = ProfileRegistration {
            profile_id: profile.clone(),
            resource_grant: ResourceGrantRef::parse(profile.as_str())?,
        };
        dispatch(
            &daemon,
            OperationPayload::ProfileRegister(registration),
            "numera.engine_family",
            json!(engine),
        )?;
        Ok(Self {
            daemon,
            profile,
            engine,
            _temp: temp,
        })
    }

    fn plan(
        &self,
        preset: &EffectiveDevice,
        identity: &IdentityRequest,
    ) -> TestResult<Result<LaunchPlan, CoreError>> {
        let snapshot: LaunchSnapshot = serde_json::from_value(json!({
            "profile_id": self.profile, "launch_id": Uuid::new_v4(), "idempotency_key": Uuid::new_v4(), "authority_ref": PRINCIPAL,
            "engine": self.engine, "build_policy": "approved_stable", "device_mode": preset.device_mode, "required_capabilities": [],
            "identity": identity, "startup_urls": [], "extension_refs": [], "chrome_theme": {"token_revision": "1.0.0", "mode": "system"},
            "website_appearance": "follow_profile_default", "resource_grant": self.profile, "network_policy": "direct",
            "lifetime_policy": "retain_until_explicit_stop"
        }))?;
        match dispatch(
            &self.daemon,
            OperationPayload::LaunchPlan(snapshot),
            "numera.device_preset_id",
            json!(preset.preset_id),
        ) {
            Ok(value) => Ok(Ok(serde_json::from_value(value)?)),
            Err(error) => Ok(Err(error)),
        }
    }
}

fn request(device: &EffectiveDevice, strict: bool) -> TestResult<IdentityRequest> {
    let geometry = &device.geometry;
    Ok(serde_json::from_value(json!({
        "schema_revision": 1, "seed": "ab".repeat(32), "strict": strict,
        "language": "en-US", "timezone": "UTC", "orientation": device.orientation.css_media_orientation(),
        "screen": {"width": geometry.screen_width, "height": geometry.screen_height},
        "viewport": {"width": geometry.viewport_width, "height": geometry.viewport_height},
        "device_pixel_ratio": geometry.device_pixel_ratio
    }))?)
}

fn field<'a>(plan: &'a LaunchPlan, key: &str) -> TestResult<&'a str> {
    plan.effective_config
        .fields
        .get(key)
        .map(|field| field.value.as_str())
        .ok_or_else(|| format!("Missing plan field: {key}").into())
}

#[test]
fn orientation_updates_layout_consistently() -> TestResult {
    use DeviceOrientation::{Landscape, Portrait};
    for engine in ENGINES {
        let original = device(engine, android(engine), DeviceStrictness::Strict)?;
        let portrait = original.with_orientation(Portrait)?;
        let landscape = portrait.with_orientation(Landscape)?;
        let again = landscape.with_orientation(Portrait)?;
        assert_eq!(again.geometry, portrait.geometry);
        let p = &portrait.geometry;
        let l = &landscape.geometry;
        for (width, height, rotated_width, rotated_height) in [
            (
                p.viewport_width,
                p.viewport_height,
                l.viewport_width,
                l.viewport_height,
            ),
            (
                p.screen_width,
                p.screen_height,
                l.screen_width,
                l.screen_height,
            ),
            (p.avail_width, p.avail_height, l.avail_width, l.avail_height),
        ] {
            assert!(height >= width);
            assert!(rotated_width > rotated_height);
            assert_eq!((width, height), (rotated_height, rotated_width));
        }
        for (device, kind, angle, media) in [
            (&portrait, "portrait-primary", 0, "portrait"),
            (&landscape, "landscape-primary", 90, "landscape"),
            (&again, "portrait-primary", 0, "portrait"),
        ] {
            let geometry = &device.geometry;
            assert_eq!(
                geometry.device_pixel_ratio.to_bits(),
                p.device_pixel_ratio.to_bits()
            );
            assert_eq!(device.interaction, original.interaction);
            assert_eq!(device.orientation.css_media_orientation(), media);
            assert_eq!(device.orientation.screen_orientation_type(), kind);
            assert_eq!(device.orientation.screen_orientation_angle(), angle);
            match engine {
                EngineFamily::Chromium => {
                    let metrics = build_chromium_mobile_policy(device)?.cdp_device_metrics;
                    assert_eq!(
                        (metrics.width, metrics.height),
                        (geometry.viewport_width, geometry.viewport_height)
                    );
                    assert_eq!(
                        (metrics.screen_width, metrics.screen_height),
                        (geometry.screen_width, geometry.screen_height)
                    );
                    assert_eq!(
                        metrics.device_scale_factor.to_bits(),
                        geometry.device_pixel_ratio.to_bits()
                    );
                    assert_eq!(
                        (metrics.orientation_type.as_str(), metrics.orientation_angle),
                        (kind, angle)
                    );
                }
                EngineFamily::Firefox => {
                    let policy = build_firefox_mobile_policy(device)?;
                    let viewport = policy.bidi_viewport;
                    assert_eq!(
                        (viewport.width, viewport.height),
                        (geometry.viewport_width, geometry.viewport_height)
                    );
                    assert_eq!(
                        viewport.device_pixel_ratio.to_bits(),
                        geometry.device_pixel_ratio.to_bits()
                    );
                    assert_eq!(
                        (
                            policy.bidi_orientation.orientation_type.as_str(),
                            policy.bidi_orientation.angle
                        ),
                        (kind, angle)
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn touch_pointer_and_media_queries_agree() -> TestResult {
    let catalog = builtin_catalog()?;
    for engine in ENGINES {
        for preset in [android(engine), IPHONE] {
            let device = device(engine, preset, DeviceStrictness::TestingOnly)?;
            let interactions = device.interaction;
            assert!(interactions.max_touch_points > 0);
            assert_eq!(
                (interactions.pointer, interactions.any_pointer),
                (PointerAccuracy::Coarse, PointerAccuracy::Coarse)
            );
            assert_eq!(
                (interactions.hover, interactions.any_hover),
                (HoverCapability::None, HoverCapability::None)
            );
            match engine {
                EngineFamily::Chromium => {
                    let policy = build_chromium_mobile_policy(&device)?;
                    assert!(policy.cdp_touch_enabled && policy.cdp_device_metrics.mobile);
                    assert_eq!(policy.cdp_max_touch_points, 5);
                    assert!(policy.sandbox_preserved && policy.gpu_acceleration_preserved);
                    assert!(
                        policy
                            .args
                            .iter()
                            .any(|arg| arg == "--touch-events=enabled")
                    );
                    assert!(
                        policy
                            .args
                            .iter()
                            .all(|arg| !arg.starts_with("--no-sandbox")
                                && !arg.starts_with("--disable-gpu"))
                    );
                }
                EngineFamily::Firefox => {
                    let policy = build_firefox_mobile_policy(&device)?;
                    for (key, value) in [
                        ("dom.w3c_touch_events.enabled", 1),
                        ("ui.primaryPointerCapabilities", 2),
                        ("ui.allPointerCapabilities", 2),
                        ("ui.primaryHoverCapabilities", 0),
                        ("ui.allHoverCapabilities", 0),
                    ] {
                        assert_eq!(policy.prefs.get(key), Some(&FirefoxPrefValue::Int(value)));
                    }
                    assert!(!policy.ua_client_hints_exposed && policy.gpu_acceleration_preserved);
                    let js = render_user_js(&policy.prefs)?;
                    assert!(js.contains("dom.w3c_touch_events.enabled"));
                    assert!(!js.contains("--"));
                }
            }
        }
        let preset = device(engine, android(engine), DeviceStrictness::Strict)?;
        let contradictory = InteractionCapabilities {
            pointer: PointerAccuracy::Fine,
            any_pointer: PointerAccuracy::Fine,
            hover: HoverCapability::Hover,
            any_hover: HoverCapability::Hover,
            ..preset.interaction
        };
        let result = resolve_device_with_overrides(
            &catalog,
            &preset.preset_id,
            &build(engine),
            DeviceStrictness::Strict,
            None,
            Some(contradictory),
        );
        assert!(matches!(result, Err(error) if error.code == ErrorCode::InvalidConfiguration));
        let planner = Planner::new(engine)?;
        let mut identity = request(&preset, true)?;
        planner.plan(&preset, &identity)??;
        identity.pointer = Some("fine".into());
        identity.hover = Some(true);
        assert!(
            matches!(planner.plan(&preset, &identity)?, Err(error) if error.code == ErrorCode::InvalidConfiguration)
        );
    }
    Ok(())
}

#[test]
fn mobile_workers_match_parent() -> TestResult {
    use ExecutionContextKind::{
        CrossOriginFrame, DedicatedWorker, Popup, ServiceWorker, SharedWorker, TopDocument,
    };
    let engine = EngineFamily::Chromium;
    let device = device(engine, android(engine), DeviceStrictness::Strict)?;
    let request = request(&device, true)?;
    let host = HostFacts::for_current_host();
    let identity = resolve_identity(
        &request,
        &EngineCapabilities::chromium_default(),
        &host,
        &[],
    )?;
    let plan = Planner::new(engine)?.plan(&device, &request)??;
    assert_eq!(
        plan.effective_config.device_mode,
        DeviceMode::AndroidEmulated
    );
    for (key, value) in [
        ("device_preset_id", device.preset_id.as_str()),
        (
            "device_catalog_version",
            device.evidence.catalog_version.as_str(),
        ),
        ("device_mode", "android-emulated"),
        ("device_strictness", "strict"),
        ("device_orientation", "portrait"),
        ("device_orientation_type", "portrait-primary"),
        ("device_orientation_angle", "0"),
        ("device_pointer", "coarse"),
        ("device_any_pointer", "coarse"),
        ("device_hover", "none"),
        ("device_any_hover", "none"),
        ("device_max_touch_points", "5"),
        ("device_claims_safari_runtime", "false"),
        ("device_claims_genuine_phone", "false"),
        ("device_ua_client_hints_supported", "true"),
    ] {
        assert_eq!(field(&plan, key)?, value, "{key}");
    }
    assert!(field(&plan, "device_runtime_claim")?.contains("Android"));
    assert!(field(&plan, "device_limitations")?.contains("desktop_tls_stack"));
    assert_eq!(field(&plan, "user_agent")?, identity.user_agent);
    let g = &device.geometry;
    let mut observed = ObservationSet {
        observations: [
            TopDocument,
            CrossOriginFrame,
            Popup,
            DedicatedWorker,
            SharedWorker,
            ServiceWorker,
        ]
        .into_iter()
        .map(|context| ContextObservation {
            context,
            language: "en-US".into(),
            timezone: "UTC".into(),
            user_agent: identity.user_agent.clone(),
            screen_width: g.screen_width,
            screen_height: g.screen_height,
            viewport_width: g.viewport_width,
            viewport_height: g.viewport_height,
            device_pixel_ratio: g.device_pixel_ratio,
            hardware_concurrency: identity.hardware_concurrency,
            device_memory_gib: identity.device_memory_gib,
            graphics_backend: host.graphics.backend,
        })
        .collect(),
    };
    let matched = verify_observed_identity(&identity, &observed)?;
    assert!(matched.passed && matched.mismatches.is_empty());
    assert_eq!(matched.checked_contexts, 6);
    for context in &mut observed.observations {
        match context.context {
            DedicatedWorker => context.user_agent = "drifted user agent".into(),
            ServiceWorker => context.timezone = "Europe/Paris".into(),
            _ => {}
        }
    }
    let failed = verify_observed_identity(&identity, &observed)?;
    assert!(!failed.passed);
    assert_eq!(
        failed.mismatches,
        [
            IdentityMismatch {
                context: DedicatedWorker,
                field: "user_agent".into(),
                expected: identity.user_agent,
                observed: "drifted user agent".into()
            },
            IdentityMismatch {
                context: ServiceWorker,
                field: "timezone".into(),
                expected: "UTC".into(),
                observed: "Europe/Paris".into()
            },
        ]
    );
    Ok(())
}

fn honest(claim: &str) {
    let claim = claim.to_ascii_lowercase();
    for marker in ["genuine safari", "undetectable", "genuine phone"] {
        assert!(!claim.contains(marker));
    }
}

#[test]
fn iphone_mode_does_not_claim_safari_runtime() -> TestResult {
    for engine in ENGINES {
        assert!(
            matches!(device(engine, IPHONE, DeviceStrictness::Strict), Err(error) if error.code == ErrorCode::UnsupportedCapability)
        );
        let device = device(engine, IPHONE, DeviceStrictness::TestingOnly)?;
        assert!(device.testing_only_accepted);
        assert_eq!(device.engine_family, engine);
        assert!(
            !device.evidence.claims_safari_webkit_runtime && !device.evidence.claims_genuine_phone
        );
        assert!(device.ua_ch_platform.is_none() && device.ua_ch_model.is_none());
        for limit in LIMITS {
            assert!(
                device
                    .evidence
                    .limitations
                    .iter()
                    .any(|item| item.starts_with(limit)),
                "{limit}"
            );
        }
        honest(&device.evidence.runtime_identity_claim);
        match engine {
            EngineFamily::Chromium => {
                let policy = build_chromium_mobile_policy(&device)?;
                assert!(policy.ua_ch_platform.is_none() && policy.ua_ch_model.is_none());
                assert_eq!(policy.evidence, device.evidence);
                honest(&policy.args.join(" "));
            }
            EngineFamily::Firefox => {
                let policy = build_firefox_mobile_policy(&device)?;
                assert!(!policy.ua_client_hints_exposed);
                assert_eq!(policy.evidence, device.evidence);
                honest(&render_user_js(&policy.prefs)?);
            }
        }
        let planner = Planner::new(engine)?;
        assert!(
            matches!(planner.plan(&device, &request(&device, true)?)?, Err(error) if error.code == ErrorCode::UnsupportedCapability)
        );
        let plan = planner.plan(&device, &request(&device, false)?)??;
        assert_eq!(plan.effective_config.engine_family, engine);
        assert_eq!(plan.effective_config.device_mode, DeviceMode::IosEmulated);
        assert_eq!(field(&plan, "device_strictness")?, "testing_only");
        assert_eq!(field(&plan, "device_claims_safari_runtime")?, "false");
        assert_eq!(field(&plan, "device_claims_genuine_phone")?, "false");
        assert!(
            plan.warnings
                .iter()
                .any(|message| message.contains("testing_only") && message.contains("Safari"))
        );
        for limit in LIMITS {
            assert!(
                field(&plan, "device_limitations")?.contains(limit),
                "{limit}"
            );
        }
        honest(field(&plan, "device_runtime_claim")?);
    }
    Ok(())
}
