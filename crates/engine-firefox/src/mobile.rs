//! Firefox preferences and BiDi settings for a resolved device simulation.

use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::{DeviceMode, EngineFamily, ErrorCode};
use core_identity::{
    DeviceEvidence, DeviceOrientation, DevicePresetId, EffectiveDevice, HoverCapability,
    InteractionCapabilities, PointerAccuracy, ScreenGeometry,
};
use serde::{Deserialize, Serialize};

use crate::{FirefoxPrefValue, core_error, render_user_js};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FirefoxBidiViewport {
    pub width: u32,
    pub height: u32,
    pub device_pixel_ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirefoxBidiOrientation {
    pub orientation_type: String,
    pub angle: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FirefoxMobilePolicy {
    pub preset_id: DevicePresetId,
    pub device_mode: DeviceMode,
    pub orientation: DeviceOrientation,
    pub geometry: ScreenGeometry,
    pub interaction: InteractionCapabilities,
    pub prefs: BTreeMap<String, FirefoxPrefValue>,
    pub bidi_viewport: FirefoxBidiViewport,
    pub bidi_orientation: FirefoxBidiOrientation,
    pub ua_client_hints_exposed: bool,
    pub gpu_acceleration_preserved: bool,
    pub evidence: DeviceEvidence,
}

pub fn build_firefox_mobile_policy(
    device: &EffectiveDevice,
) -> Result<FirefoxMobilePolicy, CoreError> {
    if device.engine_family != EngineFamily::Firefox {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Firefox mobile settings require a device resolved for Firefox.",
        ));
    }
    device.geometry.validate()?;
    device.interaction.validate(device.device_mode)?;
    if device.evidence.claims_safari_webkit_runtime
        || device.evidence.claims_genuine_phone
        || device.evidence.ua_client_hints_supported
    {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Firefox desktop simulation cannot claim Safari, a physical phone, or UA Client Hints support.",
        ));
    }

    use FirefoxPrefValue::{Bool, Int, Str};
    let geometry = &device.geometry;
    let interaction = device.interaction;
    let touch_enabled = interaction.max_touch_points > 0;
    let prefs = BTreeMap::from([
        (
            "dom.w3c_touch_events.enabled".into(),
            Int(i64::from(touch_enabled)),
        ),
        (
            "devtools.responsive.touchSimulation.enabled".into(),
            Bool(touch_enabled),
        ),
        (
            "ui.primaryPointerCapabilities".into(),
            Int(pointer_pref(interaction.pointer)),
        ),
        (
            "ui.allPointerCapabilities".into(),
            Int(pointer_pref(interaction.any_pointer)),
        ),
        (
            "ui.primaryHoverCapabilities".into(),
            Int(i64::from(interaction.hover == HoverCapability::Hover)),
        ),
        (
            "ui.allHoverCapabilities".into(),
            Int(i64::from(interaction.any_hover == HoverCapability::Hover)),
        ),
        (
            "layout.css.devPixelsPerPx".into(),
            Str(geometry.device_pixel_ratio.to_string()),
        ),
    ]);
    render_user_js(&prefs)?;

    Ok(FirefoxMobilePolicy {
        preset_id: device.preset_id.clone(),
        device_mode: device.device_mode,
        orientation: device.orientation,
        geometry: geometry.clone(),
        interaction,
        prefs,
        bidi_viewport: FirefoxBidiViewport {
            width: geometry.viewport_width,
            height: geometry.viewport_height,
            device_pixel_ratio: geometry.device_pixel_ratio,
        },
        bidi_orientation: FirefoxBidiOrientation {
            orientation_type: device.orientation.screen_orientation_type().into(),
            angle: device.orientation.screen_orientation_angle(),
        },
        ua_client_hints_exposed: false,
        gpu_acceleration_preserved: true,
        evidence: device.evidence.clone(),
    })
}

const fn pointer_pref(pointer: PointerAccuracy) -> i64 {
    match pointer {
        PointerAccuracy::None => 1,
        PointerAccuracy::Coarse => 2,
        PointerAccuracy::Fine => 4,
    }
}

#[cfg(test)]
mod tests {
    use core_domain::HostPlatform;
    use core_identity::{DeviceStrictness, EngineBuild, resolve_device};

    use super::*;

    fn device(preset: &str, strictness: DeviceStrictness) -> Result<EffectiveDevice, CoreError> {
        resolve_device(
            &DevicePresetId::parse(preset)?,
            &EngineBuild {
                engine_family: EngineFamily::Firefox,
                engine_version: "161.0".into(),
                host_platform: HostPlatform::LinuxX8664,
            },
            strictness,
        )
    }

