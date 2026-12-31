//! NCB-2 contract schema parity, golden fixture verification, and license inventory checks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use core_contracts::{decode_request, export_schemas};
use jiff::Timestamp;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::evidence::{EvidenceOutcome, EvidenceRecord};

const EXPECTED_LICENSE_BLOB_SHA1: &str = "373e1b5b82fb98ca689731c206faa0661153941a";
const FIRST_PARTY_LICENSE_ID: &str = "LicenseRef-Noncommercial-Network-ShareAlike-1.0";

#[derive(Debug, Deserialize)]
struct LicenseInventory {
    schema_version: u32,
    entries: Vec<LicenseEntry>,
}

#[derive(Debug, Deserialize)]
struct LicenseEntry {
    id: String,
    kind: String,
    disposition: String,
    license_expression: String,
    license_paths: Vec<String>,
    notice_paths: Vec<String>,
    ships_in: Vec<String>,
    #[serde(default)]
    license_git_blob: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
}

/// Runs `xtask contracts-check` across schemas, golden fixtures, theme tokens, and license inventory.
pub fn run_contracts_check(
    repo_root: &Path,
    update_schemas: bool,
) -> Result<EvidenceRecord, String> {
    let mut details = Vec::new();

    let schemas_dir = repo_root.join("contracts").join("ncb-2").join("schemas");
    let schema_count = verify_or_update_schemas(&schemas_dir, update_schemas)?;
    details.push(format!("schemas_verified={schema_count}"));

    let fixtures_dir = repo_root.join("contracts").join("ncb-2").join("fixtures");
    let (pos_count, neg_count) = verify_fixtures(&fixtures_dir)?;
    details.push(format!("positive_fixtures_verified={pos_count}"));
    details.push(format!("negative_fixtures_verified={neg_count}"));

    let theme_path = repo_root
        .join("contracts")
        .join("ncb-2")
        .join("theme-tokens-v1.json");
    verify_json_file(&theme_path)?;
    details.push("theme_tokens_valid=true".to_owned());
    let bundle = crate::conformance::verify_bundle(repo_root)?;
    details.push(format!(
        "conformance_bundle_digest={}",
        bundle.bundle_digest
    ));

    let inv_count = verify_license_inventory(repo_root)?;
    details.push(format!("license_inventory_entries={inv_count}"));

    let chromium_manifests = crate::build::load_and_validate_chromium_manifests(repo_root)?;
    details.push(format!(
        "chromium_targets_verified={}",
        chromium_manifests.source_lock.targets.len()
    ));
    details.push(format!(
        "chromium_patches_verified={}",
        chromium_manifests.patch_series.entries.len()
    ));

    let applied_ids: BTreeSet<String> = chromium_manifests
        .patch_series
        .entries
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    let (identity_entries, identity_fixtures) =
        crate::identity_inventory::verify_identity_inventory_and_fixtures(repo_root, &applied_ids)?;
    details.push(format!(
        "identity_patch_inventory_entries={identity_entries}"
    ));
    details.push(format!(
        "identity_regression_fixtures_verified={identity_fixtures}"
    ));

    let (ff_targets, ff_patches) = crate::firefox_manifests::verify_firefox_manifests(repo_root)?;
    details.push(format!("firefox_targets_verified={ff_targets}"));
    details.push(format!("firefox_patches_verified={ff_patches}"));

    let (catalog_ver, preset_count) = crate::device_catalog::verify_device_catalog(repo_root)?;
    details.push(format!("device_catalog_version={catalog_ver}"));
    details.push(format!("device_catalog_presets_verified={preset_count}"));

    let (channel_components, release_schemas) =
        crate::release_channels::verify_release_channels(repo_root)?;
    details.push(format!(
        "release_channel_components_verified={channel_components}"
    ));
    details.push(format!("release_schemas_verified={release_schemas}"));
    details.extend(crate::packaging_check::verify_packaging_and_theme_contracts(repo_root)?);
    let acceptance_summary = crate::acceptance::verify_acceptance_matrix(repo_root)?;
    details.push(format!(
        "acceptance_records_verified={} (pass={}, blocked={}, not_run={}, fail={})",
        acceptance_summary.total,
        acceptance_summary.pass,
        acceptance_summary.blocked,
        acceptance_summary.not_run,
        acceptance_summary.fail
    ));
    let workloads_count = crate::benchmark::verify_workloads_manifest(repo_root)?;
    details.push(format!("benchmark_workloads_verified={workloads_count}"));

    let line_cap_files = verify_source_line_budgets(repo_root)?;
    details.push(format!("source_files_under_800_lines={line_cap_files}"));

    Ok(EvidenceRecord {
        check_id: "G01.contracts-check".to_owned(),
        phase: "G01".to_owned(),
        timestamp_utc: Timestamp::now().to_string(),
        outcome: EvidenceOutcome::Pass,
        summary: "NCB-2 schemas, golden fixtures, theme tokens, license inventory, and file line limits verified".to_owned(),
        details,
    })
}

