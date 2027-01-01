use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, LaunchId, PackageDigest, ProfileId, SessionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    Principal, RegisteredProfile, error, paths_overlap,
    store::{canonical_existing_dir, validate_profile_format},
};

const RECORD_LIMIT: u64 = 16 * 1024;

/// Native lease identity from `specs/003-g03-durable-daemon-host/data-model.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileLockRecord {
    pub pid: u32,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    pub lease_nonce: String,
    pub control_endpoint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedProfile {
    pub profile: RegisteredProfile,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    pub lease_nonce: String,
    pub package_digest: PackageDigest,
    pub lock_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionRequest {
    pub profile_id: ProfileId,
    pub session_id: SessionId,
    pub launch_id: LaunchId,
    pub package_digest: PackageDigest,
}

#[derive(Debug, Default)]
pub struct AdmissionService;

impl AdmissionService {
    pub fn new() -> Self {
        Self
    }

    pub fn admit(
        &self,
        profile: &RegisteredProfile,
        request: &AdmissionRequest,
        principal: &Principal,
    ) -> Result<AdmittedProfile, CoreError> {
        if profile.profile_id != request.profile_id || profile.owner_principal != principal.0 {
            return Err(error(
                ErrorCode::AuthorizationDenied,
                "Principal is not authorized to admit this profile.",
            ));
        }
        validate_profile_format(profile)?;
        let data = canonical_existing_dir(&profile.canonical_data_dir)?;
        let cache = canonical_existing_dir(&profile.canonical_cache_dir)?;
        if !same_path(&data, &profile.canonical_data_dir)
            || !same_path(&cache, &profile.canonical_cache_dir)
            || paths_overlap(&data, &cache)
        {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "Registered profile storage has changed or overlaps.",
            ));
        }
        let record = ProfileLockRecord {
            pid: 0,
            session_id: request.session_id.clone(),
            launch_id: request.launch_id.clone(),
            lease_nonce: generate_lease_nonce(),
            control_endpoint: String::new(),
        };
        let lock_path = acquire_profile_lock(&data, &record)?;
        Ok(AdmittedProfile {
            profile: profile.clone(),
            session_id: record.session_id,
            launch_id: record.launch_id,
            lease_nonce: record.lease_nonce,
            package_digest: request.package_digest.clone(),
            lock_path,
        })
    }

    /// `verified_nonce` must come from the caller's independent worker cleanup check.
    pub fn release_after_verified_cleanup(
        &self,
        admission: &AdmittedProfile,
        verified_nonce: &str,
    ) -> Result<(), CoreError> {
        if verified_nonce != admission.lease_nonce {
            return Err(recovery("Cleanup nonce does not match the admission."));
        }
        release_profile_lock(&admission.profile.canonical_data_dir, verified_nonce)
    }
}

pub fn lock_file_path(canonical_data_dir: &Path) -> PathBuf {
    canonical_data_dir.join(".numera-profile.lock.json")
}

pub fn generate_lease_nonce() -> String {
    let mut hash = Sha256::new();
    hash.update(Uuid::new_v4().as_bytes());
    hash.update(Uuid::new_v4().as_bytes());
    hex::encode(hash.finalize())
}

pub fn acquire_profile_lock(
    canonical_data_dir: &Path,
    record: &ProfileLockRecord,
) -> Result<PathBuf, CoreError> {
    let bytes = encode(record)?;
    let _guard = lock_guard(canonical_data_dir)?;
    let path = lock_file_path(canonical_data_dir);
    let file = private_options()
        .create_new(true)
        .open(&path)
        .map_err(|failure| {
            if failure.kind() == io::ErrorKind::AlreadyExists {
                error(
                    ErrorCode::OwnershipConflict,
                    "Profile already has a writer lease.",
                )
            } else {
                recovery("Cannot reserve the profile lock.")
            }
        })?;
    write_record(file, &bytes)?;
    Ok(path)
}

pub fn read_profile_lock(
    canonical_data_dir: &Path,
) -> Result<Option<ProfileLockRecord>, CoreError> {
    let _guard = lock_guard(canonical_data_dir)?;
    read_record(&lock_file_path(canonical_data_dir))
}

