//! Validates `devices/catalog-v1.json` and checks parity with `core_identity::builtin_catalog()`.

use std::fs;
use std::path::Path;

use core_identity::{DeviceCatalog, builtin_catalog};

/// Validates the on-disk device catalog and verifies exact parity with the embedded catalog.
pub fn verify_device_catalog(repo_root: &Path) -> Result<(String, usize), String> {
    let path = repo_root.join("devices").join("catalog-v1.json");
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let on_disk = DeviceCatalog::from_json_str(&raw)
        .map_err(|err| format!("invalid {}: {}", path.display(), err.message))?;
    let embedded = builtin_catalog()
        .map_err(|err| format!("invalid embedded device catalog: {}", err.message))?;
    if on_disk != embedded {
        return Err(format!(
            "on-disk {} differs from embedded core-identity device catalog",
            path.display()
        ));
    }
    Ok((on_disk.catalog_version, on_disk.presets.len()))
}
