#![forbid(unsafe_code)]

use core_contracts::CoreError;
use core_domain::{ErrorCode, PackageDigest};
use core_updater::{
    CiProvenance, RoleKind, RoleThreshold, RootMetadata, SignedMetadata, SnapshotMetadata,
    TargetArtifact, TargetsMetadata, TimestampMetadata, TrustStore, UpdateComponent,
    UpdateSelection, UpdaterService, VerifiedMetadataSet, canonical_json_bytes, sign_canonical,
    verifying_key_record,
};
use jiff::Timestamp;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{error::Error, path::Path};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const OLD: [u8; 32] = [0x11; 32];
const NEW: [u8; 32] = [0x22; 32];
const EXTRA: [u8; 32] = [0x33; 32];
const SPEC: &str = "1.0.37";
const FRESH: &str = "2030-01-02T00:00:00Z";
const EXPIRED: &str = "2030-01-01T00:00:00Z";
const PAYLOAD: &[u8] = b"signed fixture package";

fn sign<T: Serialize>(body: T, keys: &[[u8; 32]]) -> Result<SignedMetadata<T>, CoreError> {
    let ids: Vec<_> = keys
        .iter()
        .map(|seed| verifying_key_record(seed).0)
        .collect();
    let signers: Vec<_> = ids
        .iter()
        .map(String::as_str)
        .zip(keys.iter().copied())
        .collect();
    sign_canonical(body, &signers)
}

fn root(version: u64, expires: &str, keys: &[[u8; 32]], threshold: u32) -> RootMetadata {
    let role = RoleThreshold {
        key_ids: keys
            .iter()
            .map(|seed| verifying_key_record(seed).0)
            .collect(),
        threshold,
    };
    RootMetadata {
        spec_version: SPEC.into(),
        version,
        expires_utc: expires.into(),
        consistent_snapshot: true,
        keys: keys.iter().map(verifying_key_record).collect(),
        roles: [
            RoleKind::Root,
            RoleKind::Timestamp,
            RoleKind::Snapshot,
            RoleKind::Targets,
        ]
        .into_iter()
        .map(|kind| (kind, role.clone()))
        .collect(),
    }
}

fn trust(path: &Path, keys: &[[u8; 32]], threshold: u32) -> TestResult<TrustStore> {
    Ok(TrustStore::bootstrap(
        path,
        sign(root(1, FRESH, keys, threshold), keys)?,
        EXPIRED.parse()?,
    )?)
}

fn artifact(approved: bool) -> TestResult<TargetArtifact> {
    let hash = hex::encode(Sha256::digest(PAYLOAD));
    Ok(TargetArtifact {
        component: UpdateComponent::Chromium,
        version: "2.0.0".into(),
        package_digest: PackageDigest::parse(format!("sha256:{hash}"))?,
        sha256: hash.clone(),
        length: PAYLOAD.len().try_into()?,
        min_profile_schema: 1,
        max_profile_schema: 2,
        ci_provenance: CiProvenance {
            workflow_ref: "fixture/workflow".into(),
            commit_sha: "4".repeat(40),
            artifact_sha256: hash,
        },
        publisher_approved: approved,
    })
}

struct Repo {
    timestamp: SignedMetadata<TimestampMetadata>,
    snapshot: SignedMetadata<SnapshotMetadata>,
    targets: SignedMetadata<TargetsMetadata>,
}

impl Repo {
    fn new(
        keys: &[[u8; 32]],
        versions: [u64; 3],
        expires: [&str; 3],
        approved: bool,
    ) -> TestResult<Self> {
        let targets = sign(
            TargetsMetadata {
                spec_version: SPEC.into(),
                version: versions[2],
                expires_utc: expires[2].into(),
                channel: "stable".into(),
                upstream_observed: Default::default(),
                targets: vec![artifact(approved)?],
            },
            keys,
        )?;
        let bytes = canonical_json_bytes(&targets)?;
        let snapshot = sign(
            SnapshotMetadata {
                spec_version: SPEC.into(),
                version: versions[1],
                expires_utc: expires[1].into(),
                targets_version: versions[2],
                targets_sha256: hex::encode(Sha256::digest(&bytes)),
                targets_length: bytes.len().try_into()?,
            },
            keys,
        )?;
        let bytes = canonical_json_bytes(&snapshot)?;
        let timestamp = sign(
            TimestampMetadata {
                spec_version: SPEC.into(),
                version: versions[0],
                expires_utc: expires[0].into(),
                snapshot_version: versions[1],
                snapshot_sha256: hex::encode(Sha256::digest(&bytes)),
                snapshot_length: bytes.len().try_into()?,
            },
            keys,
        )?;
        Ok(Self {
            timestamp,
            snapshot,
            targets,
        })
    }

