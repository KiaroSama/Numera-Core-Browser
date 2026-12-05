#![forbid(unsafe_code)]

use core_contracts::{CoreError, IdentityRequest, ScreenRequest};
use core_domain::{DesktopOsProfile, ErrorCode, HostPlatform};
use core_identity::{
    ContextObservation, EffectiveIdentity, EngineCapabilities, ExecutionContextKind,
    FieldProvenance, GraphicsBackend, GraphicsBackendReport, HostFacts, IdentityMismatch,
    ObservationSet, ScreenGeometry, resolve_identity, verify_observed_identity,
};
use engine_chromium::build_chromium_identity_policy;

fn request() -> Result<IdentityRequest, Box<dyn std::error::Error>> {
    Ok(serde_json::from_value(serde_json::json!({
        "seed": "ab".repeat(32), "schema_revision": 1, "strict": false,
        "desktop_os_profile": "macos", "language": "en-US", "timezone": "UTC",
        "screen": {"width": 1920, "height": 1080}, "viewport": {"width": 1280, "height": 720},
        "device_pixel_ratio": 1.5
    }))?)
}

fn graphics(
    backend: GraphicsBackend,
    accelerated: bool,
    reason: Option<&str>,
) -> GraphicsBackendReport {
    GraphicsBackendReport {
        backend,
        vendor: "fixture vendor".into(),
        renderer: "fixture renderer".into(),
        hardware_accelerated: accelerated,
        fallback_reason: reason.map(str::to_owned),
    }
}

fn resolve(
    request: &IdentityRequest,
    platform: HostPlatform,
    graphics: GraphicsBackendReport,
) -> Result<EffectiveIdentity, CoreError> {
    let host = HostFacts {
        host_platform: platform,
        default_language: "en-GB".into(),
        default_timezone: "UTC".into(),
        graphics,
    };
    resolve_identity(request, &EngineCapabilities::chromium_default(), &host, &[])
}

fn software() -> GraphicsBackendReport {
    graphics(
        GraphicsBackend::SwiftShader,
        false,
        Some("Fixture has no usable hardware adapter."),
    )
}