pub fn update_profile_lock(
    canonical_data_dir: &Path,
    expected_nonce: &str,
    record: &ProfileLockRecord,
) -> Result<(), CoreError> {
    let bytes = encode(record)?;
    let _guard = lock_guard(canonical_data_dir)?;
    let path = lock_file_path(canonical_data_dir);
    let current = matching_record(&path, expected_nonce)?;
    if current.session_id != record.session_id
        || current.launch_id != record.launch_id
        || current.lease_nonce != record.lease_nonce
    {
        return Err(recovery(
            "Cannot change the owner identity of an active profile lock.",
        ));
    }
    if current.pid == record.pid && current.control_endpoint == record.control_endpoint {
        return Ok(());
    }
    if current.pid != 0 || !current.control_endpoint.is_empty() {
        return Err(error(
            ErrorCode::OwnershipConflict,
            "Profile lock is already bound to a worker.",
        ));
    }
    if record.pid == 0 || record.control_endpoint.is_empty() {
        return Err(recovery(
            "A worker binding requires a PID and control endpoint.",
        ));
    }
    let temporary = canonical_data_dir.join(format!(".numera-profile-lock-{}.tmp", Uuid::new_v4()));
    let file = private_options()
        .create_new(true)
        .open(&temporary)
        .map_err(|_| recovery("Cannot create a profile lock update."))?;
    let result = write_record(file, &bytes).and_then(|()| {
        fs::rename(&temporary, &path).map_err(|_| recovery("Cannot replace the profile lock."))
    });
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub fn release_profile_lock(
    canonical_data_dir: &Path,
    expected_nonce: &str,
) -> Result<(), CoreError> {
    let _guard = lock_guard(canonical_data_dir)?;
    let path = lock_file_path(canonical_data_dir);
    matching_record(&path, expected_nonce)?;
    fs::remove_file(path).map_err(|_| recovery("Cannot release the profile lock."))
}

fn matching_record(path: &Path, expected_nonce: &str) -> Result<ProfileLockRecord, CoreError> {
    read_record(path)?
        .filter(|record| record.lease_nonce == expected_nonce)
        .ok_or_else(|| recovery("Profile lock is missing or the lease nonce does not match."))
}

fn read_record(path: &Path) -> Result<Option<ProfileLockRecord>, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Err(failure) if failure.kind() == io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(recovery("Profile lock is not a readable regular file.")),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(RECORD_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| recovery("Cannot read the profile lock."))?;
    if u64::try_from(bytes.len()).map_or(true, |size| size > RECORD_LIMIT) {
        return Err(recovery("Profile lock record exceeds its size limit."));
    }
    let record =
        serde_json::from_slice(&bytes).map_err(|_| recovery("Profile lock record is invalid."))?;
    validate_record(&record)?;
    Ok(Some(record))
}

fn lock_guard(dir: &Path) -> Result<File, CoreError> {
    let actual = canonical_existing_dir(dir)?;
    #[cfg(windows)]
    let allowed_alias = !has_symlink_component(dir)?;
    #[cfg(not(windows))]
    let allowed_alias = false;
    if !same_path(dir, &actual) && !allowed_alias {
        return Err(recovery(
            "Profile lock path does not match registered storage.",
        ));
    }
    // A stable file serializes nonce checks and replacements across processes.
    let path = actual.join(".numera-profile.lock.guard");
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Err(failure) if failure.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(recovery("Profile lock guard is not a regular file.")),
    }
    let guard = private_options()
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| recovery("Cannot open the profile lock guard."))?;
    for _ in 0..100 {
        match guard.try_lock() {
            Ok(()) => return Ok(guard),
            Err(fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(_) => return Err(recovery("Cannot lock the profile lease guard.")),
        }
    }
    Err(recovery("Profile lease guard remained busy."))
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

fn encode(record: &ProfileLockRecord) -> Result<Vec<u8>, CoreError> {
    validate_record(record)?;
    serde_json::to_vec(record).map_err(|_| recovery("Cannot encode the profile lock."))
}

fn validate_record(record: &ProfileLockRecord) -> Result<(), CoreError> {
    // An unbound reservation has neither worker field. Recovery uses PID zero
    // to distinguish this state, so a partial binding must never be accepted.
    if (record.pid == 0) != record.control_endpoint.is_empty() {
        return Err(recovery("Profile lock worker binding is incomplete."));
    }
    if record.lease_nonce.len() != 64
        || !record
            .lease_nonce
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        || record.control_endpoint.len() > 4096
        || record.control_endpoint.chars().any(char::is_control)
    {
        return Err(recovery("Profile lock nonce or endpoint is invalid."));
    }
    Ok(())
}

fn write_record(mut file: File, bytes: &[u8]) -> Result<(), CoreError> {
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| recovery("Cannot persist the profile lock record."))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.components().count() == b.components().count() && paths_overlap(a, b)
}

#[cfg(windows)]
fn has_symlink_component(path: &Path) -> Result<bool, CoreError> {
    for ancestor in path.ancestors() {
        if ancestor.parent().is_none() {
            break;
        }
        let meta = fs::symlink_metadata(ancestor)
            .map_err(|_| recovery("Cannot inspect the profile storage path."))?;
        if meta.file_type().is_symlink() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn recovery(message: &'static str) -> CoreError {
    error(ErrorCode::RecoveryRequired, message)
}
