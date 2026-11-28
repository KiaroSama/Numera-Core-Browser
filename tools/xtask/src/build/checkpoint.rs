//! Checkpoint manifests bind a complete payload tree to one stage and input key.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use serde::{Deserialize, Serialize, de};
use sha2::{Digest, Sha256};

use super::{BuildInputKey, BuildTarget, lower_hex};

pub const CHECKPOINT_MANIFEST: &str = "checkpoint-manifest.json";
pub(super) const MAX_STAGES: u32 = 12;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointManifest {
    pub schema_version: u32,
    pub target: BuildTarget,
    pub input_key: BuildInputKey,
    pub stage_index: u32,
    pub total_stages: u32,
    pub cold_bootstrap: bool,
    #[serde(deserialize_with = "unique_files")]
    pub files: BTreeMap<String, String>,
}

pub fn create_checkpoint(
    checkpoint_dir: &Path,
    target: BuildTarget,
    input_key: &BuildInputKey,
    stage_index: u32,
    total_stages: u32,
    cold_bootstrap: bool,
) -> Result<CheckpointManifest, String> {
    validate_stage(input_key, stage_index, total_stages, cold_bootstrap)?;
    let files = inventory_tree(checkpoint_dir, Some(CHECKPOINT_MANIFEST))?;
    if files.is_empty() {
        return Err("A checkpoint must include at least one payload file.".into());
    }
    let manifest = CheckpointManifest {
        schema_version: 1,
        target,
        input_key: input_key.clone(),
        stage_index,
        total_stages,
        cold_bootstrap,
        files,
    };
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("Checkpoint manifest exceeds its size limit.".into());
    }
    write_new(&checkpoint_dir.join(CHECKPOINT_MANIFEST), &bytes)?;
    Ok(manifest)
}

pub fn verify_checkpoint(
    checkpoint_dir: &Path,
    expected_target: BuildTarget,
    expected_input_key: &BuildInputKey,
    expected_stage: u32,
) -> Result<CheckpointManifest, String> {
    ensure_directory(checkpoint_dir)?;
    let path = checkpoint_dir.join(CHECKPOINT_MANIFEST);
    if !file_metadata(&path)?.is_file() {
        return Err("Checkpoint manifest must be a regular file.".into());
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Cannot read checkpoint manifest: {error}"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("Checkpoint manifest exceeds its size limit.".into());
    }
    let manifest: CheckpointManifest = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid checkpoint manifest: {error}"))?;
    validate_stage(
        &manifest.input_key,
        manifest.stage_index,
        manifest.total_stages,
        manifest.cold_bootstrap,
    )?;
    if manifest.schema_version != 1
        || manifest.target != expected_target
        || &manifest.input_key != expected_input_key
        || manifest.stage_index != expected_stage
    {
        return Err("Checkpoint schema, target, input key, or stage does not match.".into());
    }
    if manifest.files.is_empty() {
        return Err("A checkpoint must include at least one payload file.".into());
    }
    for (path, digest) in &manifest.files {
        validate_relative_path(path)?;
        if !lower_hex(digest, 64) || path.eq_ignore_ascii_case(CHECKPOINT_MANIFEST) {
            return Err("Invalid checkpoint payload digest or reserved path.".into());
        }
    }
    let actual = inventory_tree(checkpoint_dir, Some(CHECKPOINT_MANIFEST))?;
    if actual != manifest.files {
        return Err("Checkpoint payload contains missing, extra, or changed files.".into());
    }
    Ok(manifest)
}

fn validate_stage(key: &BuildInputKey, stage: u32, total: u32, cold: bool) -> Result<(), String> {
    if !key
        .as_str()
        .strip_prefix("sha256:")
        .is_some_and(|hex| lower_hex(hex, 64))
    {
        return Err("Checkpoint input key is not a canonical SHA-256 digest.".into());
    }
    if !(1..=MAX_STAGES).contains(&total) || !(1..=total).contains(&stage) {
        return Err("Checkpoint stage is outside the supported stage range.".into());
    }
    if cold != (stage == 1) {
        return Err("Checkpoint must mark only the first stage as a cold bootstrap.".into());
    }
    Ok(())
}

fn unique_files<'de, D: de::Deserializer<'de>>(
    decoder: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct UniqueFiles;
    impl<'de> de::Visitor<'de> for UniqueFiles {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            output.write_str("a map of unique checkpoint payload paths")
        }

        fn visit_map<M: de::MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
            let mut files = BTreeMap::new();
            while let Some((path, digest)) = input.next_entry()? {
                if files.insert(path, digest).is_some() {
                    return Err(de::Error::custom("Duplicate checkpoint payload path."));
                }
            }
            Ok(files)
        }
    }
    decoder.deserialize_map(UniqueFiles)
}

pub(super) fn validate_relative_path(path: &str) -> Result<(), String> {
    if path.split('/').all(portable_component) {
        Ok(())
    } else {
        Err(format!("Invalid portable relative path: {path:?}."))
    }
}

