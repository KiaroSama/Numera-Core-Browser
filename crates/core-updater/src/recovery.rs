use crate::policy::UpdateComponent;
use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, PackageDigest, ProfileId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const SCHEMA_FILE: &str = ".numera-profile-schema.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSchemaRecord {
    pub profile_id: ProfileId,
    pub engine_family: EngineFamily,
    pub schema_version: u32,
    pub last_package_digest: PackageDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileUpgradeSnapshot {
    pub snapshot_id: String,
    pub profile_id: ProfileId,
    pub source_schema_version: u32,
    pub source_package_digest: PackageDigest,
    pub snapshot_dir: PathBuf,
    pub file_digests: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackSelection {
    pub component: UpdateComponent,
    pub target_digest: PackageDigest,
    pub profile_state: Option<(PathBuf, ProfileSchemaRecord)>,
    pub restore_snapshot: Option<ProfileUpgradeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollbackResult {
    pub component: UpdateComponent,
    pub active_digest: PackageDigest,
    pub previous_digest: Option<PackageDigest>,
    pub restored_snapshot_id: Option<String>,
}

pub fn upgrade_profile_copy_first(
    profile_dir: &Path,
    record: &mut ProfileSchemaRecord,
    target_schema_version: u32,
    target_digest: &PackageDigest,
    snapshot_root: &Path,
) -> Result<ProfileUpgradeSnapshot, CoreError> {
    if record.schema_version == 0 || target_schema_version < record.schema_version {
        return Err(invalid("Invalid profile schema upgrade."));
    }
    let profile_dir = directory(profile_dir)?;
    let (snapshot_root, missing) = resolve_directory(snapshot_root)?;
    if snapshot_root.starts_with(&profile_dir) {
        return Err(invalid("Snapshot storage must be outside the profile."));
    }
    if missing {
        fs::create_dir_all(&snapshot_root).map_err(|_| blocked())?;
    }
    let snapshot_id = Uuid::new_v4().to_string();
    let parent = snapshot_root.join(record.profile_id.as_str());
    fs::create_dir_all(&parent).map_err(|_| blocked())?;
    let parent = directory(&parent)?;
    if parent.starts_with(&profile_dir) {
        return Err(invalid("Snapshot storage must be outside the profile."));
    }
    if parent.parent() != Some(snapshot_root.as_path()) {
        return Err(invalid(
            "The snapshot parent redirects outside its storage root.",
        ));
    }
    let snapshot_dir = parent.join(&snapshot_id);
    fs::create_dir(&snapshot_dir).map_err(|_| blocked())?;
    let result = (|| {
        let data = snapshot_dir.join("data");
        fs::create_dir(&data).map_err(|_| blocked())?;
        let source = files(&profile_dir, true)?;
        let file_digests = copy_files(&source, &data)?;
        if digests(&files(&profile_dir, true)?)? != file_digests {
            return Err(incompatible(
                "Profile files changed while taking the snapshot.",
            ));
        }
        let snapshot = ProfileUpgradeSnapshot {
            snapshot_id,
            profile_id: record.profile_id.clone(),
            source_schema_version: record.schema_version,
            source_package_digest: record.last_package_digest.clone(),
            snapshot_dir: snapshot_dir.clone(),
            file_digests,
        };
        write_json(&snapshot_dir.join("snapshot-manifest.json"), &snapshot)?;
        verify_upgrade_snapshot(&snapshot)?;
        let mut updated = record.clone();
        updated.schema_version = target_schema_version;
        updated.last_package_digest = target_digest.clone();
        write_json(&profile_dir.join(SCHEMA_FILE), &updated)?;
        *record = updated;
        Ok(snapshot)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&snapshot_dir);
    }
    result
}

pub fn verify_upgrade_snapshot(snapshot: &ProfileUpgradeSnapshot) -> Result<(), CoreError> {
    if snapshot.source_schema_version == 0 || snapshot.file_digests.keys().any(|key| !safe_key(key))
    {
        return Err(incompatible("The profile snapshot manifest is invalid."));
    }
    let dir = snapshot.snapshot_dir.join("data");
    let actual = digests(&files(&dir, false)?)?;
    if actual != snapshot.file_digests {
        return Err(incompatible(
            "The profile snapshot is incomplete or has changed.",
        ));
    }
    Ok(())
}

pub fn restore_profile_snapshot(
    snapshot: &ProfileUpgradeSnapshot,
    profile_dir: &Path,
) -> Result<(), CoreError> {
    verify_upgrade_snapshot(snapshot)?;
    let profile = directory(profile_dir)?;
    let snapshot_dir = directory(&snapshot.snapshot_dir)?;
    if snapshot_dir.starts_with(&profile) || profile.starts_with(&snapshot_dir) {
        return Err(incompatible("Profile and snapshot directories overlap."));
    }
    let parent = profile
        .parent()
        .ok_or_else(|| invalid("Invalid profile directory."))?;
    let id = Uuid::new_v4();
    let staged = parent.join(format!(".numera-restore-{id}"));
    let backup = parent.join(format!(".numera-original-{id}"));
    fs::create_dir(&staged).map_err(|_| blocked())?;
    let result = (|| {
        let data = snapshot_dir.join("data");
        if copy_files(&files(&data, false)?, &staged)? != snapshot.file_digests {
            return Err(incompatible("Restored files do not match the snapshot."));
        }
        fs::rename(&profile, &backup).map_err(|_| blocked())?;
        if fs::rename(&staged, &profile).is_err() {
            fs::rename(&backup, &profile).map_err(|_| recovery_required())?;
            return Err(blocked());
        }
        if !files(&profile, false)
            .and_then(|tree| digests(&tree))
            .is_ok_and(|actual| actual == snapshot.file_digests)
        {
            fs::rename(&profile, &staged).map_err(|_| recovery_required())?;
            fs::rename(&backup, &profile).map_err(|_| recovery_required())?;
            return Err(incompatible("Restored profile verification failed."));
        }
        fs::remove_dir_all(&backup).map_err(|_| recovery_required())
    })();
    if result
        .as_ref()
        .err()
        .is_none_or(|err| err.code != ErrorCode::RecoveryRequired)
        && staged.is_dir()
    {
        let _ = fs::remove_dir_all(&staged);
    }
    result
}
fn directory(path: &Path) -> Result<PathBuf, CoreError> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir()) {
        return Err(incompatible(
            "A regular profile or snapshot directory is required.",
        ));
    }
    path.canonicalize().map_err(|_| blocked())
}
fn resolve_directory(path: &Path) -> Result<(PathBuf, bool), CoreError> {
    if path.is_dir() {
        return Ok((directory(path)?, false));
    }
    let name = path
        .file_name()
        .ok_or_else(|| invalid("Invalid snapshot root."))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (ancestor, _) = resolve_directory(parent)?;
    Ok((ancestor.join(name), true))
}
fn safe_key(key: &str) -> bool {
    key.split('/').all(|part| {
        !matches!(part, "" | "." | "..")
            && !part.contains(['\\', ':', '\0'])
            && !part.ends_with([' ', '.'])
    })
}
fn files(root: &Path, skip_links: bool) -> Result<BTreeMap<String, PathBuf>, CoreError> {
    directory(root)?;
    let mut pending = vec![(String::new(), root.to_owned())];
    let mut regular = BTreeMap::new();
    while let Some((prefix, path)) = pending.pop() {
        for entry in
            fs::read_dir(path).map_err(|_| incompatible("Cannot read the profile tree."))?
        {
            let entry = entry.map_err(|_| incompatible("Cannot read a profile entry."))?;
            let kind = entry.file_type().map_err(|_| blocked())?;
            if kind.is_symlink() && skip_links {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| incompatible("A profile path is not UTF-8."))?;
            let key = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if !safe_key(&key) {
                return Err(incompatible("An unsafe profile path was found."));
            }
            if kind.is_dir() {
                pending.push((key, entry.path()));
            } else if kind.is_file() {
                regular.insert(key, entry.path());
            } else {
                return Err(incompatible(
                    "A profile entry is not a regular file or directory.",
                ));
            }
        }
    }
    Ok(regular)
}
fn sha256(path: &Path) -> Result<String, CoreError> {
    let mut file =
        File::open(path).map_err(|_| incompatible("A snapshot file cannot be opened."))?;
    let mut digest = Sha256::new();
    let mut buf = [0; 8192];
    while let n @ 1.. = file
        .read(&mut buf)
        .map_err(|_| incompatible("A snapshot file cannot be read."))?
    {
        digest.update(&buf[..n]);
    }
    Ok(hex::encode(digest.finalize()))
}
fn digests(files: &BTreeMap<String, PathBuf>) -> Result<BTreeMap<String, String>, CoreError> {
    files
        .iter()
        .map(|(key, path)| Ok((key.clone(), sha256(path)?)))
        .collect()
}

