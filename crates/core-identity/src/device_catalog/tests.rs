use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, HostPlatform};

use super::catalog::builtin_catalog;
use super::resolve_device::{resolve_device, resolve_device_with_overrides};
use super::types::{
    DeviceOrientation, DevicePresetId, DeviceStrictness, EngineBuild, HoverCapability,
    InteractionCapabilities, PointerAccuracy,
};
use crate::error;

fn chromium_build() -> EngineBuild {
    EngineBuild {
        engine_family: EngineFamily::Chromium,
        engine_version: "159.0.8154.34".to_owned(),
        host_platform: HostPlatform::WindowsX8664,
    }
}

fn firefox_build() -> EngineBuild {
    EngineBuild {
        engine_family: EngineFamily::Firefox,
        engine_version: "161.0".to_owned(),
        host_platform: HostPlatform::LinuxX8664,
    }
}

#[test]
fn builtin_catalog_validates_and_resolves_android() -> Result<(), CoreError> {
    let preset_id = DevicePresetId::parse("android-pixel-9")?;
    let device = resolve_device(&preset_id, &chromium_build(), DeviceStrictness::Strict)?;
    assert_eq!(device.engine_family, EngineFamily::Chromium);
    assert_eq!(device.orientation, DeviceOrientation::Portrait);
    assert!(!device.evidence.claims_safari_webkit_runtime);
    assert!(!device.evidence.claims_genuine_phone);
    assert!(device.evidence.ua_client_hints_supported);
    assert_eq!(device.ua_ch_platform.as_deref(), Some("Android"));
    let landscape = device.with_orientation(DeviceOrientation::Landscape)?;
    assert!(landscape.geometry.viewport_width > landscape.geometry.viewport_height);
    assert_eq!(landscape.orientation.screen_orientation_angle(), 90);
    Ok(())
}

#[test]
fn iphone_strict_is_rejected_and_testing_only_is_honest() -> Result<(), CoreError> {
    let preset_id = DevicePresetId::parse("iphone-16-pro-sim")?;
    let Err(err) = resolve_device(&preset_id, &firefox_build(), DeviceStrictness::Strict) else {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "strict iPhone simulation on Firefox must fail",
        ));
    };
    assert_eq!(err.code, ErrorCode::UnsupportedCapability);

    let sim = resolve_device(&preset_id, &firefox_build(), DeviceStrictness::TestingOnly)?;
    assert!(sim.testing_only_accepted);
    assert_eq!(sim.engine_family, EngineFamily::Firefox);
    assert!(!sim.evidence.claims_safari_webkit_runtime);
    assert!(!sim.evidence.claims_genuine_phone);
    assert!(!sim.evidence.ua_client_hints_supported);
    assert!(
        sim.evidence
            .limitations
            .iter()
            .any(|item| item.contains("non_safari_runtime"))
    );
    Ok(())
}

#[test]
fn rejects_contradictory_mobile_interaction_override() -> Result<(), CoreError> {
    let catalog = builtin_catalog()?;
    let preset_id = DevicePresetId::parse("android-pixel-9")?;
    let bad = InteractionCapabilities {
        max_touch_points: 0,
        pointer: PointerAccuracy::Fine,
        any_pointer: PointerAccuracy::Fine,
        hover: HoverCapability::Hover,
        any_hover: HoverCapability::Hover,
    };
    let Err(err) = resolve_device_with_overrides(
        &catalog,
        &preset_id,
        &chromium_build(),
        DeviceStrictness::Strict,
        None,
        Some(bad),
    ) else {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "fine hover mouse on android-emulated must fail",
        ));
    };
    assert_eq!(err.code, ErrorCode::InvalidConfiguration);
    Ok(())
}
