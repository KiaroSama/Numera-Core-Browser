//! Provenance-backed versioned device catalog and honest mobile resolution.

use std::collections::BTreeSet;
use std::fmt;

use core_contracts::CoreError;
use core_domain::{DeviceMode, EngineFamily, ErrorCode, HostPlatform};
use serde::{Deserialize, Serialize};

use crate::{ScreenGeometry, error};

const BUILTIN_CATALOG_JSON: &str = include_str!("../../../devices/catalog-v1.json");
const FORBIDDEN_CLAIM_MARKERS: [&str; 4] = [
    "undetectable",
    "genuine phone",
    "genuine safari",
    "safari runtime",
];

/// Validated ASCII lowercase kebab-case identifier for a catalog device preset.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DevicePresetId(String);

impl DevicePresetId {
    /// Parses and validates a device preset identifier (`^[a-z0-9][a-z0-9-]*[a-z0-9]$`, 2..=64).
    pub fn parse(raw: impl Into<String>) -> Result<Self, CoreError> {
        let value = raw.into();
        let bytes = value.as_bytes();
        let valid_len = (2..=64).contains(&bytes.len());
        let valid_edges = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.last().is_some_and(u8::is_ascii_alphanumeric);
        let valid_chars = bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-');
        if !valid_len || !valid_edges || !valid_chars || value.contains("--") {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "device preset id must be 2..=64 ASCII lowercase kebab-case characters",
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DevicePresetId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value).map_err(|err| err.message)
    }
}

impl From<DevicePresetId> for String {
    fn from(value: DevicePresetId) -> Self {
        value.0
    }
}

impl fmt::Display for DevicePresetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// W3C Media Queries Level 4 orientation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceOrientation {
    Portrait,
    Landscape,
}

impl DeviceOrientation {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "portrait" | "portrait-primary" => Ok(Self::Portrait),
            "landscape" | "landscape-primary" => Ok(Self::Landscape),
            _ => Err(error(
                ErrorCode::InvalidConfiguration,
                "device orientation must be portrait or landscape",
            )),
        }
    }

    #[must_use]
    pub const fn css_media_orientation(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
        }
    }

    #[must_use]
    pub const fn screen_orientation_type(self) -> &'static str {
        match self {
            Self::Portrait => "portrait-primary",
            Self::Landscape => "landscape-primary",
        }
    }

    #[must_use]
    pub const fn screen_orientation_angle(self) -> u16 {
        match self {
            Self::Portrait => 0,
            Self::Landscape => 90,
        }
    }
}

/// W3C Media Queries Level 4 pointer accuracy keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerAccuracy {
    None,
    Coarse,
    Fine,
}

impl PointerAccuracy {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "coarse" => Ok(Self::Coarse),
            "fine" => Ok(Self::Fine),
            _ => Err(error(
                ErrorCode::InvalidConfiguration,
                "pointer accuracy must be none, coarse, or fine",
            )),
        }
    }

    #[must_use]
    pub const fn as_css_keyword(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Coarse => "coarse",
            Self::Fine => "fine",
        }
    }
}

/// W3C Media Queries Level 4 hover capability keyword.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoverCapability {
    None,
    Hover,
}

impl HoverCapability {
    #[must_use]
    pub const fn as_css_keyword(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Hover => "hover",
        }
    }
}

/// Coherent touch, pointer, and hover interaction model per W3C MQ4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InteractionCapabilities {
    pub max_touch_points: u8,
    pub pointer: PointerAccuracy,
    pub any_pointer: PointerAccuracy,
    pub hover: HoverCapability,
    pub any_hover: HoverCapability,
}

