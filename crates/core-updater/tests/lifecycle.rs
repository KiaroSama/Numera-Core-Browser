#![forbid(unsafe_code)]

use core_contracts::CoreError;
use core_domain::{BuildPolicy, EngineFamily, ErrorCode, PackageDigest, ProfileId, SessionId};
use core_updater::{
    ActivationOutcome, ActivationPolicy, CiProvenance, OperationAccepted, ProfilePinGuard,
    ProfileSchemaRecord, RollbackSelection, SnapshotMetadata, StagedPackage, TargetArtifact,
    TargetsMetadata, TimestampMetadata, UpdateComponent, UpdateSelection, UpdaterService,
    VerifiedCandidate, VerifiedMetadataSet, collect_unreferenced_packages,
    upgrade_profile_copy_first, verify_upgrade_snapshot,
};
use sha2::{Digest, Sha256};
use std::{error::Error, fs, path::Path, sync::Barrier, thread};

const CHROMIUM: UpdateComponent = UpdateComponent::Chromium;
const CORE: UpdateComponent = UpdateComponent::Core;
const V0: &[u8] = b"fixture package zero";
const V1: &[u8] = b"fixture package one";
const V2: &[u8] = b"fixture package two";
const PROFILE_FILES: [(&str, &[u8]); 3] = [
    (
        "Default/Cookies",
        b"SQLite format 3\0fixture cookie database",
    ),
    ("Default/Preferences", br#"{"profile":{"name":"Fixture"}}"#),
    ("Local State", br#"{"profile":{"last_used":"Default"}}"#),
];
const SCHEMA_FILE: &str = ".numera-profile-schema.json";
type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn target(component: UpdateComponent, version: u32, bytes: &[u8]) -> TestResult<TargetArtifact> {
    let sha256 = hex::encode(Sha256::digest(bytes));
    Ok(TargetArtifact {
        component,
        version: format!("{version}.0.0"),
        package_digest: PackageDigest::parse(format!("sha256:{sha256}"))?,
        sha256: sha256.clone(),
        length: bytes.len().try_into()?,
        min_profile_schema: 1,
        max_profile_schema: version.max(1),
        publisher_approved: true,
        ci_provenance: CiProvenance {
            workflow_ref: "fixture/workflow".into(),
            commit_sha: "4".repeat(40),
            artifact_sha256: sha256,
        },
    })
}

fn stage(
    service: &UpdaterService,
    component: UpdateComponent,
    version: u32,
    bytes: &[u8],
) -> TestResult<StagedPackage> {
    Ok(service
        .stage_store()
        .stage_bytes(&target(component, version, bytes)?, bytes)?)
}

fn candidate(staged: StagedPackage) -> VerifiedCandidate {
    VerifiedCandidate {
        staged,
        verified_targets_version: 2,
    }
}

fn activate(service: &UpdaterService, package: &StagedPackage) -> TestResult {
    let policy = ActivationPolicy {
        allow_core_handover: false,
        active_daemon_sessions: 0,
    };
    let result = service.activate_package(candidate(package.clone()), policy)?;
    assert_eq!(result.outcome, ActivationOutcome::Activated);
    assert_eq!(result.active_digest, package.package_digest);
    Ok(())
}

fn rejected<T>(result: Result<T, CoreError>, code: ErrorCode) {
    assert_eq!(result.err().map(|error| error.code), Some(code));
}

fn active_is(service: &UpdaterService, package: &StagedPackage) -> TestResult {
    let active = service.active_store().active_digest(package.component)?;
    assert_eq!(active.as_ref(), Some(&package.package_digest));
    Ok(())
}

#[test]
fn interrupted_stage_keeps_active_package() -> TestResult {
    let temp = tempfile::tempdir()?;
    let service = UpdaterService::new(temp.path().to_path_buf())?;
    let v1 = stage(&service, CHROMIUM, 1, V1)?;
    activate(&service, &v1)?;
    let v2 = target(CHROMIUM, 2, V2)?;
    let corrupted = [0; V2.len()];
    let store = service.stage_store();
    let staging = temp.path().join("staging/chromium");
    let candidate_dir = store.package_dir(CHROMIUM, &v2.package_digest);
    for bytes in [&V2[..V2.len() - 1], corrupted.as_slice()] {
        rejected(store.stage_bytes(&v2, bytes), ErrorCode::SignatureFailed);
        assert!(fs::read_dir(&staging)?.next().is_none());
        assert!(!candidate_dir.exists());
        active_is(&service, &v1)?;
        let published = store.load_staged(CHROMIUM, &v1.package_digest)?;
        assert_eq!(published.as_ref(), Some(&v1));
        assert_eq!(fs::read(&v1.payload_path)?, V1);
    }
    Ok(())
}

fn gc(service: &UpdaterService) -> Result<Vec<PackageDigest>, CoreError> {
    collect_unreferenced_packages(
        service.stage_store(),
        service.active_store(),
        service.leases(),
        CHROMIUM,
    )
}

#[test]
fn active_session_blocks_package_gc() -> TestResult {
    let temp = tempfile::tempdir()?;
    let service = UpdaterService::new(temp.path().to_path_buf())?;
    let v1 = stage(&service, CHROMIUM, 1, V1)?;
    activate(&service, &v1)?;
    let session = SessionId::new_v4();
    service
        .leases()
        .acquire_lease(session.clone(), CHROMIUM, v1.package_digest.clone())?;
    let v2 = stage(&service, CHROMIUM, 2, V2)?;
    activate(&service, &v2)?;
    let v0 = stage(&service, CHROMIUM, 0, V0)?;
    assert_eq!(gc(&service)?, [v0.package_digest]);
    assert!(!v0.immutable_dir.exists());
    assert!(v1.immutable_dir.is_dir() && v2.immutable_dir.is_dir());
    service.leases().release_lease(&session)?;
    assert_eq!(gc(&service)?, [v1.package_digest]);
    assert!(!v1.immutable_dir.exists());
    assert!(v2.immutable_dir.is_dir());
    Ok(())
}

fn verified(target: TargetArtifact) -> VerifiedMetadataSet {
    // The trust suite verifies signatures and exact signed parent links independently.
    let spec = "1.0.37";
    let expires = "2030-01-02T00:00:00Z";
    let timestamp = TimestampMetadata {
        spec_version: spec.into(),
        version: 2,
        expires_utc: expires.into(),
        snapshot_version: 2,
        snapshot_sha256: "0".repeat(64),
        snapshot_length: 0,
    };
    let snapshot = SnapshotMetadata {
        spec_version: spec.into(),
        version: 2,
        expires_utc: expires.into(),
        targets_version: 2,
        targets_sha256: "0".repeat(64),
        targets_length: 0,
    };
    VerifiedMetadataSet {
        root_version: 1,
        timestamp,
        snapshot,
        targets: TargetsMetadata {
            spec_version: spec.into(),
            version: 2,
            expires_utc: expires.into(),
            channel: "stable".into(),
            upstream_observed: [(target.component, target.version.clone())].into(),
            targets: vec![target],
        },
    }
}

#[test]
fn concurrent_update_requests_coalesce() -> TestResult {
    let temp = tempfile::tempdir()?;
    let mut service = UpdaterService::new(temp.path().to_path_buf())?;
    service.set_auto_stable(CHROMIUM, false)?;
    drop(service);
    let service = UpdaterService::new(temp.path().to_path_buf())?;
    let policy = service.policy_store().policy_for(CHROMIUM);
    assert!(!policy.auto_stable_enabled);
    let v2 = target(CHROMIUM, 2, V2)?;
    let select = UpdateSelection {
        component: CHROMIUM,
        channel: "stable".into(),
        target_digest: Some(v2.package_digest.clone()),
    };
    let digest = v2.package_digest.clone();
    let metadata = verified(v2);
    let report = service.check_updates(select.clone(), &metadata)?;
    assert!(!report.auto_stable_enabled);
    assert_eq!(report.latest_approved_compatible.as_ref(), Some(&digest));
    for path in ["staging", "active", "packages"] {
        assert!(!temp.path().join(path).exists());
    }
    const CALLERS: usize = 6;
    let barrier = Barrier::new(CALLERS);
    let results = thread::scope(|scope| {
        let (service, metadata, barrier) = (&service, &metadata, &barrier);
        let workers: Vec<_> = (0..CALLERS)
            .map(|_| {
                let select = select.clone();
                scope.spawn(move || {
                    barrier.wait();
                    service.apply_update(select, metadata)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                Ok(worker
                    .join()
                    .map_err(|_| "Update fixture thread failed.")??)
            })
            .collect::<TestResult<Vec<OperationAccepted>>>()
    })?;
    let first = results.first().ok_or("Missing update operations.")?;
    assert_eq!(results.len(), CALLERS);
    for result in &results {
        assert_eq!(result.operation_id, first.operation_id);
        assert_eq!(result.target_digest, digest);
    }
    assert_eq!(results.iter().filter(|result| !result.coalesced).count(), 1);
    let v1 = target(CHROMIUM, 1, V1)?;
    let pinned = ProfilePinGuard::resolve_effective_digest(
        BuildPolicy::PinnedDigest,
        Some(&v1.package_digest),
        &digest,
    )?;
    assert_eq!(pinned, v1.package_digest);
    let core_v1 = stage(&service, CORE, 1, V1)?;
    activate(&service, &core_v1)?;
    let core_v2 = stage(&service, CORE, 2, V2)?;
    let policy = ActivationPolicy {
        allow_core_handover: false,
        active_daemon_sessions: 1,
    };
    let outcome = service.activate_package(candidate(core_v2), policy)?;
    assert_eq!(outcome.outcome, ActivationOutcome::DeferredCoreHandover);
    active_is(&service, &core_v1)?;
    Ok(())
}

fn profile(path: &Path, digest: PackageDigest) -> TestResult<ProfileSchemaRecord> {
    fs::create_dir_all(path.join("Default"))?;
    for (file, bytes) in PROFILE_FILES {
        fs::write(path.join(file), bytes)?;
    }
    Ok(ProfileSchemaRecord {
        profile_id: ProfileId::new_v4(),
        engine_family: EngineFamily::Chromium,
        schema_version: 1,
        last_package_digest: digest,
    })
}

#[test]
fn profile_upgrade_is_copy_first() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("profile");
    let v1 = target(CHROMIUM, 1, V1)?.package_digest;
    let v2 = target(CHROMIUM, 2, V2)?.package_digest;
    let mut record = profile(&path, v1.clone())?;
    let snapshots = temp.path().join("snapshots");
    rejected(
        upgrade_profile_copy_first(&path, &mut record, 2, &v2, &path.join("bad-snapshots")),
        ErrorCode::InvalidConfiguration,
    );
    assert_eq!(record.schema_version, 1);
    assert!(!path.join(SCHEMA_FILE).exists());
    let snapshot = upgrade_profile_copy_first(&path, &mut record, 2, &v2, &snapshots)?;
    verify_upgrade_snapshot(&snapshot)?;
    assert_eq!(snapshot.source_schema_version, 1);
    assert_eq!(snapshot.source_package_digest, v1);
    assert_eq!(snapshot.file_digests.len(), PROFILE_FILES.len());
    for (name, original) in PROFILE_FILES {
        assert_eq!(
            snapshot.file_digests.get(name),
            Some(&hex::encode(Sha256::digest(original)))
        );
        assert_eq!(
            fs::read(snapshot.snapshot_dir.join("data").join(name))?,
            original
        );
    }
    assert_eq!(record.schema_version, 2);
    assert_eq!(record.last_package_digest, v2);
    let saved: ProfileSchemaRecord = serde_json::from_slice(&fs::read(path.join(SCHEMA_FILE))?)?;
    assert_eq!(saved, record);
    Ok(())
}

#[test]
fn incompatible_binary_rollback_requires_snapshot() -> TestResult {
    let temp = tempfile::tempdir()?;
    let service = UpdaterService::new(temp.path().to_path_buf())?;
    let v1 = stage(&service, CHROMIUM, 1, V1)?;
    let v2 = stage(&service, CHROMIUM, 2, V2)?;
    activate(&service, &v2)?;
    let path = temp.path().join("profile");
    let mut record = profile(&path, v1.package_digest.clone())?;
    let snapshot = upgrade_profile_copy_first(
        &path,
        &mut record,
        2,
        &v2.package_digest,
        &temp.path().join("snapshots"),
    )?;
    let file = path.join("Default/Cookies");
    let changed = b"fixture schema 2 writes";
    fs::write(&file, changed)?;
    let mut selection = RollbackSelection {
        component: CHROMIUM,
        target_digest: v1.package_digest.clone(),
        profile_state: Some((path.clone(), record)),
        restore_snapshot: None,
    };
    let backup = snapshot.snapshot_dir.join("data/Default/Cookies");
    let original = fs::read(&backup)?;
    fs::write(&backup, b"tampered fixture")?;
    for candidate in [None, Some(snapshot.clone())] {
        selection.restore_snapshot = candidate;
        rejected(
            service.rollback(selection.clone()),
            ErrorCode::IncompatibleProfileData,
        );
        active_is(&service, &v2)?;
        assert_eq!(fs::read(&file)?, changed);
    }
    fs::write(&backup, original)?;
    verify_upgrade_snapshot(&snapshot)?;
    let result = service.rollback(selection)?;
    assert_eq!(result.restored_snapshot_id, Some(snapshot.snapshot_id));
    active_is(&service, &v1)?;
    for (name, bytes) in PROFILE_FILES {
        assert_eq!(fs::read(path.join(name))?, bytes);
    }
    Ok(())
}
