//! Loading and validation for the versioned device catalog.

use std::collections::BTreeSet;

use core_contracts::CoreError;
use core_domain::{DeviceMode, ErrorCode, HostPlatform};
use serde::{Deserialize, Serialize};

use super::resolve_device::validate_geometry_orientation;
use super::types::{DevicePreset, DevicePresetId};
use crate::error;

const BUILTIN_CATALOG_JSON: &str = include_str!("../../../../devices/catalog-v1.json");
const FORBIDDEN_CLAIM_MARKERS: [&str; 4] = [
    "undetectable",
    "genuine phone",
    "genuine safari",
    "safari runtime",
];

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

    /// Classifies a preset into one of the five user-facing OS families.
    #[must_use]
    pub fn preset_os_family(preset: &DevicePreset) -> &'static str {
        let rt = preset.native_os_runtime.to_ascii_lowercase();
        let plat = preset.navigator_platform.to_ascii_lowercase();
        if rt.contains("windows") || plat.contains("win") {
            "windows"
        } else if rt.contains("macos") || plat.contains("mac") {
            "macos"
        } else if rt.contains("android") {
            "android"
        } else if rt.contains("ios") || plat.contains("iphone") {
            "ios"
        } else {
            "linux"
        }
    }

    /// Returns all presets belonging to the requested OS family (`windows`, `linux`, `macos`, `android`, `ios`).
    #[must_use]
    pub fn presets_by_os_family(&self, os_family: &str) -> Vec<&DevicePreset> {
        let needle = os_family.trim().to_ascii_lowercase();
        self.presets
            .iter()
            .filter(|preset| Self::preset_os_family(preset) == needle)
            .collect()
    }

    /// Returns the default preset for the requested OS family.
    #[must_use]
    pub fn default_for_os(&self, os_family: &str) -> Option<&DevicePreset> {
        self.presets_by_os_family(os_family).into_iter().next()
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
    static CACHE: std::sync::OnceLock<Result<DeviceCatalog, CoreError>> =
        std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| DeviceCatalog::from_json_str(BUILTIN_CATALOG_JSON))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{DeviceMode, HostPlatform};

    #[test]
    fn builtin_catalog_loads_and_resolves_defaults() -> Result<(), CoreError> {
        let catalog = builtin_catalog()?;
        assert!(!catalog.presets.is_empty());
        for mode in [
            DeviceMode::Desktop,
            DeviceMode::AndroidEmulated,
            DeviceMode::IosEmulated,
        ] {
            for host in [HostPlatform::WindowsX8664, HostPlatform::LinuxX8664] {
                let id = catalog.default_preset_id(mode, host)?;
                assert!(catalog.preset(&id).is_some());
            }
        }
        assert!(DeviceCatalog::from_json_str("{bad").is_err());
        assert!(DeviceCatalog::from_json_str(r#"{"schema_version":99,"presets":[]}"#).is_err());
        let empty = DeviceCatalog {
            schema_version: 1,
            catalog_version: "1".into(),
            presets: Vec::new(),
        };
        assert!(
            empty
                .default_preset_id(DeviceMode::Desktop, HostPlatform::LinuxX8664)
                .is_err()
        );
        for os in ["windows", "linux", "macos", "android", "ios"] {
            assert!(
                !catalog.presets_by_os_family(os).is_empty(),
                "expected presets for {os}"
            );
            assert!(catalog.default_for_os(os).is_some());
        }
        assert!(catalog.presets_by_os_family("unknown").is_empty());
        assert!(catalog.default_for_os("unknown").is_none());
        Ok(())
    }
}
