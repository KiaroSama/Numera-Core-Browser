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
