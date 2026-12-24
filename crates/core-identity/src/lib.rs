//! Deterministic identity resolution and observation reporting.
#![forbid(unsafe_code)]

pub mod derive;
pub mod device_catalog;
pub mod report;
pub mod resolve;

pub use derive::{
    DerivationRevision, DerivedValue, FieldDomain, derive_profile_value, seed_commitment,
};
pub use device_catalog::{
    DeviceCatalog, DeviceEvidence, DeviceOrientation, DevicePreset, DevicePresetId,
    DeviceProvenance, DeviceStrictness, EffectiveDevice, EngineBuild, HoverCapability,
    InteractionCapabilities, PointerAccuracy, builtin_catalog, resolve_device,
    resolve_device_with_overrides,
};
pub use report::{
    ContextObservation, ExecutionContextKind, IdentityEvidence, IdentityMismatch, ObservationSet,
    verify_observed_identity,
};
pub use resolve::{
    EffectiveIdentity, EngineCapabilities, FieldProvenance, GraphicsBackend, GraphicsBackendReport,
    HostFacts, ScreenGeometry, cohesive_os_fonts, desktop_touch_pointer_warnings,
    identity_coherence_warnings, is_software_renderer_name, normalize_font_allowlist,
    resolve_identity, validate_timezone, webgl_coherence_warnings,
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};

fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unprobed_graphics_never_claims_acceleration() -> Result<(), CoreError> {
        let mut graphics = HostFacts::for_current_host().graphics;
        graphics.validate()?;
        graphics.hardware_accelerated = true;
        assert!(graphics.validate().is_err());
        graphics.hardware_accelerated = false;
        graphics.fallback_reason = None;
        assert!(graphics.validate().is_err());
        Ok(())
    }

    #[test]
    fn geometry_rejects_oversized_viewports_and_nan() -> Result<(), CoreError> {
        let mut geometry = ScreenGeometry {
            screen_width: 320,
            screen_height: 240,
            avail_width: 320,
            avail_height: 240,
            viewport_width: 320,
            viewport_height: 240,
            device_pixel_ratio: 0.5,
        };
        geometry.validate()?;
        geometry.viewport_width = 321;
        assert!(geometry.validate().is_err());
        geometry.viewport_width = 320;
        geometry.device_pixel_ratio = f64::NAN;
        assert!(geometry.validate().is_err());
        Ok(())
    }
}
