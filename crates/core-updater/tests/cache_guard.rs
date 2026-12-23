#![forbid(unsafe_code)]

use core_contracts::{CacheCategory, CachePurgeRequest};
use core_domain::{PackageDigest, SessionId};
use core_updater::{
    ActivationOutcome, ActivationPolicy, ActiveStore, CiProvenance, PackageLeaseRegistry,
    StageStore, TargetArtifact, UpdateComponent, VerifiedCandidate, apply_guarded_update,
    inspect_cache, purge_cache,
};
use sha2::{Digest, Sha256};
use std::{error::Error, fs, path::Path};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn write_bytes(path: &Path, bytes: &[u8]) -> TestResult {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn target(component: UpdateComponent, version: &str, bytes: &[u8]) -> TestResult<TargetArtifact> {
    let sha256 = hex::encode(Sha256::digest(bytes));
    Ok(TargetArtifact {
        component,
        version: version.into(),
        package_digest: PackageDigest::parse(format!("sha256:{sha256}"))?,
        sha256: sha256.clone(),
        length: bytes.len().try_into()?,
        min_profile_schema: 1,
        max_profile_schema: 2,
        publisher_approved: true,
        ci_provenance: CiProvenance {
            workflow_ref: "fixture/workflow".into(),
            commit_sha: "4".repeat(40),
            artifact_sha256: sha256,
        },
    })
}

fn hex_of(digest: &PackageDigest) -> &str {
    &digest.as_str()["sha256:".len()..]
}

#[test]
fn inspect_and_dry_run_count_exact_bytes_without_deleting() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path();
    let active_store = ActiveStore::new(state_dir);
    let leases = PackageLeaseRegistry::default();

    write_bytes(&state_dir.join("downloads/a.tar.xz"), b"1234567890")?;
    write_bytes(&state_dir.join("tmp/scratch.bin"), b"abcd")?;
    write_bytes(&state_dir.join("logs/old.log"), b"log!")?;
    write_bytes(&state_dir.join("snapshots/orphaned.bak"), b"snap12")?;
    write_bytes(&state_dir.join("profile/Default/Cookies"), b"KEEP_ME_SAFE")?;

    let inspection = inspect_cache(state_dir, &active_store, &leases)?;
    assert_eq!(inspection.total_bytes, 24);
    assert_eq!(inspection.file_count, 4);
    assert_eq!(inspection.skipped_locked_count, 0);

    let dry = purge_cache(
        state_dir,
        &active_store,
        &leases,
        &CachePurgeRequest {
            categories: None,
            dry_run: true,
        },
    )?;
    assert!(dry.dry_run);
    assert_eq!(dry.deleted_files, 0);
    assert_eq!(dry.reclaimed_bytes, 0);
    assert!(state_dir.join("downloads/a.tar.xz").is_file());
    assert!(state_dir.join("profile/Default/Cookies").is_file());

    let purge = purge_cache(
        state_dir,
        &active_store,
        &leases,
        &CachePurgeRequest {
            categories: Some(vec![
                CacheCategory::StaleDownloads,
                CacheCategory::TempScratch,
            ]),
            dry_run: false,
        },
    )?;
    assert!(!purge.dry_run);
    assert_eq!(purge.deleted_files, 2);
    assert_eq!(purge.reclaimed_bytes, 14);
    assert!(!state_dir.join("downloads/a.tar.xz").exists());
    assert!(!state_dir.join("tmp/scratch.bin").exists());
    assert!(state_dir.join("logs/old.log").is_file());
    assert!(state_dir.join("snapshots/orphaned.bak").is_file());
    assert_eq!(
        fs::read(state_dir.join("profile/Default/Cookies"))?,
        b"KEEP_ME_SAFE"
    );
    Ok(())
}

