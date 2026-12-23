//! Core types for device catalog presets, interaction models, and resolved devices.

use std::fmt;

use core_contracts::CoreError;
use core_domain::{DeviceMode, EngineFamily, ErrorCode, HostPlatform};
use serde::{Deserialize, Serialize};

use crate::{ScreenGeometry, error};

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