    fn verify(
        &self,
        store: &mut TrustStore,
        now: Timestamp,
    ) -> Result<VerifiedMetadataSet, CoreError> {
        store.verify_repository(&self.timestamp, &self.snapshot, &self.targets, now)
    }
}

fn rejected<T>(result: Result<T, CoreError>, expected: ErrorCode) {
    assert_eq!(result.err().map(|error| error.code), Some(expected));
}

#[test]
fn rotated_root_survives_restart() -> TestResult {
    let temp = tempfile::tempdir()?;
    let now = EXPIRED.parse()?;
    let mut store = trust(temp.path(), &[OLD], 1)?;
    let next = root(2, FRESH, &[NEW], 1);
    for incomplete in [[OLD], [NEW]] {
        rejected(
            store.rotate_root(sign(next.clone(), &incomplete)?, now),
            ErrorCode::SignatureFailed,
        );
        assert_eq!(store.current_root().version, 1);
    }
    assert_eq!(store.rotate_root(sign(next, &[OLD, NEW])?, now)?.version, 2);
    drop(store);
    let mut store = TrustStore::load(temp.path())?;
    assert_eq!(store.current_root().version, 2);
    let new_role = Repo::new(&[NEW], [1; 3], [FRESH; 3], true)?;
    assert_eq!(new_role.verify(&mut store, now)?.root_version, 2);
    let old_role = Repo::new(&[OLD], [2; 3], [FRESH; 3], true)?;
    rejected(old_role.verify(&mut store, now), ErrorCode::SignatureFailed);
    let old_root = sign(root(1, FRESH, &[OLD], 1), &[OLD, NEW])?;
    rejected(store.rotate_root(old_root, now), ErrorCode::UpdateBlocked);
    assert_eq!(store.current_root().version, 2);
    Ok(())
}

#[test]
fn tampered_or_expired_metadata_is_rejected() -> TestResult {
    let temp = tempfile::tempdir()?;
    let now = EXPIRED.parse()?;
    let keys = [OLD, EXTRA];
    let mut store = trust(temp.path(), &keys, 2)?;
    let baseline = Repo::new(&keys, [2; 3], [FRESH; 3], true)?;
    let verified = baseline.verify(&mut store, now)?;
    let service = UpdaterService::new(temp.path().to_path_buf())?;
    let approved = artifact(true)?;
    rejected(
        service
            .stage_store()
            .stage_bytes(&approved, &vec![0; PAYLOAD.len()]),
        ErrorCode::SignatureFailed,
    );

    let mut tampered = Repo::new(&keys, [3; 3], [FRESH; 3], true)?;
    let [target] = tampered.targets.signed.targets.as_mut_slice() else {
        return Err("Expected one fixture target.".into());
    };
    target.publisher_approved = false;
    rejected(tampered.verify(&mut store, now), ErrorCode::SignatureFailed);
    let duplicate = Repo::new(&[OLD, OLD], [3; 3], [FRESH; 3], true)?;
    rejected(
        duplicate.verify(&mut store, now),
        ErrorCode::SignatureFailed,
    );

    for index in 0..3 {
        let mut expires = [FRESH; 3];
        expires[index] = EXPIRED;
        let expired = Repo::new(&keys, [3; 3], expires, true)?;
        rejected(expired.verify(&mut store, now), ErrorCode::MetadataExpired);
    }
    rejected(
        baseline.verify(&mut store, FRESH.parse()?),
        ErrorCode::MetadataExpired,
    );
    drop(store);
    let mut store = TrustStore::load(temp.path())?;
    for rollback in [[1, 2, 2], [3, 3, 1]] {
        let repo = Repo::new(&keys, rollback, [FRESH; 3], true)?;
        rejected(repo.verify(&mut store, now), ErrorCode::UpdateBlocked);
    }
    let skipped = sign(root(3, FRESH, &keys, 2), &keys)?;
    rejected(store.rotate_root(skipped, now), ErrorCode::UpdateBlocked);
    assert_eq!(store.current_root().version, 1);
    assert_eq!(baseline.verify(&mut store, now)?.targets, verified.targets);

    let unapproved = Repo::new(&keys, [3; 3], [FRESH; 3], false)?.verify(&mut store, now)?;
    let target = artifact(false)?;
    let selection = UpdateSelection {
        component: target.component,
        channel: "stable".into(),
        target_digest: Some(target.package_digest.clone()),
    };
    rejected(
        service.apply_update(selection, &unapproved),
        ErrorCode::UpdateBlocked,
    );
    rejected(
        service.stage_store().stage_bytes(&target, PAYLOAD),
        ErrorCode::UpdateBlocked,
    );
    assert!(
        !service
            .stage_store()
            .package_dir(target.component, &target.package_digest)
            .exists()
    );
    Ok(())
}