#[test]
fn preserves_active_and_leased_staged_packages() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path();
    let active_store = ActiveStore::new(state_dir);
    let leases = PackageLeaseRegistry::default();

    let active_digest = PackageDigest::from_bytes(b"active-pkg");
    let leased_digest = PackageDigest::from_bytes(b"leased-pkg");
    let old_digest = PackageDigest::from_bytes(b"old-pkg");
    active_store.set_active_digest(UpdateComponent::Chromium, &active_digest)?;
    leases.acquire_lease(
        SessionId::new_v4(),
        UpdateComponent::Chromium,
        leased_digest.clone(),
    )?;

    write_bytes(
        &state_dir
            .join("staged/chromium")
            .join(hex_of(&active_digest))
            .join("payload.bin"),
        b"ACTIVE",
    )?;
    write_bytes(
        &state_dir
            .join("staged/chromium")
            .join(hex_of(&leased_digest))
            .join("payload.bin"),
        b"LEASED",
    )?;
    write_bytes(
        &state_dir
            .join("staged/chromium")
            .join(hex_of(&old_digest))
            .join("payload.bin"),
        b"OLD_BYTES",
    )?;

    let report = purge_cache(
        state_dir,
        &active_store,
        &leases,
        &CachePurgeRequest {
            categories: Some(vec![CacheCategory::StagedOldPackages]),
            dry_run: false,
        },
    )?;
    assert_eq!(report.deleted_files, 1);
    assert_eq!(report.reclaimed_bytes, 9);
    assert!(
        state_dir
            .join("staged/chromium")
            .join(hex_of(&active_digest))
            .join("payload.bin")
            .is_file()
    );
    assert!(
        state_dir
            .join("staged/chromium")
            .join(hex_of(&leased_digest))
            .join("payload.bin")
            .is_file()
    );
    assert!(
        !state_dir
            .join("staged/chromium")
            .join(hex_of(&old_digest))
            .exists()
    );
    Ok(())
}

#[test]
fn skips_symlinked_cache_directory_without_touching_target() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path().join("state");
    let outside = temp.path().join("outside");
    let active_store = ActiveStore::new(&state_dir);
    let leases = PackageLeaseRegistry::default();

    write_bytes(&outside.join("secret.txt"), b"DO_NOT_DELETE")?;
    fs::create_dir_all(&state_dir)?;
    let link = state_dir.join("tmp");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link)?;
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(&outside, &link).is_err() {
        // Without Developer Mode / SeCreateSymbolicLinkPrivilege on Windows, skip symlink creation.
        return Ok(());
    }

    let report = purge_cache(
        &state_dir,
        &active_store,
        &leases,
        &CachePurgeRequest {
            categories: Some(vec![CacheCategory::TempScratch]),
            dry_run: false,
        },
    )?;
    assert_eq!(report.deleted_files, 0);
    assert_eq!(report.reclaimed_bytes, 0);
    assert_eq!(fs::read(outside.join("secret.txt"))?, b"DO_NOT_DELETE");
    Ok(())
}

#[test]
fn guarded_activation_reclaims_unreferenced_old_package_and_scratch() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path();
    let stage_store = StageStore::new(state_dir);
    let active_store = ActiveStore::new(state_dir);
    let leases = PackageLeaseRegistry::default();

    let v1_bytes = b"old chromium package";
    let v2_bytes = b"new chromium package";
    let v1 = stage_store.stage_bytes(
        &target(UpdateComponent::Chromium, "1.0.0", v1_bytes)?,
        v1_bytes,
    )?;
    let v2 = stage_store.stage_bytes(
        &target(UpdateComponent::Chromium, "2.0.0", v2_bytes)?,
        v2_bytes,
    )?;
    active_store.set_active_digest(UpdateComponent::Chromium, &v1.package_digest)?;
    write_bytes(&state_dir.join("tmp/leftover.tmp"), b"12345")?;
    write_bytes(&state_dir.join("downloads/old.tar"), b"67890")?;

    let guarded = apply_guarded_update(
        state_dir,
        &stage_store,
        &active_store,
        &leases,
        VerifiedCandidate {
            staged: v2.clone(),
            verified_targets_version: 2,
        },
        ActivationPolicy {
            allow_core_handover: false,
            active_daemon_sessions: 0,
        },
    )?;
    assert_eq!(guarded.activation.outcome, ActivationOutcome::Activated);
    assert_eq!(guarded.activation.active_digest, v2.package_digest);
    assert_eq!(guarded.purged_digests, vec![v1.package_digest]);
    assert!(guarded.reclaimed_bytes >= (v1_bytes.len() as u64) + 10);
    assert!(!v1.immutable_dir.exists());
    assert!(v2.immutable_dir.is_dir());
    assert!(!state_dir.join("tmp/leftover.tmp").exists());
    assert!(!state_dir.join("downloads/old.tar").exists());
    Ok(())
}

