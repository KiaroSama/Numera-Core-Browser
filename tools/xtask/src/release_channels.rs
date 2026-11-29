//! Validates `release/channels/stable.json` and `release/schemas/*.json` for Phase G09.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelManifest {
    schema_version: u32,
    channel: String,
    tuf_spec_version: String,
    upstream_watch_schedule_hours: u32,
    client_periodic_check_hours: u32,
    requires_signed_promotion: bool,
    components: BTreeMap<String, ComponentChannelEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentChannelEntry {
    upstream_observed_version: String,
    approved_version: String,
    publisher_authorization_state: String,
    ci_provenance_separate_from_publisher: bool,
    auto_stable_default: bool,
}

/// Validates checked-in release channel metadata and schemas in `xtask contracts-check`.
pub fn verify_release_channels(repo_root: &Path) -> Result<(usize, usize), String> {
    let channel_path = repo_root
        .join("release")
        .join("channels")
        .join("stable.json");
    let raw = fs::read_to_string(&channel_path)
        .map_err(|err| format!("failed to read {}: {err}", channel_path.display()))?;
    let manifest: ChannelManifest = serde_json::from_str(&raw)
        .map_err(|err| format!("invalid {}: {err}", channel_path.display()))?;
    if manifest.schema_version != 1 {
        return Err(format!(
            "unexpected {} schema_version={}",
            channel_path.display(),
            manifest.schema_version
        ));
    }
    if manifest.channel != "stable"
        || !manifest.tuf_spec_version.starts_with("1.0.")
        || manifest.upstream_watch_schedule_hours != 6
        || manifest.client_periodic_check_hours != 24
        || !manifest.requires_signed_promotion
    {
        return Err(format!(
            "invalid channel invariants in {}",
            channel_path.display()
        ));
    }
    for required in ["core", "chromium", "firefox"] {
        let entry = manifest.components.get(required).ok_or_else(|| {
            format!(
                "{} missing required component '{required}'",
                channel_path.display()
            )
        })?;
        if entry.upstream_observed_version.trim().is_empty()
            || entry.approved_version.trim().is_empty()
            || entry.publisher_authorization_state.trim().is_empty()
            || !entry.ci_provenance_separate_from_publisher
            || !entry.auto_stable_default
        {
            return Err(format!(
                "invalid component '{required}' entry in {}",
                channel_path.display()
            ));
        }
    }

    let schemas_dir = repo_root.join("release").join("schemas");
    let mut schema_count = 0usize;
    for name in ["tuf-metadata.schema.json", "channel-promotion.schema.json"] {
        let p = schemas_dir.join(name);
        let content = fs::read_to_string(&p)
            .map_err(|err| format!("failed to read {}: {err}", p.display()))?;
        let val: serde_json::Value = serde_json::from_str(&content)
            .map_err(|err| format!("invalid JSON schema {}: {err}", p.display()))?;
        if val.get("$schema").is_none() || val.get("title").is_none() {
            return Err(format!("schema {} missing $schema or title", p.display()));
        }
        schema_count += 1;
    }

    Ok((manifest.components.len(), schema_count))
}