fn portable_component(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    !component.is_empty()
        && !component.ends_with(['.', ' '])
        && !component.contains(|c: char| {
            c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && !device
}

pub(super) fn inventory_tree(
    root: &Path,
    excluded: Option<&str>,
) -> Result<BTreeMap<String, String>, String> {
    ensure_directory(root)?;
    let mut files = BTreeMap::new();
    let mut dirs = vec![String::new()];
    while let Some(parent) = dirs.pop() {
        let entries = fs::read_dir(root.join(&parent))
            .map_err(|error| format!("Cannot read payload directory: {error}"))?;
        let mut names = BTreeSet::new();
        for entry in entries {
            let entry = entry.map_err(|error| format!("Cannot read payload entry: {error}"))?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Payload file name is not UTF-8.")?;
            if !portable_component(&name) || !names.insert(name.to_lowercase()) {
                return Err(format!(
                    "Non-portable or duplicate payload path component: {name:?}."
                ));
            }
            let kind = file_metadata(&entry.path())?;
            if parent.is_empty()
                && excluded.is_some_and(|excluded| name.eq_ignore_ascii_case(excluded))
            {
                if excluded != Some(&name) || !kind.is_file() {
                    return Err("Invalid reserved manifest path.".into());
                }
                continue;
            }
            let path = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() {
                let digest = hash_file(&entry.path())?;
                files.insert(path, digest);
            } else {
                return Err("Payload contains a special file.".into());
            }
        }
    }
    Ok(files)
}

pub(super) fn ensure_directory(path: &Path) -> Result<(), String> {
    if file_metadata(path)?.is_dir() {
        Ok(())
    } else {
        Err("Payload root must be a directory.".into())
    }
}

pub(super) fn file_metadata(path: &Path) -> Result<fs::Metadata, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect payload path: {error}"))?;
    if meta.file_type().is_symlink() {
        return Err("Payload contains a symbolic link.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("Payload contains a Windows reparse point.".into());
        }
    }
    Ok(meta)
}

pub(super) fn hash_file(path: &Path) -> Result<String, String> {
    let read = || -> std::io::Result<String> {
        let mut file = File::open(path)?;
        let mut sha = Sha256::new();
        let mut buf = [0_u8; 8192];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
        }
        Ok(hex::encode(sha.finalize()))
    };
    read().map_err(|error| format!("Cannot hash payload file: {error}"))
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file =
        File::create_new(path).map_err(|error| format!("Cannot create manifest: {error}"))?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        return Err(match fs::remove_file(path) {
            Ok(()) => format!("Cannot write manifest: {error}"),
            Err(cleanup) => format!(
                "Cannot write manifest: {error}; could not remove the incomplete manifest: {cleanup}"
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: BuildTarget = BuildTarget::LinuxX8664;

    fn key(character: &str) -> BuildInputKey {
        BuildInputKey(format!("sha256:{}", character.repeat(64)))
    }

    fn fixture() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("nested"))?;
        fs::write(dir.path().join("nested/binary"), b"abc")?;
        Ok(dir)
    }

    #[test]
    fn rejects_one_byte_change_missing_and_extra_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = fixture()?;
        let root = dir.path();
        let key = key("a");
        create_checkpoint(root, TARGET, &key, 1, 1, true)?;
        assert!(verify_checkpoint(root, TARGET, &key, 1).is_ok());
        fs::write(root.join("nested/binary"), b"abd")?;
        assert!(verify_checkpoint(root, TARGET, &key, 1).is_err());
        fs::remove_file(root.join("nested/binary"))?;
        assert!(verify_checkpoint(root, TARGET, &key, 1).is_err());
        fs::write(root.join("nested/binary"), b"abc")?;
        fs::write(root.join("extra"), b"data")?;
        assert!(verify_checkpoint(root, TARGET, &key, 1).is_err());
        Ok(())
    }

    #[test]
    fn rejects_paths_that_are_not_portable_relative_paths() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = fixture()?;
        let root = dir.path();
        let key = key("a");
        let checkpoint = create_checkpoint(root, TARGET, &key, 1, 1, true)?;
        for path in [
            "../escape",
            "nested/../escape",
            "/absolute",
            "C:relative",
            "C:/absolute",
            "nested\\windows",
            "nested//binary",
            "NUL",
            "nested/foo.",
        ] {
            let mut changed = checkpoint.clone();
            changed.files.insert(path.to_owned(), "0".repeat(64));
            fs::write(
                root.join(CHECKPOINT_MANIFEST),
                serde_json::to_vec(&changed)?,
            )?;
            let error = verify_checkpoint(root, TARGET, &key, 1)
                .err()
                .ok_or("accepted invalid path")?;
            assert!(error.contains("relative path"), "{error}");
        }
        Ok(())
    }

    #[test]
    fn invalidates_changed_inputs_and_other_stage_or_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = fixture()?;
        let root = dir.path();
        let original = key("a");
        create_checkpoint(root, TARGET, &original, 1, 2, true)?;
        assert!(verify_checkpoint(root, TARGET, &key("b"), 1).is_err());
        assert!(verify_checkpoint(root, TARGET, &original, 2).is_err());
        assert!(verify_checkpoint(root, BuildTarget::WindowsX8664, &original, 1).is_err());
        Ok(())
    }

    #[test]
    fn requires_cold_bootstrap_only_in_first_stage() -> Result<(), Box<dyn std::error::Error>> {
        let dir = fixture()?;
        let root = dir.path();
        let key = key("a");
        assert!(create_checkpoint(root, TARGET, &key, 1, 2, false).is_err());
        assert!(create_checkpoint(root, TARGET, &key, 2, 2, true).is_err());
        assert!(create_checkpoint(root, TARGET, &key, 13, 13, false).is_err());
        let mut manifest = create_checkpoint(root, TARGET, &key, 1, 2, true)?;
        manifest.cold_bootstrap = false;
        fs::write(
            root.join(CHECKPOINT_MANIFEST),
            serde_json::to_vec(&manifest)?,
        )?;
        assert!(verify_checkpoint(root, TARGET, &key, 1).is_err());
        Ok(())
    }
}
