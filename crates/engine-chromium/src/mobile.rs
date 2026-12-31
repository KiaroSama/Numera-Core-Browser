//! Chromium launch and CDP settings for a resolved device preset.

use core_contracts::CoreError;
use core_domain::{DeviceMode, EngineFamily, ErrorCode, RetryHint};
use core_identity::{
    DeviceEvidence, DeviceOrientation, DevicePresetId, EffectiveDevice, InteractionCapabilities,
    ScreenGeometry,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChromiumCdpDeviceMetrics {
    pub width: u32,
    pub height: u32,
    pub device_scale_factor: f64,
    pub mobile: bool,
    pub screen_width: u32,
    pub screen_height: u32,
    pub orientation_type: String,
    pub orientation_angle: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChromiumMobilePolicy {
    pub preset_id: DevicePresetId,
    pub device_mode: DeviceMode,
    pub orientation: DeviceOrientation,
    pub geometry: ScreenGeometry,
    pub interaction: InteractionCapabilities,
    pub cdp_device_metrics: ChromiumCdpDeviceMetrics,
    pub cdp_touch_enabled: bool,
    pub cdp_max_touch_points: u8,
    pub ua_ch_mobile: bool,
    pub ua_ch_platform: Option<String>,
    pub ua_ch_model: Option<String>,
    pub ua_ch_platform_version: Option<String>,
    pub args: Vec<String>,
    pub sandbox_preserved: bool,
    pub gpu_acceleration_preserved: bool,
    pub evidence: DeviceEvidence,
}

pub fn build_chromium_mobile_policy(
    device: &EffectiveDevice,
) -> Result<ChromiumMobilePolicy, CoreError> {
    if device.engine_family != EngineFamily::Chromium {
        return Err(invalid("Device preset was not resolved for Chromium."));
    }
    device.geometry.validate()?;
    device.interaction.validate(device.device_mode)?;
    if device.evidence.claims_safari_webkit_runtime || device.evidence.claims_genuine_phone {
        return Err(invalid(
            "Chromium device simulation cannot claim a Safari/WebKit runtime or a physical phone.",
        ));
    }

    let geometry = &device.geometry;
    let cdp_max_touch_points = device.interaction.max_touch_points;
    let cdp_touch_enabled = cdp_max_touch_points > 0;
    // A3 / #27: Desktop profiles launch maximized; mobile presets keep real mobile viewport.
    let mut args = if device.device_mode == DeviceMode::Desktop {
        vec![
            "--start-maximized".into(),
            format!(
                "--force-device-scale-factor={}",
                geometry.device_pixel_ratio
            ),
        ]
    } else {
        vec![
            format!(
                "--window-size={},{}",
                geometry.viewport_width, geometry.viewport_height
            ),
            format!(
                "--force-device-scale-factor={}",
                geometry.device_pixel_ratio
            ),
        ]
    };
    if cdp_touch_enabled {
        args.push("--touch-events=enabled".into());
    }
    let (ua_ch_platform, ua_ch_model, ua_ch_platform_version) =
        if device.device_mode == DeviceMode::IosEmulated {
            (None, None, None)
        } else {
            (
                device.ua_ch_platform.clone(),
                device.ua_ch_model.clone(),
                device.ua_ch_platform_version.clone(),
            )
        };
    Ok(ChromiumMobilePolicy {
        preset_id: device.preset_id.clone(),
        device_mode: device.device_mode,
        orientation: device.orientation,
        geometry: geometry.clone(),
        interaction: device.interaction,
        cdp_device_metrics: ChromiumCdpDeviceMetrics {
            width: geometry.viewport_width,
            height: geometry.viewport_height,
            device_scale_factor: geometry.device_pixel_ratio,
            mobile: device.device_mode != DeviceMode::Desktop,
            screen_width: geometry.screen_width,
            screen_height: geometry.screen_height,
            orientation_type: device.orientation.screen_orientation_type().into(),
            orientation_angle: device.orientation.screen_orientation_angle(),
        },
        cdp_touch_enabled,
        cdp_max_touch_points,
        ua_ch_mobile: device.device_mode == DeviceMode::AndroidEmulated,
        ua_ch_platform,
        ua_ch_model,
        ua_ch_platform_version,
        args,
        sandbox_preserved: true,
        gpu_acceleration_preserved: true,
        evidence: device.evidence.clone(),
    })
}

fn invalid(message: &str) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidConfiguration,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::HostPlatform;
    use core_identity::{DeviceStrictness, EngineBuild, resolve_device};

    fn device(id: &str, strictness: DeviceStrictness) -> Result<EffectiveDevice, CoreError> {
        resolve_device(
            &DevicePresetId::parse(id)?,
            &EngineBuild {
                engine_family: EngineFamily::Chromium,
                engine_version: "158.0.8127.88".into(),
                host_platform: HostPlatform::LinuxX8664,
            },
            strictness,
        )
    }

    #[test]
    fn android_copies_rotated_metrics_touch_and_client_hints() -> Result<(), CoreError> {
        let device = device("android-pixel-9", DeviceStrictness::Strict)?
            .with_orientation(DeviceOrientation::Landscape)?;
        let policy = build_chromium_mobile_policy(&device)?;
        let geometry = &device.geometry;
        assert_eq!(
            policy.cdp_device_metrics,
            ChromiumCdpDeviceMetrics {
                width: geometry.viewport_width,
                height: geometry.viewport_height,
                device_scale_factor: geometry.device_pixel_ratio,
                mobile: true,
                screen_width: geometry.screen_width,
                screen_height: geometry.screen_height,
                orientation_type: "landscape-primary".into(),
                orientation_angle: 90,
            }
        );
        assert!(policy.cdp_touch_enabled);
        assert_eq!(
            policy.cdp_max_touch_points,
            device.interaction.max_touch_points
        );
        assert!(policy.ua_ch_mobile);
        assert_eq!(policy.ua_ch_platform, device.ua_ch_platform);
        assert_eq!(policy.ua_ch_model, device.ua_ch_model);
        assert_eq!(policy.ua_ch_platform_version, device.ua_ch_platform_version);
        assert_eq!(
            policy.args,
            [
                format!(
                    "--window-size={},{}",
                    geometry.viewport_width, geometry.viewport_height
                ),
                format!(
                    "--force-device-scale-factor={}",
                    geometry.device_pixel_ratio
                ),
                "--touch-events=enabled".into(),
            ]
        );
        Ok(())
    }

    #[test]
    fn desktop_omits_touch_switch_and_preserves_sandbox_and_gpu() -> Result<(), CoreError> {
        let device = device("desktop-linux-1080p", DeviceStrictness::Strict)?;
        let policy = build_chromium_mobile_policy(&device)?;
        assert!(!policy.cdp_device_metrics.mobile);
        assert!(!policy.cdp_touch_enabled);
        assert!(!policy.ua_ch_mobile);
        assert!(policy.sandbox_preserved && policy.gpu_acceleration_preserved);
        assert_eq!(policy.args.len(), 2);
        assert_eq!(policy.args[0], "--start-maximized");
        Ok(())
    }

    #[test]
    fn iphone_like_mode_does_not_export_mobile_client_hints() -> Result<(), CoreError> {
        let mut device = device("iphone-16-pro-sim", DeviceStrictness::TestingOnly)?;
        device.ua_ch_platform = Some("fixture".into());
        device.ua_ch_model = Some("fixture".into());
        device.ua_ch_platform_version = Some("fixture".into());
        let policy = build_chromium_mobile_policy(&device)?;
        assert!(policy.cdp_device_metrics.mobile && policy.cdp_touch_enabled);
        assert!(!policy.ua_ch_mobile);
        assert_eq!(
            (
                policy.ua_ch_platform,
                policy.ua_ch_model,
                policy.ua_ch_platform_version
            ),
            (None, None, None)
        );
        assert_eq!(policy.evidence, device.evidence);
        Ok(())
    }

    #[test]
    fn rejects_wrong_engine_invalid_state_and_false_evidence() -> Result<(), CoreError> {
        let device = device("android-pixel-9", DeviceStrictness::Strict)?;
        let mut wrong_engine = device.clone();
        wrong_engine.engine_family = EngineFamily::Firefox;
        let mut invalid_geometry = device.clone();
        invalid_geometry.geometry.viewport_width = 0;
        let mut invalid_interaction = device.clone();
        invalid_interaction.interaction.max_touch_points = 0;
        let mut false_runtime = device.clone();
        false_runtime.evidence.claims_safari_webkit_runtime = true;
        let mut false_hardware = device;
        false_hardware.evidence.claims_genuine_phone = true;
        for invalid in [
            wrong_engine,
            invalid_geometry,
            invalid_interaction,
            false_runtime,
            false_hardware,
        ] {
            assert_eq!(
                build_chromium_mobile_policy(&invalid)
                    .err()
                    .map(|error| error.code),
                Some(ErrorCode::InvalidConfiguration)
            );
        }
        Ok(())
    }
}