fn verify_or_update_schemas(schemas_dir: &Path, update: bool) -> Result<usize, String> {
    let exported = export_schemas();
    if exported.is_empty() {
        return Err("export_schemas returned zero schemas".to_owned());
    }

    let mut expected_bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, value) in exported {
        let mut rendered = serde_json::to_string_pretty(&value)
            .map_err(|e| format!("failed to format schema {name}: {e}"))?;
        rendered.push('\n');
        expected_bytes.insert(name.to_owned(), rendered.into_bytes());
    }

    if update {
        fs::create_dir_all(schemas_dir)
            .map_err(|e| format!("failed to create {}: {e}", schemas_dir.display()))?;
        for (name, bytes) in &expected_bytes {
            let path = schemas_dir.join(name);
            fs::write(&path, bytes)
                .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        }
    }

    if !schemas_dir.is_dir() {
        return Err(format!(
            "schemas directory missing: {} (run xtask contracts-check --update-schemas)",
            schemas_dir.display()
        ));
    }

    let mut disk_files = BTreeSet::new();
    for entry in fs::read_dir(schemas_dir)
        .map_err(|e| format!("failed to read {}: {e}", schemas_dir.display()))?
    {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        if entry.path().is_file() {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            disk_files.insert(file_name);
        }
    }

    let expected_names: BTreeSet<String> = expected_bytes.keys().cloned().collect();
    if disk_files != expected_names {
        let missing: Vec<_> = expected_names.difference(&disk_files).cloned().collect();
        let extra: Vec<_> = disk_files.difference(&expected_names).cloned().collect();
        return Err(format!(
            "schema file set drift in {}: missing={missing:?}, extra={extra:?}",
            schemas_dir.display()
        ));
    }

    for (name, expected) in &expected_bytes {
        let path = schemas_dir.join(name);
        let actual =
            fs::read(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let norm_actual = normalize_lf(&actual);
        if norm_actual != *expected {
            return Err(format!(
                "schema drift detected in {} (run xtask contracts-check --update-schemas)",
                path.display()
            ));
        }
    }

    Ok(expected_bytes.len())
}

fn verify_fixtures(fixtures_dir: &Path) -> Result<(usize, usize), String> {
    let pos_dir = fixtures_dir.join("positive");
    let neg_dir = fixtures_dir.join("negative");

    let pos_files = sorted_files_in(&pos_dir)?;
    if pos_files.is_empty() {
        return Err(format!(
            "no positive fixtures found in {}",
            pos_dir.display()
        ));
    }
    for path in &pos_files {
        let raw = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let normalized = normalize_lf(&raw);
        if let Err(err_env) = decode_request(&normalized) {
            return Err(format!(
                "positive fixture {} unexpectedly rejected: {:?} ({})",
                path.display(),
                err_env.error.code,
                err_env.error.message
            ));
        }
    }

    let neg_files = sorted_files_in(&neg_dir)?;
    if neg_files.is_empty() {
        return Err(format!(
            "no negative fixtures found in {}",
            neg_dir.display()
        ));
    }
    for path in &neg_files {
        let raw = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        if decode_request(&raw).is_ok() {
            return Err(format!(
                "negative fixture {} unexpectedly accepted by decode_request",
                path.display()
            ));
        }
    }

    Ok((pos_files.len(), neg_files.len()))
}

