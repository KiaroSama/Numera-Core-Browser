//! Validation of pinned Firefox source lock, Windows/Linux mozconfigs, and patch series.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use core_domain::{EngineFamily, HostPlatform};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FirefoxSourceLock {
    schema_version: u32,
    engine_family: EngineFamily,
    upstream_version: String,
    esr_reference: String,
    license: String,
    tarball_url: String,
    tarball_sha256: String,
    tarball_sha512: String,
    targets: BTreeMap<HostPlatform, FirefoxTargetConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FirefoxTargetConfig {
    mozconfig_path: String,
    min_ram_gib: u32,
    min_free_disk_gib: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FirefoxPatchSeries {
    schema_version: u32,
    engine_family: EngineFamily,
    entries: Vec<FirefoxPatchEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FirefoxPatchEntry {
    id: String,
    path: String,
    sha256: String,
    upstream_version: String,
    license: String,
    rationale: String,
}

pub fn verify_firefox_manifests(repo_root: &Path) -> Result<(usize, usize), String> {
    let lock_path = repo_root.join("engines/firefox/lock.json");
    let raw_lock = fs::read_to_string(&lock_path)
        .map_err(|e| format!("failed to read {}: {e}", lock_path.display()))?;
    let lock: FirefoxSourceLock = serde_json::from_str(&raw_lock)
        .map_err(|e| format!("invalid {}: {e}", lock_path.display()))?;

    if lock.schema_version != 1 || lock.engine_family != EngineFamily::Firefox {
        return Err(
            "engines/firefox/lock.json must have schema_version=1 and engine_family=firefox".into(),
        );
    }
    if lock.upstream_version.trim().is_empty()
        || lock.esr_reference.trim().is_empty()
        || lock.license != "MPL-2.0"
    {
        return Err(
            "engines/firefox/lock.json missing upstream_version, esr_reference, or MPL-2.0 license"
                .into(),
        );
    }
    if !lock
        .tarball_url
        .starts_with("https://archive.mozilla.org/pub/firefox/releases/")
        || !lock.tarball_url.ends_with(".source.tar.xz")
    {
        return Err(format!(
            "engines/firefox/lock.json tarball_url must point to official Mozilla source tarball: {}",
            lock.tarball_url
        ));
    }
    if !is_lower_hex(&lock.tarball_sha256, 64) || !is_lower_hex(&lock.tarball_sha512, 128) {
        return Err("engines/firefox/lock.json has malformed sha256 or sha512 digest".into());
    }
    let expected_platforms = BTreeSet::from([HostPlatform::WindowsX8664, HostPlatform::LinuxX8664]);
    let actual_platforms: BTreeSet<HostPlatform> = lock.targets.keys().copied().collect();
    if actual_platforms != expected_platforms {
        return Err(
            "engines/firefox/lock.json targets must be strictly windows_x86_64 and linux_x86_64"
                .into(),
        );
    }

    for (platform, target) in &lock.targets {
        if target.min_ram_gib < 8 || target.min_free_disk_gib < 30 {
            return Err(format!(
                "firefox target {platform:?} resource minima are below Mozilla source-build thresholds"
            ));
        }
        if !target.mozconfig_path.starts_with("engines/firefox/build/")
            || target.mozconfig_path.contains("..")
        {
            return Err(format!(
                "firefox target {platform:?} mozconfig_path '{}' must stay under engines/firefox/build/",
                target.mozconfig_path
            ));
        }
        let moz_path = repo_root.join(&target.mozconfig_path);
        let moz = fs::read_to_string(&moz_path)
            .map_err(|e| format!("failed to read {}: {e}", moz_path.display()))?;
        if moz.contains("--enable-artifact-builds") {
            return Err(format!(
                "{} must NOT enable artifact builds (full source build required)",
                moz_path.display()
            ));
        }
        for required in [
            "--enable-application=browser",
            "--disable-artifact-builds",
            "--enable-release",
        ] {
            if !moz.contains(required) {
                return Err(format!(
                    "{} missing required option '{required}'",
                    moz_path.display()
                ));
            }
        }
    }

    let series_path = repo_root.join("engines/firefox/patches/series.json");
    let raw_series = fs::read_to_string(&series_path)
        .map_err(|e| format!("failed to read {}: {e}", series_path.display()))?;
    let series: FirefoxPatchSeries = serde_json::from_str(&raw_series)
        .map_err(|e| format!("invalid {}: {e}", series_path.display()))?;
    if series.schema_version != 1 || series.engine_family != EngineFamily::Firefox {
        return Err("engines/firefox/patches/series.json must have schema_version=1 and engine_family=firefox".into());
    }
    let mut seen_ids = BTreeSet::new();
    for entry in &series.entries {
        if entry.id.trim().is_empty()
            || !seen_ids.insert(entry.id.clone())
            || !is_lower_hex(&entry.sha256, 64)
            || entry.upstream_version.trim().is_empty()
            || entry.license.trim().is_empty()
            || entry.rationale.trim().is_empty()
        {
            return Err(format!(
                "invalid Firefox patch entry '{}' in series.json",
                entry.id
            ));
        }
        let patch_dir = repo_root.join("engines/firefox/patches");
        let Some(filename) = entry.path.strip_prefix("engines/firefox/patches/") else {
            return Err(format!("Firefox patch '{}' has an invalid path", entry.id));
        };
        if !filename.ends_with(".patch") || filename.contains(['/', '\\', ':']) {
            return Err(format!("Firefox patch '{}' has an invalid path", entry.id));
        }
        let patch_path = patch_dir.join(filename);
        if !fs::symlink_metadata(&patch_path).is_ok_and(|metadata| metadata.is_file()) {
            return Err(format!(
                "Firefox patch '{}' is not a regular file",
                entry.id
            ));
        }
        let bytes = fs::read(patch_path)
            .map_err(|error| format!("Firefox patch '{}' could not be read: {error}", entry.id))?;
        if hex::encode(Sha256::digest(bytes)) != entry.sha256 {
            return Err(format!("Firefox patch '{}' SHA-256 mismatch", entry.id));
        }
    }

    Ok((lock.targets.len(), series.entries.len()))
}

fn is_lower_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
