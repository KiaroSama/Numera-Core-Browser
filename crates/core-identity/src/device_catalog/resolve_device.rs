//! Honest device resolution and orientation rotation logic.

use core_contracts::CoreError;
use core_domain::{DeviceMode, EngineFamily, ErrorCode};

use super::catalog::{DeviceCatalog, builtin_catalog};
use super::types::{
    DeviceEvidence, DeviceOrientation, DevicePresetId, DeviceStrictness, EffectiveDevice,
    EngineBuild, InteractionCapabilities,
};
use crate::{ScreenGeometry, error};

impl EffectiveDevice {
    /// Rotates geometry and orientation atomically, keeping DPR, interaction, and engine intact.
    pub fn with_orientation(&self, target: DeviceOrientation) -> Result<Self, CoreError> {
        let mut rotated = self.clone();
        rotated.orientation = target;
        rotated.geometry = orient_geometry(&self.geometry, target)?;
        validate_geometry_orientation(&rotated.geometry, rotated.orientation)?;
        Ok(rotated)
    }
}

/// Resolves a preset from the built-in catalog against an exact engine build and strictness level.
pub fn resolve_device(
    preset_id: &DevicePresetId,
    engine_build: &EngineBuild,
    strictness: DeviceStrictness,
) -> Result<EffectiveDevice, CoreError> {
    let catalog = builtin_catalog()?;
    resolve_device_with_overrides(&catalog, preset_id, engine_build, strictness, None, None)
}

/// Resolves a preset from a supplied catalog with optional orientation and interaction overrides.
pub fn resolve_device_with_overrides(
    catalog: &DeviceCatalog,
    preset_id: &DevicePresetId,
    engine_build: &EngineBuild,
    strictness: DeviceStrictness,
    requested_orientation: Option<DeviceOrientation>,
    requested_interaction: Option<InteractionCapabilities>,
) -> Result<EffectiveDevice, CoreError> {
    catalog.validate()?;
    engine_build.validate()?;
    let preset = catalog.preset(preset_id).ok_or_else(|| {
        error(
            ErrorCode::InvalidConfiguration,
            &format!("unknown device preset_id: {preset_id}"),
        )
    })?;

    let testing_only_accepted = if preset.requires_testing_only_on_desktop_engines {
        match strictness {
            DeviceStrictness::Strict => {
                return Err(error(
                    ErrorCode::UnsupportedCapability,
                    "iPhone-like simulation cannot claim genuine Apple Safari/WebKit runtime on desktop Chromium or Firefox; pass testing_only strictness for explicit layout/touch simulation",
                ));
            }
            DeviceStrictness::TestingOnly => true,
        }
    } else {
        false
    };

    let interaction = requested_interaction.unwrap_or(preset.interaction);
    interaction.validate(preset.device_mode)?;

    let orientation = requested_orientation.unwrap_or(preset.base_orientation);
    let geometry = orient_geometry(&preset.geometry, orientation)?;
    validate_geometry_orientation(&geometry, orientation)?;

    let ua_client_hints_supported = matches!(engine_build.engine_family, EngineFamily::Chromium);
    let (ua_ch_model, ua_ch_platform, ua_ch_platform_version) =
        if ua_client_hints_supported && preset.device_mode != DeviceMode::IosEmulated {
            (
                preset.ua_ch_model.clone(),
                preset.ua_ch_platform.clone(),
                preset.ua_ch_platform_version.clone(),
            )
        } else {
            (None, None, None)
        };

    let engine_label = match engine_build.engine_family {
        EngineFamily::Chromium => "desktop Chromium (Blink/V8)",
        EngineFamily::Firefox => "desktop Firefox (Gecko/SpiderMonkey)",
    };
    let runtime_identity_claim = match preset.device_mode {
        DeviceMode::Desktop => format!("{engine_label} native desktop session"),
        DeviceMode::AndroidEmulated => {
            format!("{engine_label} simulating Android mobile layout, touch, and media queries")
        }
        DeviceMode::IosEmulated => format!(
            "{engine_label} in testing_only iPhone-like layout/touch simulation (NOT Apple Safari/WebKit)"
        ),
    };

    let mut tested_behaviors = vec![
        format!(
            "viewport_and_screen_geometry:{}x{}@dpr={}",
            geometry.viewport_width, geometry.viewport_height, geometry.device_pixel_ratio
        ),
        format!(
            "orientation_media_and_screen_api:{}:{}:{}deg",
            orientation.css_media_orientation(),
            orientation.screen_orientation_type(),
            orientation.screen_orientation_angle()
        ),
        format!(
            "interaction_media_queries:touch={}:pointer={}:any_pointer={}:hover={}:any_hover={}",
            interaction.max_touch_points,
            interaction.pointer.as_css_keyword(),
            interaction.any_pointer.as_css_keyword(),
            interaction.hover.as_css_keyword(),
            interaction.any_hover.as_css_keyword()
        ),
        "worker_parent_identity_parity_checked".to_owned(),
    ];
    if ua_client_hints_supported && preset.device_mode == DeviceMode::AndroidEmulated {
        tested_behaviors.push("chromium_ua_client_hints_mobile_coherence".to_owned());
    } else if engine_build.engine_family == EngineFamily::Firefox {
        tested_behaviors.push("firefox_native_touch_pointer_prefs_without_ua_ch".to_owned());
    }

    let mut limitations = vec![
        "desktop_tls_stack: TLS/HTTP2 fingerprints remain those of the selected desktop engine, not mobile baseband/OS networking".to_owned(),
        "no_hardware_attestation: Play Integrity, SafetyNet, DeviceCheck, and App Attest are unsupported".to_owned(),
        "desktop_media_and_drm: hardware mobile DRM (Widevine L1 / FairPlay) and mobile-only codec profiles are unavailable".to_owned(),
        "no_undetectability_guarantee: simulation is honest desktop emulation, never a genuine phone".to_owned(),
    ];
    if engine_build.engine_family == EngineFamily::Firefox {
        limitations.push(
            "firefox_no_ua_client_hints: navigator.userAgentData is intentionally absent on Gecko"
                .to_owned(),
        );
    }
    if preset.device_mode == DeviceMode::IosEmulated {
        limitations.push(
            "non_safari_runtime: iPhone-like mode preserves desktop Chromium/Firefox engine identity and does NOT provide Apple Safari, WebKit JS engine, or iOS WebKit APIs".to_owned(),
        );
    }

    let media_constraints_note = match preset.device_mode {
        DeviceMode::Desktop => "desktop_codecs_and_gpu_defaults".to_owned(),
        DeviceMode::AndroidEmulated => {
            "android_mobile_viewport_with_desktop_media_codecs_no_widevine_l1".to_owned()
        }
        DeviceMode::IosEmulated => {
            "iphone_viewport_testing_only_desktop_media_codecs_no_fairplay_no_webkit".to_owned()
        }
    };

    let evidence = DeviceEvidence {
        catalog_version: catalog.catalog_version.clone(),
        engine_family: engine_build.engine_family,
        engine_version: engine_build.engine_version.clone(),
        host_platform: engine_build.host_platform,
        strictness,
        runtime_identity_claim,
        claims_safari_webkit_runtime: false,
        claims_genuine_phone: false,
        ua_client_hints_supported,
        tested_behaviors,
        limitations,
    };

    Ok(EffectiveDevice {
        preset_id: preset.preset_id.clone(),
        display_name: preset.display_name.clone(),
        device_mode: preset.device_mode,
        engine_family: engine_build.engine_family,
        engine_version: engine_build.engine_version.clone(),
        orientation,
        geometry,
        interaction,
        mobile_network_hint: preset.mobile_network_hint.clone(),
        navigator_platform: preset.navigator_platform.clone(),
        user_agent_mobile: preset.device_mode != DeviceMode::Desktop,
        ua_ch_model,
        ua_ch_platform,
        ua_ch_platform_version,
        media_constraints_note,
        testing_only_accepted,
        evidence,
    })
}