#[test]
fn inspect_empty_state_dir_and_purge_all_categories() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path().join("fresh");
    let active_store = ActiveStore::new(&state_dir);
    let leases = PackageLeaseRegistry::default();

    let empty = inspect_cache(&state_dir, &active_store, &leases)?;
    assert_eq!(empty.total_bytes, 0);
    assert_eq!(empty.file_count, 0);
    assert_eq!(empty.skipped_locked_count, 0);

    write_bytes(&state_dir.join("downloads/a.bin"), b"111")?;
    write_bytes(&state_dir.join("tmp/b.bin"), b"2222")?;
    write_bytes(&state_dir.join("logs/c.log"), b"33333")?;
    write_bytes(&state_dir.join("snapshots/d.bak"), b"444444")?;

    let report = purge_cache(
        &state_dir,
        &active_store,
        &leases,
        &CachePurgeRequest {
            categories: None,
            dry_run: false,
        },
    )?;
    assert_eq!(report.deleted_files, 4);
    assert_eq!(report.reclaimed_bytes, 18);
    assert_eq!(report.skipped_locked_count, 0);
    let after = inspect_cache(&state_dir, &active_store, &leases)?;
    assert_eq!(after.total_bytes, 0);
    Ok(())
}

#[test]
fn guarded_activation_keeps_leased_old_package_and_defers_core_handover() -> TestResult {
    let temp = tempfile::tempdir()?;
    let state_dir = temp.path();
    let stage_store = StageStore::new(state_dir);
    let active_store = ActiveStore::new(state_dir);
    let leases = PackageLeaseRegistry::default();

    let v1_bytes = b"leased old firefox";
    let v2_bytes = b"new firefox build";
    let v1 = stage_store.stage_bytes(
        &target(UpdateComponent::Firefox, "1.0.0", v1_bytes)?,
        v1_bytes,
    )?;
    let v2 = stage_store.stage_bytes(
        &target(UpdateComponent::Firefox, "2.0.0", v2_bytes)?,
        v2_bytes,
    )?;
    active_store.set_active_digest(UpdateComponent::Firefox, &v1.package_digest)?;
    leases.acquire_lease(
        SessionId::new_v4(),
        UpdateComponent::Firefox,
        v1.package_digest.clone(),
    )?;

    let guarded = apply_guarded_update(
        state_dir,
        &stage_store,
        &active_store,
        &leases,
        VerifiedCandidate {
            staged: v2.clone(),
            verified_targets_version: 3,
        },
        ActivationPolicy {
            allow_core_handover: false,
            active_daemon_sessions: 1,
        },
    )?;
    assert_eq!(guarded.activation.outcome, ActivationOutcome::Activated);
    assert!(guarded.purged_digests.is_empty());
    assert!(v1.immutable_dir.is_dir());
    assert!(v2.immutable_dir.is_dir());

    let core_bytes = b"core binary update";
    let core_v2 = stage_store.stage_bytes(
        &target(UpdateComponent::Core, "0.4.1", core_bytes)?,
        core_bytes,
    )?;
    let deferred = apply_guarded_update(
        state_dir,
        &stage_store,
        &active_store,
        &leases,
        VerifiedCandidate {
            staged: core_v2,
            verified_targets_version: 4,
        },
        ActivationPolicy {
            allow_core_handover: false,
            active_daemon_sessions: 1,
        },
    )?;
    assert_eq!(
        deferred.activation.outcome,
        ActivationOutcome::DeferredCoreHandover
    );
    assert!(deferred.purged_digests.is_empty());
    Ok(())
}