impl InteractionCapabilities {
    /// Validates internal W3C MQ4 coherence and compatibility with `device_mode`.
    pub fn validate(self, device_mode: DeviceMode) -> Result<(), CoreError> {
        if self.pointer != PointerAccuracy::None && self.any_pointer == PointerAccuracy::None {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "any-pointer cannot be none when primary pointer is present",
            ));
        }
        if self.hover == HoverCapability::Hover && self.any_hover == HoverCapability::None {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "any-hover cannot be none when primary hover is enabled",
            ));
        }
        match device_mode {
            DeviceMode::Desktop => {
                if self.pointer == PointerAccuracy::Coarse && self.hover == HoverCapability::None {
                    return Err(error(
                        ErrorCode::InvalidConfiguration,
                        "desktop mode cannot declare touch-only coarse/no-hover primary interaction",
                    ));
                }
            }
            DeviceMode::AndroidEmulated | DeviceMode::IosEmulated => {
                if self.max_touch_points == 0
                    || self.pointer != PointerAccuracy::Coarse
                    || self.any_pointer != PointerAccuracy::Coarse
                    || self.hover != HoverCapability::None
                    || self.any_hover != HoverCapability::None
                {
                    return Err(error(
                        ErrorCode::InvalidConfiguration,
                        "mobile device modes require max_touch_points > 0, pointer/any-pointer coarse, and hover/any-hover none",
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Strictness policy for resolving limited device/engine combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStrictness {
    Strict,
    TestingOnly,
}

/// Exact engine build metadata against which a device preset is resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBuild {
    pub engine_family: EngineFamily,
    pub engine_version: String,
    pub host_platform: HostPlatform,
}

impl EngineBuild {
    pub fn validate(&self) -> Result<(), CoreError> {
        let trimmed = self.engine_version.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "engine_build.engine_version must be a non-empty printable string",
            ));
        }
        Ok(())
    }
}

/// Provenance record for a versioned device catalog entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceProvenance {
    pub source_kind: String,
    pub source_reference: String,
    pub verified_utc: String,
    pub catalog_revision: u32,
}

/// One preset entry in `devices/catalog-v1.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevicePreset {
    pub preset_id: DevicePresetId,
    pub display_name: String,
    pub device_mode: DeviceMode,
    pub native_os_runtime: String,
    pub provenance: DeviceProvenance,
    pub base_orientation: DeviceOrientation,
    pub geometry: ScreenGeometry,
    pub interaction: InteractionCapabilities,
    pub navigator_platform: String,
    pub mobile_network_hint: Option<String>,
    pub ua_ch_model: Option<String>,
    pub ua_ch_platform: Option<String>,
    pub ua_ch_platform_version: Option<String>,
    pub requires_testing_only_on_desktop_engines: bool,
}

/// Versioned device catalog separate from engine binary versions and profile seeds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceCatalog {
    pub schema_version: u32,
    pub catalog_version: String,
    pub presets: Vec<DevicePreset>,
}