fn verify_license_inventory(repo_root: &Path) -> Result<usize, String> {
    let inv_path = repo_root.join("licenses").join("inventory.json");
    let raw = fs::read_to_string(&inv_path)
        .map_err(|e| format!("failed to read {}: {e}", inv_path.display()))?;
    let inv: LicenseInventory = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid JSON in {}: {e}", inv_path.display()))?;

    if inv.schema_version != 1 {
        return Err(format!(
            "unexpected licenses/inventory.json schema_version={}",
            inv.schema_version
        ));
    }

    let mut seen_ids = BTreeSet::new();
    let mut found_first_party = false;

    for entry in &inv.entries {
        if !seen_ids.insert(entry.id.clone()) {
            return Err(format!("duplicate license inventory id: {}", entry.id));
        }
        if entry.disposition == "reference_only" && !entry.ships_in.is_empty() {
            return Err(format!(
                "reference_only entry {} must have empty ships_in",
                entry.id
            ));
        }
        for rel in entry.license_paths.iter().chain(entry.notice_paths.iter()) {
            let full = repo_root.join(rel);
            if !full.is_file() {
                return Err(format!(
                    "license inventory {} cites missing file {}",
                    entry.id, rel
                ));
            }
        }
        if let Some(digest) = entry.sha256.as_deref() {
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err(format!(
                    "license inventory {} has invalid sha256 digest (expected 64 lowercase hex)",
                    entry.id
                ));
            }
            if entry.kind == "asset" {
                let asset_rel = match entry.id.as_str() {
                    "numera-brand-logo" => Some("assets/branding/logo.svg"),
                    "numera-chrome-emblem" => Some("assets/branding/numera-chromium.svg"),
                    "numera-firefox-emblem" => Some("assets/branding/numera-firefox.svg"),
                    _ => None,
                };
                if let Some(rel_path) = asset_rel {
                    let asset_path = repo_root.join(rel_path);
                    if asset_path.is_file() {
                        let actual =
                            hex::encode(Sha256::digest(fs::read(&asset_path).map_err(|e| {
                                format!("failed to read {}: {e}", asset_path.display())
                            })?));
                        if actual != digest {
                            return Err(format!(
                                "license inventory {} sha256 mismatch for {rel_path}: expected {digest}, actual {actual}",
                                entry.id
                            ));
                        }
                    }
                }
            }
        }
        if entry.kind == "first_party" {
            found_first_party = true;
            if entry.license_expression != FIRST_PARTY_LICENSE_ID {
                return Err(format!(
                    "first_party license_expression must be {FIRST_PARTY_LICENSE_ID}, got {}",
                    entry.license_expression
                ));
            }
            if entry.license_git_blob.as_deref() != Some(EXPECTED_LICENSE_BLOB_SHA1) {
                return Err(format!(
                    "first_party license_git_blob mismatch: expected {EXPECTED_LICENSE_BLOB_SHA1}"
                ));
            }
        }
    }

    if !found_first_party {
        return Err("licenses/inventory.json missing first_party entry".to_owned());
    }

    Ok(inv.entries.len())
}

fn verify_json_file(path: &Path) -> Result<(), String> {
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let _: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?;
    Ok(())
}

fn verify_source_line_budgets(repo_root: &Path) -> Result<usize, String> {
    let mut checked = 0usize;
    for dir in ["apps", "crates", "tools", "tests"] {
        let root = repo_root.join(dir);
        if !root.is_dir() {
            continue;
        }
        let mut stack = vec![root];
        while let Some(curr) = stack.pop() {
            for entry in fs::read_dir(&curr)
                .map_err(|e| format!("failed to read {}: {e}", curr.display()))?
            {
                let entry = entry.map_err(|e| format!("dir entry err: {e}"))?;
                let path = entry.path();
                if path.is_dir() {
                    let skip = matches!(
                        path.file_name().and_then(|n| n.to_str()),
                        Some(
                            "target"
                                | "node_modules"
                                | ".next"
                                | "out"
                                | "dist"
                                | "gen"
                                | "coverage"
                        )
                    );
                    if !skip {
                        stack.push(path);
                    }
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let content = fs::read_to_string(&path)
                        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                    let line_count = content.lines().count();
                    if line_count > 800 {
                        return Err(format!(
                            "file {} has {line_count} lines (exceeds 800-line hard limit)",
                            path.display()
                        ));
                    }
                    checked += 1;
                }
            }
        }
    }
    Ok(checked)
}

fn sorted_files_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.is_dir() {
        return Err(format!("missing directory: {}", dir.display()));
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("failed to read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("dir entry err: {e}"))?;
        let path = entry.path();
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn normalize_lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            out.push(b'\n');
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}