pub(crate) fn validate_geometry_orientation(
    geometry: &ScreenGeometry,
    orientation: DeviceOrientation,
) -> Result<(), CoreError> {
    let matches = match orientation {
        DeviceOrientation::Portrait => {
            geometry.screen_height >= geometry.screen_width
                && geometry.viewport_height >= geometry.viewport_width
        }
        DeviceOrientation::Landscape => {
            geometry.screen_width > geometry.screen_height
                && geometry.viewport_width > geometry.viewport_height
        }
    };
    if !matches {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "screen and viewport dimensions contradict requested orientation",
        ));
    }
    Ok(())
}

fn orient_geometry(
    base: &ScreenGeometry,
    target: DeviceOrientation,
) -> Result<ScreenGeometry, CoreError> {
    let (screen_short, screen_long) = order_pair(base.screen_width, base.screen_height);
    let (avail_short, avail_long) = order_pair(base.avail_width, base.avail_height);
    let (vp_short, vp_long) = order_pair(base.viewport_width, base.viewport_height);

    let rotated = match target {
        DeviceOrientation::Portrait => ScreenGeometry {
            screen_width: screen_short,
            screen_height: screen_long,
            avail_width: avail_short,
            avail_height: avail_long,
            viewport_width: vp_short,
            viewport_height: vp_long,
            device_pixel_ratio: base.device_pixel_ratio,
        },
        DeviceOrientation::Landscape => ScreenGeometry {
            screen_width: screen_long,
            screen_height: screen_short,
            avail_width: avail_long,
            avail_height: avail_short,
            viewport_width: vp_long,
            viewport_height: vp_short,
            device_pixel_ratio: base.device_pixel_ratio,
        },
    };
    rotated.validate()?;
    Ok(rotated)
}

const fn order_pair(a: u32, b: u32) -> (u32, u32) {
    if a <= b { (a, b) } else { (b, a) }
}