impl DeviceCatalog {
    /// Parses and validates a catalog from JSON text.
    pub fn from_json_str(raw: &str) -> Result<Self, CoreError> {
        let catalog: Self = serde_json::from_str(raw).map_err(|err| {
            error(
                ErrorCode::InvalidConfiguration,
                &format!("invalid device catalog JSON: {err}"),
            )
        })?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Validates catalog invariants, geometry/orientation coherence, and honest naming.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != 1 {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "device catalog schema_version must equal 1",
            ));
        }
        if self.catalog_version.trim().is_empty() {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "device catalog_version must be non-empty",
            ));
        }
        if self.presets.is_empty() {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "device catalog must contain at least one preset",
            ));
        }
        let mut seen_ids = BTreeSet::new();
        let mut seen_modes = BTreeSet::new();
        for preset in &self.presets {
            if !seen_ids.insert(preset.preset_id.clone()) {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    &format!("duplicate device preset_id: {}", preset.preset_id),
                ));
            }
            if preset.display_name.trim().is_empty()
                || preset.native_os_runtime.trim().is_empty()
                || preset.navigator_platform.trim().is_empty()
            {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "device preset display_name, native_os_runtime, and navigator_platform must be non-empty",
                ));
            }
            let lowered = preset.display_name.to_ascii_lowercase();
            if FORBIDDEN_CLAIM_MARKERS
                .iter()
                .any(|marker| lowered.contains(marker))
            {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "device preset display_name must not make dishonest undetectability or Safari runtime claims",
                ));
            }
            if preset.provenance.source_kind.trim().is_empty()
                || preset.provenance.source_reference.trim().is_empty()
                || preset.provenance.verified_utc.trim().is_empty()
                || preset.provenance.catalog_revision == 0
            {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "device preset provenance fields must be non-empty with catalog_revision >= 1",
                ));
            }
            preset.geometry.validate()?;
            validate_geometry_orientation(&preset.geometry, preset.base_orientation)?;
            preset.interaction.validate(preset.device_mode)?;
            if preset.device_mode == DeviceMode::IosEmulated
                && !preset.requires_testing_only_on_desktop_engines
            {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "ios-emulated presets must require testing-only mode on desktop Chromium/Firefox engines",
                ));
            }
            seen_modes.insert(preset.device_mode);
        }
        for required in [
            DeviceMode::Desktop,
            DeviceMode::AndroidEmulated,
            DeviceMode::IosEmulated,
        ] {
            if !seen_modes.contains(&required) {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "device catalog must cover desktop, android-emulated, and ios-emulated modes",
                ));
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn preset(&self, preset_id: &DevicePresetId) -> Option<&DevicePreset> {
        self.presets.iter().find(|p| &p.preset_id == preset_id)
    }

    /// Returns the default preset ID for a given `DeviceMode` and host platform.
    pub fn default_preset_id(
        &self,
        device_mode: DeviceMode,
        host_platform: HostPlatform,
    ) -> Result<DevicePresetId, CoreError> {
        let preferred = match (device_mode, host_platform) {
            (DeviceMode::Desktop, HostPlatform::WindowsX8664) => "desktop-windows-1080p",
            (DeviceMode::Desktop, HostPlatform::LinuxX8664) => "desktop-linux-1080p",
            (DeviceMode::AndroidEmulated, _) => "android-pixel-9",
            (DeviceMode::IosEmulated, _) => "iphone-16-pro-sim",
        };
        if let Ok(id) = DevicePresetId::parse(preferred)
            && self.preset(&id).is_some()
        {
            return Ok(id);
        }
        self.presets
            .iter()
            .find(|preset| preset.device_mode == device_mode)
            .map(|preset| preset.preset_id.clone())
            .ok_or_else(|| {
                error(
                    ErrorCode::InvalidConfiguration,
                    "no catalog preset found for requested device_mode",
                )
            })
    }
}

/// Loads and validates the built-in provenance-backed `devices/catalog-v1.json`.
pub fn builtin_catalog() -> Result<DeviceCatalog, CoreError> {
    DeviceCatalog::from_json_str(BUILTIN_CATALOG_JSON)
}

/// Honest evidence report describing tested behaviors and exact limitations for one engine/build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceEvidence {
    pub catalog_version: String,
    pub engine_family: EngineFamily,
    pub engine_version: String,
    pub host_platform: HostPlatform,
    pub strictness: DeviceStrictness,
    pub runtime_identity_claim: String,
    pub claims_safari_webkit_runtime: bool,
    pub claims_genuine_phone: bool,
    pub ua_client_hints_supported: bool,
    pub tested_behaviors: Vec<String>,
    pub limitations: Vec<String>,
}

/// Fully resolved device simulation profile bound to an exact engine build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveDevice {
    pub preset_id: DevicePresetId,
    pub display_name: String,
    pub device_mode: DeviceMode,
    pub engine_family: EngineFamily,
    pub engine_version: String,
    pub orientation: DeviceOrientation,
    pub geometry: ScreenGeometry,
    pub interaction: InteractionCapabilities,
    pub mobile_network_hint: Option<String>,
    pub navigator_platform: String,
    pub user_agent_mobile: bool,
    pub ua_ch_model: Option<String>,
    pub ua_ch_platform: Option<String>,
    pub ua_ch_platform_version: Option<String>,
    pub media_constraints_note: String,
    pub testing_only_accepted: bool,
    pub evidence: DeviceEvidence,
}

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

fn validate_geometry_orientation(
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let Err(err) = resolve_device(&preset_id, &firefox_build(), DeviceStrictness::Strict)
        else {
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
}