fn copy_files(
    source: &BTreeMap<String, PathBuf>,
    destination: &Path,
) -> Result<BTreeMap<String, String>, CoreError> {
    source
        .iter()
        .map(|(key, original)| {
            let target = destination.join(key);
            let parent = target.parent().ok_or_else(blocked)?;
            fs::create_dir_all(parent).map_err(|_| blocked())?;
            let mut input = File::open(original).map_err(|_| blocked())?;
            let mut output = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
                .map_err(|_| blocked())?;
            io::copy(&mut input, &mut output).map_err(|_| blocked())?;
            output.sync_all().map_err(|_| blocked())?;
            Ok((key.clone(), sha256(&target)?))
        })
        .collect()
}

fn write_json(path: &Path, object: &impl Serialize) -> Result<(), CoreError> {
    let bytes = serde_json::to_vec(object).map_err(|_| blocked())?;
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| blocked())?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|_| blocked())
}
fn invalid(message: &str) -> CoreError {
    crate::error(ErrorCode::InvalidConfiguration, message)
}
fn incompatible(message: &str) -> CoreError {
    crate::error(ErrorCode::IncompatibleProfileData, message)
}
fn blocked() -> CoreError {
    crate::error(
        ErrorCode::UpdateBlocked,
        "The profile recovery transaction could not finish.",
    )
}
fn recovery_required() -> CoreError {
    crate::error(
        ErrorCode::RecoveryRequired,
        "Profile recovery requires inspection of retained files.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_parent_cannot_be_the_profile_directory() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let mut record = ProfileSchemaRecord {
            profile_id: ProfileId::new_v4(),
            engine_family: EngineFamily::Chromium,
            schema_version: 1,
            last_package_digest: PackageDigest::from_bytes(b"v1"),
        };
        let original = record.clone();
        let profile_dir = temp.path().join(record.profile_id.as_str());
        fs::create_dir(&profile_dir)?;
        fs::write(profile_dir.join("Prefs"), b"original")?;

        // A root outside the profile can still resolve its per-profile
        // snapshot parent to the profile itself.
        let result = upgrade_profile_copy_first(
            &profile_dir,
            &mut record,
            2,
            &PackageDigest::from_bytes(b"v2"),
            temp.path(),
        );
        assert!(matches!(
            result,
            Err(ref error) if error.code == ErrorCode::InvalidConfiguration
        ));
        assert_eq!(record, original);
        assert_eq!(fs::read(profile_dir.join("Prefs"))?, b"original");
        assert_eq!(fs::read_dir(&profile_dir)?.count(), 1);
        Ok(())
    }

    #[test]
    fn safe_key_and_upgrade_snapshot_tamper_detection() -> Result<(), Box<dyn std::error::Error>> {
        assert!(safe_key("Default/Cookies"));
        assert!(!safe_key(""));
        assert!(!safe_key("/abs/path"));
        assert!(!safe_key("../escape"));
        assert!(!safe_key("a\\b"));
        assert!(!safe_key("a/./b"));

        let temp = tempfile::tempdir()?;
        let profile_dir = temp.path().join("profile");
        let snap_root = temp.path().join("snapshots");
        fs::create_dir_all(profile_dir.join("Default"))?;
        fs::write(profile_dir.join("Default/Prefs"), b"v1-prefs")?;

        let mut record = ProfileSchemaRecord {
            profile_id: core_domain::ProfileId::new_v4(),
            engine_family: core_domain::EngineFamily::Chromium,
            schema_version: 1,
            last_package_digest: PackageDigest::from_bytes(b"v1"),
        };
        let target_digest = PackageDigest::from_bytes(b"v2");

        // Snapshot root inside profile dir must fail.
        assert!(
            upgrade_profile_copy_first(
                &profile_dir,
                &mut record,
                2,
                &target_digest,
                &profile_dir.join("bad-snap"),
            )
            .is_err()
        );

        let snapshot =
            upgrade_profile_copy_first(&profile_dir, &mut record, 2, &target_digest, &snap_root)?;
        verify_upgrade_snapshot(&snapshot)?;
        assert_eq!(record.schema_version, 2);

        fs::write(
            snapshot.snapshot_dir.join("data/Default/Prefs"),
            b"tampered",
        )?;
        assert!(verify_upgrade_snapshot(&snapshot).is_err());

        fs::write(
            snapshot.snapshot_dir.join("data/Default/Prefs"),
            b"v1-prefs",
        )?;
        verify_upgrade_snapshot(&snapshot)?;
        let restored = temp.path().join("restored");
        fs::create_dir_all(&restored)?;
        restore_profile_snapshot(&snapshot, &restored)?;
        assert_eq!(fs::read(restored.join("Default/Prefs"))?, b"v1-prefs");

        // Downgrade must fail.
        assert!(
            upgrade_profile_copy_first(&profile_dir, &mut record, 1, &target_digest, &snap_root)
                .is_err()
        );
        Ok(())
    }
}