#[test]
fn workers_match_effective_configuration() -> Result<(), Box<dyn std::error::Error>> {
    use ExecutionContextKind::{
        CrossOriginFrame, DedicatedWorker, Popup, ServiceWorker, SharedWorker, TopDocument,
    };
    let profile = request()?;
    assert_eq!(profile.desktop_os_profile, Some(DesktopOsProfile::Macos));
    let effective = resolve(&profile, HostPlatform::LinuxX8664, software())?;
    assert_eq!(effective.desktop_os_profile, DesktopOsProfile::Macos);
    assert!(effective.user_agent.contains("Macintosh"));
    assert!(!effective.user_agent.contains("Linux"));
    assert_eq!(
        effective.provenance.get("desktop_os_profile"),
        Some(&FieldProvenance::Configured)
    );

    // These are controlled observation fixtures, not measurements from a browser process.
    let contexts = [
        TopDocument,
        CrossOriginFrame,
        Popup,
        DedicatedWorker,
        SharedWorker,
        ServiceWorker,
    ];
    let mut observed = ObservationSet {
        observations: contexts
            .into_iter()
            .map(|context| ContextObservation {
                context,
                language: "en-US".into(),
                timezone: "UTC".into(),
                user_agent: effective.user_agent.clone(),
                screen_width: 1920,
                screen_height: 1080,
                viewport_width: 1280,
                viewport_height: 720,
                device_pixel_ratio: 1.5,
                hardware_concurrency: effective.hardware_concurrency,
                device_memory_gib: effective.device_memory_gib,
                graphics_backend: GraphicsBackend::SwiftShader,
            })
            .collect(),
    };
    let evidence = verify_observed_identity(&effective, &observed)?;
    assert!(evidence.passed);
    assert_eq!(evidence.checked_contexts, 6);
    assert!(evidence.mismatches.is_empty());

    for item in &mut observed.observations {
        match item.context {
            DedicatedWorker => item.language = "fr-FR".into(),
            ServiceWorker => item.timezone = "Europe/Paris".into(),
            _ => {}
        }
    }
    let evidence = verify_observed_identity(&effective, &observed)?;
    assert!(!evidence.passed);
    assert_eq!(evidence.checked_contexts, 6);
    assert_eq!(
        evidence.mismatches,
        vec![
            IdentityMismatch {
                context: DedicatedWorker,
                field: "language".into(),
                expected: "en-US".into(),
                observed: "fr-FR".into()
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

#[test]
fn graphics_backend_is_reported_truthfully() -> Result<(), Box<dyn std::error::Error>> {
    let profile = request()?;
    let cases = [
        (
            HostPlatform::WindowsX8664,
            graphics(GraphicsBackend::Direct3d11, true, None),
        ),
        (
            HostPlatform::LinuxX8664,
            graphics(GraphicsBackend::Vulkan, true, None),
        ),
        (HostPlatform::LinuxX8664, software()),
        (
            HostPlatform::LinuxX8664,
            graphics(
                GraphicsBackend::SoftwareCpu,
                false,
                Some("Fixture uses CPU rendering."),
            ),
        ),
    ];
    for (platform, report) in cases {
        report.validate()?;
        let effective = resolve(&profile, platform, report.clone())?;
        assert_eq!(effective.graphics, report);
        let policy = build_chromium_identity_policy(&effective)?;
        assert_eq!(policy.graphics, report);
        assert!(policy.gpu_acceleration_preserved);
        for argument in &policy.cli_args {
            let flag = argument.split('=').next();
            assert!(!matches!(flag, Some("--disable-gpu" | "--no-sandbox")));
        }
    }
    let fabricated = graphics(GraphicsBackend::SwiftShader, true, None);
    assert!(
        matches!(fabricated.validate(), Err(error) if error.code == ErrorCode::InvalidConfiguration)
    );
    let mut effective = resolve(&profile, HostPlatform::LinuxX8664, software())?;
    effective.graphics = fabricated;
    assert!(
        matches!(build_chromium_identity_policy(&effective), Err(error) if error.code == ErrorCode::InvalidConfiguration)
    );
    Ok(())
}

#[test]
fn screen_viewport_dpr_are_coherent() -> Result<(), Box<dyn std::error::Error>> {
    let profile = request()?;
    let expected = ScreenGeometry {
        screen_width: 1920,
        screen_height: 1080,
        avail_width: 1920,
        avail_height: 1080,
        viewport_width: 1280,
        viewport_height: 720,
        device_pixel_ratio: 1.5,
    };
    let resolve_profile =
        |request: &IdentityRequest| resolve(request, HostPlatform::LinuxX8664, software());
    let actual = resolve_profile(&profile)?;
    assert_eq!(actual.geometry, expected);
    let mut bad = profile.clone();
    bad.viewport = Some(ScreenRequest {
        width: 1921,
        height: 720,
    });
    assert!(
        matches!(resolve_profile(&bad), Err(error) if error.code == ErrorCode::InvalidConfiguration)
    );
    let mut bad = profile.clone();
    for dpr in [0.0, -1.0, 4.01] {
        bad.device_pixel_ratio = Some(dpr);
        assert!(
            matches!(resolve_profile(&bad), Err(error) if error.code == ErrorCode::InvalidConfiguration)
        );
    }
    let mut bad = profile;
    bad.screen = Some(ScreenRequest {
        width: 319,
        height: 1080,
    });
    bad.viewport = Some(ScreenRequest {
        width: 319,
        height: 720,
    });
    assert!(
        matches!(resolve_profile(&bad), Err(error) if error.code == ErrorCode::InvalidConfiguration)
    );
    Ok(())
}

fn waves_request() -> Result<IdentityRequest, Box<dyn std::error::Error>> {
    Ok(serde_json::from_value(serde_json::json!({
        "seed": "cd".repeat(32), "schema_revision": 1, "strict": false,
        "desktop_os_profile": "windows", "language": "de-DE", "timezone": "Europe/Berlin",
        "screen": {"width": 1920, "height": 1080}, "viewport": {"width": 1280, "height": 720},
        "device_pixel_ratio": 1.25,
        "geolocation": {"latitude": 52.52, "longitude": 13.405, "accuracy_meters": 25.0},
        "webrtc_policy": "disable_non_proxied_udp",
        "font_allowlist": ["Arial", "Segoe UI"],
        "canvas_noise": true, "audio_noise": true,
        "webgl_vendor": "Google Inc. (Intel)", "webgl_renderer": "ANGLE (Intel, UHD Graphics)",
        "webgl_max_texture_size": 16384,
        "media_devices_mode": "minimal_labels",
        "speech_voices": ["Microsoft David", "Microsoft Zira"],
        "color_depth": 24,
        "screen_avail_offset": {"x": 0, "y": 40},
        "window_outer": {"width": 1280, "height": 800},
        "window_position": {"x": 10, "y": 20},
        "hardware_concurrency": 8, "device_memory_gib": 8, "max_touch_points": 0,
        "ua_client_hints": {"platform": "Windows", "platform_version": "15.0.0",
            "architecture": "x86", "bitness": "64", "wow64": false, "mobile": false}
    }))?)
}

#[test]
fn waves_1_to_3_resolve_and_map_symmetrically_across_chromium_and_firefox()
-> Result<(), Box<dyn std::error::Error>> {
    let request = waves_request()?;
    let host = HostFacts {
        host_platform: HostPlatform::WindowsX8664,
        default_language: "en-GB".into(),
        default_timezone: "UTC".into(),
        graphics: graphics(GraphicsBackend::Direct3d11, true, None),
    };
    let chromium_caps = EngineCapabilities::chromium_default();
    let firefox_caps = EngineCapabilities {
        engine_family: core_domain::EngineFamily::Firefox,
        ..chromium_caps.clone()
    };
    let chromium = resolve_identity(&request, &chromium_caps, &host, &[])?;
    let firefox = resolve_identity(&request, &firefox_caps, &host, &[])?;

    // Wave 1-3 identity values resolve identically for both engines.
    assert_eq!(chromium.timezone, "Europe/Berlin");
    assert_eq!(chromium.language, "de-DE");
    assert_eq!(chromium.geolocation, firefox.geolocation);
    assert!(chromium.geolocation.is_some());
    assert_eq!(chromium.webrtc_policy, firefox.webrtc_policy);
    assert_eq!(chromium.font_allowlist, firefox.font_allowlist);
    assert_eq!(chromium.canvas_seed, firefox.canvas_seed);
    assert_eq!(chromium.audio_seed, firefox.audio_seed);
    assert!(
        chromium
            .canvas_seed
            .as_deref()
            .is_some_and(|s| s.len() == 64)
    );
    assert!(
        chromium
            .audio_seed
            .as_deref()
            .is_some_and(|s| s.len() == 64)
    );
    assert_ne!(chromium.canvas_seed, chromium.audio_seed);
    assert_eq!(chromium.webgl_vendor, firefox.webgl_vendor);
    assert_eq!(chromium.webgl_renderer, firefox.webgl_renderer);
    assert_eq!(chromium.webgl_max_texture_size, Some(16384));
    assert_eq!(
        chromium.webgl_max_texture_size,
        firefox.webgl_max_texture_size
    );
    assert_eq!(chromium.media_devices_mode, firefox.media_devices_mode);
    assert_eq!(chromium.speech_voices, firefox.speech_voices);
    assert_eq!(chromium.color_depth, Some(24));
    assert_eq!(chromium.color_depth, firefox.color_depth);
    assert_eq!(chromium.screen_avail_offset, firefox.screen_avail_offset);
    assert_eq!(chromium.window_outer, firefox.window_outer);
    assert_eq!(chromium.window_position, firefox.window_position);
    assert_eq!(chromium.hardware_concurrency, 8);
    assert_eq!(chromium.hardware_concurrency, firefox.hardware_concurrency);
    assert_eq!(chromium.device_memory_gib, firefox.device_memory_gib);
    assert_eq!(chromium.max_touch_points, firefox.max_touch_points);
    assert_eq!(chromium.ua_client_hints, firefox.ua_client_hints);
    assert!(chromium.ua_client_hints.is_some());

    // Both engines map the same identity to a launch policy with the timezone in the environment.
    let chromium_policy = build_chromium_identity_policy(&chromium)?;
    let firefox_prefs = engine_firefox::build_firefox_identity_prefs(&firefox)?;
    assert_eq!(
        chromium_policy.env_overrides.get("TZ"),
        firefox_prefs.env_overrides.get("TZ")
    );
    assert!(
        chromium_policy
            .cli_args
            .contains(&"--lang=de-DE".to_owned())
    );
    assert!(
        chromium_policy
            .cli_args
            .iter()
            .any(|a| a.starts_with("--numera-"))
    );
    assert!(!firefox_prefs.prefs.is_empty());
    assert!(
        firefox_prefs
            .prefs
            .keys()
            .any(|key| key.starts_with("numera.identity.")
                || key.starts_with("media.peerconnection."))
    );
    Ok(())
}

#[test]
fn legacy_request_leaves_waves_1_to_3_unset_for_both_engines()
-> Result<(), Box<dyn std::error::Error>> {
    let effective = resolve(&request()?, HostPlatform::LinuxX8664, software())?;
    assert!(effective.geolocation.is_none() && effective.webrtc_policy.is_none());
    assert!(effective.canvas_seed.is_none() && effective.audio_seed.is_none());
    let json = serde_json::to_string(&effective)?;
    assert!(!json.contains("geolocation") && !json.contains("canvas_seed"));
    Ok(())
}