    #[test]
    fn maps_touch_and_desktop_interaction_to_native_preferences() -> Result<(), CoreError> {
        use FirefoxPrefValue::{Bool, Int, Str};

        let mobile = device("android-pixel-9", DeviceStrictness::Strict)?;
        let policy = build_firefox_mobile_policy(&mobile)?;
        assert_eq!(
            policy.prefs,
            BTreeMap::from([
                ("dom.w3c_touch_events.enabled".into(), Int(1)),
                (
                    "devtools.responsive.touchSimulation.enabled".into(),
                    Bool(true)
                ),
                ("ui.primaryPointerCapabilities".into(), Int(2)),
                ("ui.allPointerCapabilities".into(), Int(2)),
                ("ui.primaryHoverCapabilities".into(), Int(0)),
                ("ui.allHoverCapabilities".into(), Int(0)),
                ("layout.css.devPixelsPerPx".into(), Str("2.625".into())),
            ])
        );
        let rendered = render_user_js(&policy.prefs)?;
        assert!(!rendered.contains("dom.maxHardwareConcurrency"));
        assert!(policy.gpu_acceleration_preserved);
        assert!(!policy.ua_client_hints_exposed);
        assert_eq!(policy.evidence, mobile.evidence);

        let desktop = device("desktop-linux-1080p", DeviceStrictness::Strict)?;
        let policy = build_firefox_mobile_policy(&desktop)?;
        assert_eq!(
            policy.prefs.get("dom.w3c_touch_events.enabled"),
            Some(&Int(0))
        );
        assert_eq!(
            policy.prefs.get("ui.primaryPointerCapabilities"),
            Some(&Int(4))
        );
        assert_eq!(
            policy.prefs.get("ui.primaryHoverCapabilities"),
            Some(&Int(1))
        );
        Ok(())
    }

    #[test]
    fn keeps_bidi_orientation_in_sync_with_rotated_viewport() -> Result<(), CoreError> {
        let phone = device("iphone-16-pro-sim", DeviceStrictness::TestingOnly)?;
        let portrait = build_firefox_mobile_policy(&phone)?;
        let rotated = phone.with_orientation(DeviceOrientation::Landscape)?;
        let landscape = build_firefox_mobile_policy(&rotated)?;
        assert_eq!(
            landscape.bidi_viewport,
            FirefoxBidiViewport {
                width: portrait.bidi_viewport.height,
                height: portrait.bidi_viewport.width,
                device_pixel_ratio: portrait.bidi_viewport.device_pixel_ratio,
            }
        );
        assert_eq!(
            landscape.bidi_orientation,
            FirefoxBidiOrientation {
                orientation_type: "landscape-primary".into(),
                angle: 90,
            }
        );
        assert_eq!(landscape.geometry, rotated.geometry);
        assert_eq!(landscape.evidence, rotated.evidence);
        Ok(())
    }

    #[test]
    fn rejects_the_wrong_engine_and_false_runtime_claims() -> Result<(), CoreError> {
        let baseline = device("android-pixel-9", DeviceStrictness::Strict)?;
        for mutate in [
            (|device: &mut EffectiveDevice| device.engine_family = EngineFamily::Chromium)
                as fn(&mut EffectiveDevice),
            |device| device.evidence.claims_safari_webkit_runtime = true,
            |device| device.evidence.claims_genuine_phone = true,
            |device| device.evidence.ua_client_hints_supported = true,
        ] {
            let mut invalid = baseline.clone();
            mutate(&mut invalid);
            assert_eq!(
                build_firefox_mobile_policy(&invalid)
                    .err()
                    .map(|error| error.code),
                Some(ErrorCode::InvalidConfiguration)
            );
        }
        Ok(())
    }

    #[test]
    fn revalidates_geometry_and_interaction() -> Result<(), CoreError> {
        let mut invalid_geometry = device("android-pixel-9", DeviceStrictness::Strict)?;
        let mut invalid_interaction = invalid_geometry.clone();
        invalid_geometry.geometry.viewport_width = invalid_geometry.geometry.screen_width + 1;
        invalid_interaction.interaction.max_touch_points = 0;
        for invalid in [invalid_geometry, invalid_interaction] {
            assert_eq!(
                build_firefox_mobile_policy(&invalid)
                    .err()
                    .map(|error| error.code),
                Some(ErrorCode::InvalidConfiguration)
            );
        }
        Ok(())
    }
}
