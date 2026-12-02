//! Chromium source pins, build policy, and checkpoint input identity.

pub mod checkpoint;
pub mod chromium_toolchain;
pub mod package;
pub mod preflight;
pub mod source;
pub mod stage_runtime;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::Path,
};

use core_domain::EngineFamily;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type BuildTarget = core_domain::HostPlatform;

const DEPOT_TOOLS_URL: &str = "https://chromium.googlesource.com/chromium/tools/depot_tools.git";
const CHROMIUM_ARCHIVES: &str =
    "https://commondatastorage.googleapis.com/chromium-browser-official/";
const TARGETS: [(BuildTarget, &str, &str); 2] = [
    (BuildTarget::WindowsX8664, "windows", "win"),
    (BuildTarget::LinuxX8664, "linux", "linux"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChromiumSourceLock {
    pub schema_version: u32,
    pub engine_family: EngineFamily,
    pub depot_tools: DepotToolsPin,
    pub targets: BTreeMap<BuildTarget, TargetSourcePin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepotToolsPin {
    pub repo_url: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetSourcePin {
    pub upstream_version: String,
    pub milestone: u32,
    pub branch_position: u64,
    pub git_revision: String,
    pub tarball_url: String,
    pub tarball_sha256: String,
    pub tarball_sha512: String,
    pub build_config_path: String,
    pub component_revisions: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBuildConfig {
    pub schema_version: u32,
    pub target: BuildTarget,
    pub min_free_disk_gib: u64,
    pub min_ram_gib: u64,
    pub checkpoint_stages: u32,
    pub branding: BrandingConfig,
    pub gn_args: BTreeMap<String, GnArgValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrandingConfig {
    pub product_name: String,
    pub claims_identity_features: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GnArgValue {
    Bool(bool),
    Int(i64),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchSeries {
    pub schema_version: u32,
    pub engine_family: EngineFamily,
    pub entries: Vec<PatchEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchEntry {
    pub id: String,
    pub path: String,
    pub sha256: String,
    pub upstream_version: String,
    pub license: String,
    pub rationale: String,
    pub affected_surface: String,
    pub regression_fixture: String,
    pub rebase_condition: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BuildInputKey(pub String);

impl BuildInputKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BuildInputKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub struct ValidatedChromiumManifests {
    pub source_lock: ChromiumSourceLock,
    pub build_configs: BTreeMap<BuildTarget, EngineBuildConfig>,
    pub patch_series: PatchSeries,
    pub source_lock_sha256: String,
    config_bytes: BTreeMap<BuildTarget, Vec<u8>>,
    patch_series_bytes: Vec<u8>,
}

pub fn load_and_validate_chromium_manifests(
    repo_root: &Path,
) -> Result<ValidatedChromiumManifests, String> {
    let root = repo_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let lock_bytes = read_repo_file(&root, "engines/chromium/lock.json")?;
    let source_lock = serde_json::from_slice::<ChromiumSourceLock>(&lock_bytes)
        .map_err(|error| format!("Chromium source lock: {error}"))?;
    validate_lock(&source_lock)?;

    let mut build_configs = BTreeMap::new();
    let mut config_bytes = BTreeMap::new();
    for (target, os, gn_os) in TARGETS {
        let path = format!("engines/chromium/build/{os}.toml");
        let bytes = read_repo_file(&root, &path)?;
        let text = std::str::from_utf8(&bytes).map_err(|error| format!("{path}: {error}"))?;
        let config = toml::from_str(text).map_err(|error| format!("{path}: {error}"))?;
        validate_config(&config, target, gn_os).map_err(|error| format!("{path}: {error}"))?;
        build_configs.insert(target, config);
        config_bytes.insert(target, bytes);
    }

    let patch_series_bytes = read_repo_file(&root, "engines/chromium/patches/series.json")?;
    let patch_series = serde_json::from_slice(&patch_series_bytes)
        .map_err(|error| format!("Chromium patch series: {error}"))?;
    validate_patches(&root, &patch_series)?;

    Ok(ValidatedChromiumManifests {
        source_lock,
        build_configs,
        patch_series,
        source_lock_sha256: hex::encode(Sha256::digest(lock_bytes)),
        config_bytes,
        patch_series_bytes,
    })
}

pub fn compute_input_key(
    manifests: &ValidatedChromiumManifests,
    target: BuildTarget,
    toolchain_key: &str,
) -> Result<BuildInputKey, String> {
    if toolchain_key.trim().is_empty() {
        return Err("The toolchain key must not be blank.".into());
    }
    let pin = manifests
        .source_lock
        .targets
        .get(&target)
        .ok_or("Missing target pin.")?;
    let config = manifests
        .config_bytes
        .get(&target)
        .ok_or("Missing target configuration.")?;
    let bytes = serde_json::to_vec(&(
        target,
        pin,
        &manifests.source_lock.depot_tools.revision,
        config,
        &manifests.patch_series_bytes,
        toolchain_key,
    ))
    .map_err(|error| error.to_string())?;
    Ok(BuildInputKey(format!(
        "sha256:{}",
        hex::encode(Sha256::digest(bytes))
    )))
}

fn validate_lock(lock: &ChromiumSourceLock) -> Result<(), String> {
    if lock.schema_version != 1 || lock.engine_family != EngineFamily::Chromium {
        return Err("Source lock must describe Chromium schema version 1.".into());
    }
    if lock.depot_tools.repo_url != DEPOT_TOOLS_URL || !lower_hex(&lock.depot_tools.revision, 40) {
        return Err("Invalid official depot_tools URL or Git revision.".into());
    }
    for (target, os, _) in TARGETS {
        let pin = lock
            .targets
            .get(&target)
            .ok_or_else(|| format!("Missing {os} target pin."))?;
        let version = &pin.upstream_version;
        if version.split('.').count() != 4
            || !version
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
            || version
                .split('.')
                .next()
                .and_then(|part| part.parse::<u32>().ok())
                != Some(pin.milestone)
            || pin.milestone < 100
            || pin.branch_position == 0
        {
            return Err(format!(
                "Invalid {os} version, milestone, or branch position."
            ));
        }
        if !lower_hex(&pin.git_revision, 40)
            || !lower_hex(&pin.tarball_sha256, 64)
            || !lower_hex(&pin.tarball_sha512, 128)
        {
            return Err(format!("Invalid {os} Git revision or source digest."));
        }
        if pin.tarball_url != format!("{CHROMIUM_ARCHIVES}chromium-{version}-lite.tar.xz")
            || pin.build_config_path != format!("engines/chromium/build/{os}.toml")
        {
            return Err(format!(
                "Invalid {os} official source URL or build configuration path."
            ));
        }
        if pin.component_revisions.is_empty()
            || !pin.component_revisions.iter().all(|(name, revision)| {
                name.starts_with(|c: char| c.is_ascii_lowercase())
                    && name.bytes().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')
                    })
                    && lower_hex(revision, 40)
            })
        {
            return Err(format!("Invalid {os} component revision map."));
        }
    }
    Ok(())
}

fn validate_config(
    config: &EngineBuildConfig,
    target: BuildTarget,
    gn_os: &str,
) -> Result<(), String> {
    if config.schema_version != 1 || config.target != target {
        return Err("Build configuration schema or target does not match the source lock.".into());
    }
    if config.min_free_disk_gib == 0
        || config.min_ram_gib < 8
        || !(1..=12).contains(&config.checkpoint_stages)
    {
        return Err("Invalid disk, memory, or checkpoint stage threshold.".into());
    }
    if config.branding.product_name != "Numera Chromium Core"
        || config.branding.claims_identity_features
    {
        return Err("Branding must use Numera Chromium Core without identity claims.".into());
    }
    let args = &config.gn_args;
    let off = Some(&GnArgValue::Bool(false));
    if args
        .get("enable_nacl")
        .is_some_and(|value| *value != GnArgValue::Bool(false))
        || args.get("is_official_build") != off
    {
        return Err("Development builds must not enable NaCl or official build mode.".into());
    }
    for name in [
        "use_sandbox",
        "enable_sandbox",
        "use_seccomp_bpf",
        "enable_seccomp_bpf",
    ] {
        if args
            .get(name)
            .is_some_and(|value| *value != GnArgValue::Bool(true))
        {
            return Err(format!("GN argument {name} must not disable the sandbox."));
        }
    }
    for (name, expected) in [("target_os", gn_os), ("target_cpu", "x64")] {
        if !matches!(args.get(name), Some(GnArgValue::Str(value)) if value == expected) {
            return Err(format!("GN argument {name} does not match the target."));
        }
    }
    if !args.keys().all(|name| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    }) {
        return Err("Invalid GN argument name.".into());
    }
    Ok(())
}

fn validate_patches(root: &Path, series: &PatchSeries) -> Result<(), String> {
    if series.schema_version != 1 || series.engine_family != EngineFamily::Chromium {
        return Err("Patch series must describe Chromium schema version 1.".into());
    }
    let mut ids = BTreeSet::new();
    for entry in &series.entries {
        if [
            &entry.id,
            &entry.path,
            &entry.upstream_version,
            &entry.license,
            &entry.rationale,
            &entry.affected_surface,
            &entry.regression_fixture,
            &entry.rebase_condition,
        ]
        .iter()
        .any(|value| value.trim().is_empty())
            || !ids.insert(entry.id.as_str())
            || !lower_hex(&entry.sha256, 64)
        {
            return Err(
                "Patch entries need unique IDs, complete metadata, and SHA-256 digests.".into(),
            );
        }
        let bytes = read_repo_file(root, &entry.path)?;
        if hex::encode(Sha256::digest(bytes)) != entry.sha256 {
            return Err(format!(
                "Patch {} does not match its SHA-256 digest.",
                entry.id
            ));
        }
    }
    Ok(())
}

pub(super) fn read_repo_file(root: &Path, path: &str) -> Result<Vec<u8>, String> {
    if path.contains(['\\', ':']) || path.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err(format!("Invalid repository-relative path: {path}"));
    }
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|error| format!("{path}: {error}"))?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err(format!(
            "Expected a regular file inside the repository: {path}"
        ));
    }
    fs::read(resolved).map_err(|error| format!("{path}: {error}"))
}

fn lower_hex(value: &str, width: usize) -> bool {
    value.len() == width
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_key_is_stable_but_changes_with_inputs() -> Result<(), String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manifests = load_and_validate_chromium_manifests(&root)?;
        let target = BuildTarget::LinuxX8664;
        let key = compute_input_key(&manifests, target, "toolchain-a")?;
        assert_eq!(key, compute_input_key(&manifests, target, "toolchain-a")?);
        assert_ne!(key, compute_input_key(&manifests, target, "toolchain-b")?);
        manifests
            .config_bytes
            .get_mut(&target)
            .ok_or("Missing config")?
            .push(b'\n');
        assert_ne!(key, compute_input_key(&manifests, target, "toolchain-a")?);
        Ok(())
    }

    #[test]
    fn rejects_unpinned_sources_and_sandbox_changes() -> Result<(), String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manifests = load_and_validate_chromium_manifests(&root)?;
        let target = BuildTarget::LinuxX8664;
        let pin = manifests
            .source_lock
            .targets
            .get_mut(&target)
            .ok_or("Missing pin")?;
        pin.tarball_url.push_str("?changed");
        assert!(validate_lock(&manifests.source_lock).is_err());
        let config = manifests
            .build_configs
            .get_mut(&target)
            .ok_or("Missing config")?;
        config
            .gn_args
            .insert("use_sandbox".into(), GnArgValue::Bool(false));
        assert!(validate_config(config, target, "linux").is_err());
        Ok(())
    }
}
