//! Validation of the native Chromium identity patch inventory and regression fixtures.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use core_identity::{EffectiveIdentity, ObservationSet, verify_observed_identity};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityPatchInventory {
    schema_version: u32,
    engine_family: String,
    entries: Vec<IdentityPatchEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityPatchEntry {
    id: String,
    rationale: String,
    upstream_version: String,
    license: String,
    affected_surface: String,
    regression_fixture: String,
    rebase_condition: String,
    status: PatchEntryStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PatchEntryStatus {
    Cataloged,
    Applied,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityFixture {
    fixture_id: String,
    description: String,
    expected_passed: bool,
    expected_mismatch_count: usize,
    effective_identity: EffectiveIdentity,
    observation_set: ObservationSet,
}

pub fn verify_identity_inventory_and_fixtures(
    repo_root: &Path,
    applied_series_ids: &BTreeSet<String>,
) -> Result<(usize, usize), String> {
    let inventory_path = repo_root.join("engines/chromium/patches/identity/inventory.json");
    let raw = fs::read_to_string(&inventory_path)
        .map_err(|e| format!("failed to read {}: {e}", inventory_path.display()))?;
    let inventory: IdentityPatchInventory = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid {}: {e}", inventory_path.display()))?;

    if inventory.schema_version != 1 {
        return Err(format!(
            "inventory.json schema_version must be 1, found {}",
            inventory.schema_version
        ));
    }
    if inventory.engine_family != "chromium" {
        return Err(format!(
            "inventory.json engine_family must be 'chromium', found '{}'",
            inventory.engine_family
        ));
    }
    if inventory.entries.is_empty() {
        return Err("inventory.json must contain at least one entry".to_owned());
    }

    let mut seen_ids = BTreeSet::new();
    for entry in &inventory.entries {
        if !is_ascii_kebab(&entry.id) {
            return Err(format!(
                "inventory entry id '{}' must be non-empty ASCII kebab-case",
                entry.id
            ));
        }
        if !seen_ids.insert(entry.id.clone()) {
            return Err(format!("duplicate inventory entry id '{}'", entry.id));
        }
        for (field, value) in [
            ("rationale", entry.rationale.as_str()),
            ("upstream_version", entry.upstream_version.as_str()),
            ("license", entry.license.as_str()),
            ("affected_surface", entry.affected_surface.as_str()),
            ("rebase_condition", entry.rebase_condition.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(format!(
                    "inventory entry '{}' has empty field '{field}'",
                    entry.id
                ));
            }
        }
        if !entry
            .regression_fixture
            .starts_with("tests/fixtures/identity/")
            || entry.regression_fixture.contains("..")
        {
            return Err(format!(
                "inventory entry '{}' regression_fixture '{}' must point under tests/fixtures/identity/",
                entry.id, entry.regression_fixture
            ));
        }
        let fixture_path = repo_root.join(&entry.regression_fixture);
        if !fixture_path.is_file() {
            return Err(format!(
                "inventory entry '{}' references missing fixture {}",
                entry.id,
                fixture_path.display()
            ));
        }
        if entry.status == PatchEntryStatus::Applied && !applied_series_ids.contains(&entry.id) {
            return Err(format!(
                "inventory entry '{}' has status 'applied' without a matching entry in series.json",
                entry.id
            ));
        }
    }

    let fixtures_dir = repo_root.join("tests/fixtures/identity");
    if !fixtures_dir.is_dir() {
        return Err(format!("missing directory {}", fixtures_dir.display()));
    }
    let mut fixture_count = 0usize;
    let mut seen_fixture_ids = BTreeSet::new();
    for item in fs::read_dir(&fixtures_dir)
        .map_err(|e| format!("failed to read {}: {e}", fixtures_dir.display()))?
    {
        let entry = item.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let body = fs::read_to_string(&path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let fixture: IdentityFixture =
            serde_json::from_str(&body).map_err(|e| format!("invalid {}: {e}", path.display()))?;
        if !is_ascii_kebab(&fixture.fixture_id) || fixture.description.trim().is_empty() {
            return Err(format!(
                "fixture {} has invalid fixture_id or empty description",
                path.display()
            ));
        }
        if !seen_fixture_ids.insert(fixture.fixture_id.clone()) {
            return Err(format!("duplicate fixture_id '{}'", fixture.fixture_id));
        }
        fixture
            .effective_identity
            .geometry
            .validate()
            .map_err(|e| format!("fixture {} geometry invalid: {e}", path.display()))?;
        fixture
            .effective_identity
            .graphics
            .validate()
            .map_err(|e| format!("fixture {} graphics invalid: {e}", path.display()))?;
        let evidence =
            verify_observed_identity(&fixture.effective_identity, &fixture.observation_set)
                .map_err(|e| format!("fixture {} verification error: {e}", path.display()))?;
        if evidence.passed != fixture.expected_passed
            || evidence.mismatches.len() != fixture.expected_mismatch_count
        {
            return Err(format!(
                "fixture {} expected passed={} mismatches={}, got passed={} mismatches={}",
                path.display(),
                fixture.expected_passed,
                fixture.expected_mismatch_count,
                evidence.passed,
                evidence.mismatches.len()
            ));
        }
        fixture_count += 1;
    }
    if fixture_count < 3 {
        return Err(format!(
            "expected at least 3 identity regression fixtures, found {fixture_count}"
        ));
    }
    Ok((inventory.entries.len(), fixture_count))
}

fn is_ascii_kebab(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.ends_with('-')
        && !value.contains("--")
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
