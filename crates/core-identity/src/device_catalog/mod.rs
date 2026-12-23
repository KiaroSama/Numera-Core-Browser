//! Provenance-backed versioned device catalog and honest mobile resolution.

mod catalog;
mod resolve_device;
#[cfg(test)]
mod tests;
mod types;

pub use catalog::{DeviceCatalog, builtin_catalog};
pub use resolve_device::{resolve_device, resolve_device_with_overrides};
pub use types::{
    DeviceEvidence, DeviceOrientation, DevicePreset, DevicePresetId, DeviceProvenance,
    DeviceStrictness, EffectiveDevice, EngineBuild, HoverCapability, InteractionCapabilities,
    PointerAccuracy,
};
