use std::path::Path;

use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, LaunchId, PackageDigest, ProfileId, SessionId};
use core_profiles::{
    AdmissionRequest, AdmissionService, Principal, ProfileService, RegisteredProfile,
    ProfileLockRecord, acquire_profile_lock, canonicalize_profile_dir, generate_lease_nonce,
    lock_file_path, read_profile_lock, release_profile_lock, update_profile_lock,
};

fn profile(root: &Path, name: &str) -> RegisteredProfile {
    RegisteredProfile {
        profile_id: ProfileId::new_v4(),
        engine_family: EngineFamily::Chromium,
        canonical_data_dir: root.join(format!("{name}-data")),
        canonical_cache_dir: root.join(format!("{name}-cache")),
        native_profile_format: "chromium-v1".into(),
        owner_principal: "manager".into(),
    }
}

fn request(profile: &RegisteredProfile) -> AdmissionRequest {
    AdmissionRequest {
        profile_id: profile.profile_id.clone(),
        session_id: SessionId::new_v4(),
        launch_id: LaunchId::new_v4(),
        package_digest: PackageDigest::from_bytes(b"controlled engine"),
    }
}

#[test]
fn same_profile_conflicts() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let principal = Principal::parse("manager")?;
    let profile = ProfileService::new().register(profile(temp.path(), "shared"))?;
    let service = AdmissionService::new();
    let admitted = service.admit(&profile, &request(&profile), &principal)?;
    assert_code(
        service.admit(&profile, &request(&profile), &principal),
        ErrorCode::OwnershipConflict,
    );
    let current = read_profile_lock(&profile.canonical_data_dir)?.ok_or("Missing active lock")?;
    assert_eq!(current.lease_nonce, admitted.lease_nonce);
    service.release_after_verified_cleanup(&admitted, &admitted.lease_nonce)?;
    Ok(())
}

#[test]
fn aliased_native_path_conflicts() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let mut store = ProfileService::new();
    let first = store.register(profile(temp.path(), "first"))?;
    let mut duplicate = profile(temp.path(), "duplicate");
    duplicate.canonical_data_dir = first.canonical_data_dir.clone();
    assert_code(store.register(duplicate), ErrorCode::OwnershipConflict);

    let mut nested = profile(temp.path(), "nested");
    nested.canonical_data_dir = first.canonical_cache_dir.join("nested");
    assert_code(store.register(nested), ErrorCode::OwnershipConflict);

    #[cfg(unix)]
    {
        let alias = profile(temp.path(), "alias");
        std::os::unix::fs::symlink(&first.canonical_data_dir, &alias.canonical_data_dir)?;
        assert_code(store.register(alias), ErrorCode::OwnershipConflict);
    }
    assert!(canonicalize_profile_dir(Path::new("relative-data")).is_err());
    assert!(canonicalize_profile_dir(&temp.path().join("first-data").join("../other")).is_err());
    assert!(
        canonicalize_profile_dir(Path::new(&format!(
            "{}/../other",
            first.canonical_data_dir.display()
        )))
        .is_err()
    );
    Ok(())
}

#[test]
fn different_profiles_are_independent() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let principal = Principal::parse("manager")?;
    let mut store = ProfileService::new();
    let first = store.register(profile(temp.path(), "first"))?;
    let second = store.register(profile(temp.path(), "second"))?;
    let service = AdmissionService::new();
    let admission = service.admit(&first, &request(&first), &principal)?;
    let other = service.admit(&second, &request(&second), &principal)?;
    service.release_after_verified_cleanup(&admission, &admission.lease_nonce)?;
    assert!(read_profile_lock(&first.canonical_data_dir)?.is_none());
    assert!(read_profile_lock(&second.canonical_data_dir)?.is_some());
    service.release_after_verified_cleanup(&other, &other.lease_nonce)?;
    Ok(())
}

#[test]
fn lock_release_requires_verified_nonce() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let principal = Principal::parse("manager")?;
    let profile = ProfileService::new().register(profile(temp.path(), "lease"))?;
    let service = AdmissionService::new();
    let admission = service.admit(&profile, &request(&profile), &principal)?;
    let data = &profile.canonical_data_dir;
    let mut record = read_profile_lock(data)?.ok_or("Missing active lock")?;
    record.pid = std::process::id();
    record.control_endpoint = "test-control".into();
    assert_code(
        update_profile_lock(data, "wrong", &record),
        ErrorCode::RecoveryRequired,
    );
    update_profile_lock(data, &admission.lease_nonce, &record)?;
    assert_eq!(read_profile_lock(data)?, Some(record.clone()));
    assert_code(
        service.release_after_verified_cleanup(&admission, "wrong"),
        ErrorCode::RecoveryRequired,
    );
    assert_eq!(read_profile_lock(data)?, Some(record));
    service.release_after_verified_cleanup(&admission, &admission.lease_nonce)?;
    assert!(read_profile_lock(data)?.is_none());
    Ok(())
}

#[test]
fn stale_worker_bind_cannot_replace_existing_owner() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let principal = Principal::parse("manager")?;
    let profile = ProfileService::new().register(profile(temp.path(), "bind"))?;
    let service = AdmissionService::new();
    let admission = service.admit(&profile, &request(&profile), &principal)?;
    let dir = &profile.canonical_data_dir;
    let mut first = read_profile_lock(dir)?.ok_or("Missing reservation")?;
    let mut second = first.clone();
    first.pid = std::process::id();
    first.control_endpoint = "first-worker".into();
    second.pid = first.pid;
    second.control_endpoint = "second-worker".into();

    update_profile_lock(dir, &admission.lease_nonce, &first)?;
    update_profile_lock(dir, &admission.lease_nonce, &first)?;
    assert_code(
        update_profile_lock(dir, &admission.lease_nonce, &second),
        ErrorCode::OwnershipConflict,
    );
    assert_eq!(read_profile_lock(dir)?, Some(first));
    service.release_after_verified_cleanup(&admission, &admission.lease_nonce)?;
    Ok(())
}

#[test]
fn malformed_worker_binding_cannot_be_written_or_released() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let dir = canonicalize_profile_dir(temp.path())?;
    let path = lock_file_path(&dir);
    for (pid, endpoint) in [(0, "test-control"), (4242, "")] {
        let record = ProfileLockRecord {
            pid,
            session_id: SessionId::new_v4(),
            launch_id: LaunchId::new_v4(),
            lease_nonce: generate_lease_nonce(),
            control_endpoint: endpoint.into(),
        };
        assert_code(
            acquire_profile_lock(&dir, &record),
            ErrorCode::RecoveryRequired,
        );
        assert!(!path.exists());

        // Model a malformed record left on disk by an older build. Even the
        // correct nonce must not let the malformed ownership record disappear.
        let bytes = serde_json::to_vec(&record)?;
        std::fs::write(&path, &bytes)?;
        assert_code(read_profile_lock(&dir), ErrorCode::RecoveryRequired);
        assert_code(
            release_profile_lock(&dir, &record.lease_nonce),
            ErrorCode::RecoveryRequired,
        );
        assert_eq!(std::fs::read(&path)?, bytes);
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

fn assert_code<T>(result: Result<T, CoreError>, expected: ErrorCode) {
    assert_eq!(result.err().map(|error| error.code), Some(expected));
}
