//! Release signing and verification using the updater's canonical metadata.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use core_contracts::CoreError;
use core_domain::{ErrorCode, PackageDigest};
use core_updater::metadata::{
    CiProvenance, RoleKind, RoleThreshold, RootMetadata, SignedMetadata, SnapshotMetadata,
    TargetArtifact, TargetsMetadata, TimestampMetadata, TrustStore, canonical_json_bytes,
    sign_canonical, verifying_key_record,
};
use core_updater::policy::UpdateComponent;
use jiff::Timestamp;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempDir};
use zeroize::{Zeroize, Zeroizing};

const SPEC: &str = "1.0.37";
const ROOT: &str = "tuf-root.json";
const TARGETS: &str = "tuf-targets.json";
const SNAPSHOT: &str = "tuf-snapshot.json";
const TIMESTAMP: &str = "tuf-timestamp.json";
const ROLE_ENV: [(RoleKind, &str); 4] = [
    (RoleKind::Root, "TUF_ROOT_KEY_HEX"),
    (RoleKind::Targets, "TUF_TARGETS_KEY_HEX"),
    (RoleKind::Snapshot, "TUF_SNAPSHOT_KEY_HEX"),
    (RoleKind::Timestamp, "TUF_TIMESTAMP_KEY_HEX"),
];
type Keys = BTreeMap<RoleKind, Zeroizing<[u8; 32]>>;

#[derive(Debug, Serialize)]
pub struct TufReleaseSummary {
    release_version: String,
    metadata_version: u64,
    target_count: usize,
}

#[derive(Debug, Serialize)]
pub struct TufVerifySummary {
    root_version: u64,
    targets_version: u64,
    snapshot_version: u64,
    timestamp_version: u64,
    target_count: usize,
    artifacts_verified: usize,
    negative_controls_passed: bool,
}

pub fn generate_tuf_release(
    version: &str,
    metadata_version: u64,
    publish_dir: &Path,
    root_metadata_path: &Path,
    output_dir: &Path,
) -> Result<TufReleaseSummary, String> {
    let root_bytes =
        fs::read(root_metadata_path).map_err(|err| format!("cannot read TUF root: {err}"))?;
    let env = |name| std::env::var(name).map_err(|_| format!("{name} is missing or invalid"));
    let provenance = (env("GITHUB_WORKFLOW_REF")?, env("GITHUB_SHA")?);
    if provenance.1.len() != 40 || !provenance.1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("GITHUB_SHA must be a 40-character commit SHA".into());
    }
    let mut keys = Keys::new();
    for (role, var) in ROLE_ENV {
        let encoded = Zeroizing::new(env(var)?);
        let mut key = Zeroizing::new([0; 32]);
        hex::decode_to_slice(encoded.as_bytes(), &mut *key)
            .map_err(|_| format!("{var} must contain 64 hexadecimal characters"))?;
        keys.insert(role, key);
    }
    generate(
        version,
        metadata_version,
        publish_dir,
        output_dir,
        &root_bytes,
        &keys,
        &provenance,
        Timestamp::now(),
    )
}

#[allow(clippy::too_many_arguments)]
fn generate(
    version: &str,
    metadata_version: u64,
    publish_dir: &Path,
    output_dir: &Path,
    root_bytes: &[u8],
    keys: &Keys,
    (workflow_ref, commit_sha): &(String, String),
    now: Timestamp,
) -> Result<TufReleaseSummary, String> {
    if metadata_version == 0 {
        return Err("TUF metadata version must be >= 1".into());
    }
    if version.split('.').count() != 3
        || version
            .split('.')
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err("release version must be numeric major.minor.patch".into());
    }
    let root =
        serde_json::from_slice(root_bytes).map_err(|err| format!("invalid TUF root: {err}"))?;
    let (_state, mut trust) = bootstrap(root, now)?;
    let pinned = trust.current_root();
    if pinned.spec_version != SPEC || pinned.keys.len() != ROLE_ENV.len() {
        return Err("release root must use TUF 1.0.37 with four role keys".into());
    }
    let mut ids = BTreeSet::new();
    for (role, var) in ROLE_ENV {
        let (id, record) =
            verifying_key_record(keys.get(&role).ok_or_else(|| format!("missing {var}"))?);
        if !pinned
            .roles
            .get(&role)
            .is_some_and(|r| r.threshold == 1 && r.key_ids.as_slice() == [id.as_str()])
            || pinned.keys.get(&id) != Some(&record)
            || !ids.insert(id)
        {
            return Err(format!("{var} does not match its distinct pinned TUF role"));
        }
    }
    let mut targets = Vec::new();
    for path in package_files(publish_dir)? {
        let (sha256, length) = package_hash(&path)?;
        targets.push(TargetArtifact {
            component: UpdateComponent::Core,
            version: version.into(),
            package_digest: PackageDigest::parse(format!("sha256:{sha256}"))
                .map_err(|err| err.to_string())?,
            ci_provenance: CiProvenance {
                workflow_ref: workflow_ref.clone(),
                commit_sha: commit_sha.clone(),
                artifact_sha256: sha256.clone(),
            },
            sha256,
            length,
            min_profile_schema: 1,
            max_profile_schema: 1,
            publisher_approved: true,
        });
    }
    if targets.is_empty() {
        return Err("publish directory contains no release packages".into());
    }
    let targets = TargetsMetadata {
        spec_version: SPEC.into(),
        version: metadata_version,
        expires_utc: expiry(now, 90)?,
        channel: "stable".into(),
        upstream_observed: BTreeMap::new(),
        targets,
    };
    let repo = Repository::link(
        sign(targets, RoleKind::Targets, keys)?,
        metadata_version,
        now,
        keys,
    )?;
    repo.verify(&mut trust, now)
        .map_err(|err| err.to_string())?;
    fs::create_dir_all(output_dir)
        .map_err(|err| format!("cannot create output directory: {err}"))?;
    // The signed parent links cover the exact canonical bytes written here.
    for (name, bytes) in [
        (ROOT, root_bytes),
        (TARGETS, &canonical(&repo.targets)?),
        (SNAPSHOT, &canonical(&repo.snapshot)?),
        (TIMESTAMP, &canonical(&repo.timestamp)?),
    ] {
        write_atomic(output_dir, name, bytes)
            .map_err(|err| format!("cannot write {name}: {err}"))?;
    }
    Ok(TufReleaseSummary {
        release_version: version.into(),
        metadata_version,
        target_count: repo.targets.signed.targets.len(),
    })
}

pub fn verify_tuf_release(
    root_metadata_path: &Path,
    metadata_dir: &Path,
    artifacts_dir: Option<&Path>,
) -> Result<TufVerifySummary, String> {
    let now = Timestamp::now();
    let (_state, mut trust) = bootstrap(read_json(root_metadata_path, false)?, now)?;
    let repo = Repository {
        timestamp: read_json(&metadata_dir.join(TIMESTAMP), true)?,
        snapshot: read_json(&metadata_dir.join(SNAPSHOT), true)?,
        targets: read_json(&metadata_dir.join(TARGETS), true)?,
    };
    repo.verify(&mut trust, now)
        .map_err(|err| err.to_string())?;
    let targets = &repo.targets.signed.targets;
    let has_conflict = targets.iter().any(|t| {
        t.package_digest.as_str().strip_prefix("sha256:") != Some(t.sha256.as_str())
            || t.ci_provenance.artifact_sha256 != t.sha256
    });
    if targets.is_empty() || has_conflict {
        return Err("signed TUF release has no packages or has conflicting digests".into());
    }
    if let Some(dir) = artifacts_dir {
        // TargetArtifact has no filename. Match distinct packages by signed digest and size.
        let mut available = BTreeMap::<_, usize>::new();
        for path in package_files(dir)? {
            *available.entry(package_hash(&path)?).or_default() += 1;
        }
        for target in targets {
            let Some(count) = available
                .get_mut(&(target.sha256.clone(), target.length))
                .filter(|count| **count > 0)
            else {
                return Err(format!(
                    "missing package: {} ({} bytes)",
                    target.package_digest, target.length
                ));
            };
            *count -= 1;
        }
    }
    negative_controls(&repo, &mut trust, now)?;
    Ok(TufVerifySummary {
        root_version: trust.current_root().version,
        targets_version: repo.targets.signed.version,
        snapshot_version: repo.snapshot.signed.version,
        timestamp_version: repo.timestamp.signed.version,
        target_count: targets.len(),
        artifacts_verified: artifacts_dir.map_or(0, |_| targets.len()),
        negative_controls_passed: true,
    })
}

#[derive(Clone)]
struct Repository {
    timestamp: SignedMetadata<TimestampMetadata>,
    snapshot: SignedMetadata<SnapshotMetadata>,
    targets: SignedMetadata<TargetsMetadata>,
}

impl Repository {
    fn link(
        targets: SignedMetadata<TargetsMetadata>,
        version: u64,
        now: Timestamp,
        keys: &Keys,
    ) -> Result<Self, String> {
        let (targets_sha256, targets_length) = link_hash(&targets)?;
        let snapshot = SnapshotMetadata {
            spec_version: SPEC.into(),
            version,
            expires_utc: expiry(now, 30)?,
            targets_version: targets.signed.version,
            targets_sha256,
            targets_length,
        };
        let snapshot = sign(snapshot, RoleKind::Snapshot, keys)?;
        let (snapshot_sha256, snapshot_length) = link_hash(&snapshot)?;
        let timestamp = TimestampMetadata {
            spec_version: SPEC.into(),
            version,
            expires_utc: expiry(now, 7)?,
            snapshot_version: snapshot.signed.version,
            snapshot_sha256,
            snapshot_length,
        };
        Ok(Self {
            timestamp: sign(timestamp, RoleKind::Timestamp, keys)?,
            snapshot,
            targets,
        })
    }

    fn verify(&self, trust: &mut TrustStore, now: Timestamp) -> Result<(), CoreError> {
        trust
            .verify_repository(&self.timestamp, &self.snapshot, &self.targets, now)
            .map(|_| ())
    }
}

fn bootstrap(
    root: SignedMetadata<RootMetadata>,
    now: Timestamp,
) -> Result<(TempDir, TrustStore), String> {
    let state = tempfile::tempdir().map_err(|err| err.to_string())?;
    let trust = TrustStore::bootstrap(state.path(), root, now).map_err(|err| err.to_string())?;
    Ok((state, trust))
}

fn expiry(now: Timestamp, days: i64) -> Result<String, String> {
    Timestamp::from_second(now.as_second() + days * 86_400)
        .map(|until| until.to_string())
        .map_err(|err| err.to_string())
}

fn sign<T: Serialize>(value: T, role: RoleKind, keys: &Keys) -> Result<SignedMetadata<T>, String> {
    let key = keys
        .get(&role)
        .ok_or_else(|| format!("missing {role:?} signing key"))?;
    let (id, _) = verifying_key_record(key);
    let mut signers = [(id.as_str(), **key)];
    let result = sign_canonical(value, &signers).map_err(|err| err.to_string());
    signers[0].1.zeroize();
    result
}

fn read_json<T: Serialize + DeserializeOwned>(path: &Path, exact: bool) -> Result<T, String> {
    let bytes = fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let value = serde_json::from_slice(&bytes)
        .map_err(|err| format!("invalid JSON in {}: {err}", path.display()))?;
    if exact && canonical(&value)? != bytes {
        return Err(format!("noncanonical TUF metadata: {}", path.display()));
    }
    Ok(value)
}

fn canonical(value: &impl Serialize) -> Result<Vec<u8>, String> {
    canonical_json_bytes(value).map_err(|err| err.to_string())
}

fn link_hash(value: &impl Serialize) -> Result<(String, u64), String> {
    let bytes = canonical(value)?;
    Ok((hex::encode(Sha256::digest(&bytes)), bytes.len() as u64))
}

fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(dir.join(name))?;
    Ok(())
}

fn package_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let entries =
        fs::read_dir(dir).map_err(|err| format!("cannot list {}: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if ![
            ".zip",
            ".msi",
            ".exe",
            ".tar.gz",
            ".tar.xz",
            ".deb",
            ".AppImage",
        ]
        .into_iter()
        .any(|ext| name.ends_with(ext))
        {
            continue;
        }
        if !entry.file_type().map_err(|err| err.to_string())?.is_file() {
            return Err(format!("not a regular package file: {name}"));
        }
        paths.push(entry.path());
    }
    paths.sort_unstable();
    Ok(paths)
}

fn package_hash(path: &Path) -> Result<(String, u64), String> {
    let error = |err| format!("cannot hash {}: {err}", path.display());
    let mut file = File::open(path).map_err(error)?;
    let mut buffer = [0; 16 * 1024];
    let (mut hash, mut length) = (Sha256::new(), 0);
    loop {
        let count = file.read(&mut buffer).map_err(error)?;
        if count == 0 {
            return Ok((hex::encode(hash.finalize()), length));
        }
        hash.update(&buffer[..count]);
        length += count as u64;
    }
}

fn flip_signature(targets: &mut SignedMetadata<TargetsMetadata>) -> Result<(), String> {
    let entry = targets
        .signatures
        .first_mut()
        .ok_or("no target signature to test")?;
    let mut signature = hex::decode(&entry.sig_hex).map_err(|_| "invalid target signature hex")?;
    *signature.first_mut().ok_or("empty target signature")? ^= 1;
    entry.sig_hex = hex::encode(signature);
    Ok(())
}

fn rejected(result: Result<(), CoreError>, code: ErrorCode, message: &str) -> Result<(), String> {
    match result {
        Err(err) if err.code == code && err.message == message => Ok(()),
        other => Err(format!(
            "TUF negative control expected '{message}', got {other:?}"
        )),
    }
}

fn negative_controls(
    repo: &Repository,
    trust: &mut TrustStore,
    now: Timestamp,
) -> Result<(), String> {
    let mut bad_link = repo.clone();
    bad_link.targets.signed.targets[0].length ^= 1;
    rejected(
        bad_link.verify(trust, now),
        ErrorCode::SignatureFailed,
        "Metadata does not match its signed parent.",
    )?;

    // Public fixture keys can rebuild valid parent links without production keys.
    let (root, keys) = control_root(now)?;
    let (_state, mut trust) = bootstrap(root, now)?;
    let current_ver = repo.targets.signed.version.max(2);
    let mut fixture = repo.targets.signed.clone();
    fixture.version = current_ver;
    fixture.expires_utc = expiry(now, 90)?;
    let mut current = sign(fixture.clone(), RoleKind::Targets, &keys)?;
    Repository::link(current.clone(), current_ver, now, &keys)?
        .verify(&mut trust, now)
        .map_err(|err| err.to_string())?;
    flip_signature(&mut current)?;
    rejected(
        Repository::link(current, current_ver, now, &keys)?.verify(&mut trust, now),
        ErrorCode::SignatureFailed,
        "Metadata signature threshold was not met.",
    )?;
    fixture.version = current_ver - 1;
    let old = Repository::link(
        sign(fixture, RoleKind::Targets, &keys)?,
        current_ver - 1,
        now,
        &keys,
    )?;
    rejected(
        old.verify(&mut trust, now),
        ErrorCode::UpdateBlocked,
        "Metadata version rolled back.",
    )
}

fn control_root(now: Timestamp) -> Result<(SignedMetadata<RootMetadata>, Keys), String> {
    let mut root = RootMetadata {
        spec_version: SPEC.into(),
        version: 1,
        expires_utc: expiry(now, 365)?,
        consistent_snapshot: true,
        keys: BTreeMap::new(),
        roles: BTreeMap::new(),
    };
    let mut keys = Keys::new();
    for ((role, _), seed) in ROLE_ENV.into_iter().zip(1_u8..) {
        let key = Zeroizing::new([seed; 32]);
        let (id, record) = verifying_key_record(&key);
        root.keys.insert(id.clone(), record);
        let threshold = RoleThreshold {
            key_ids: vec![id],
            threshold: 1,
        };
        root.roles.insert(role, threshold);
        keys.insert(role, key);
    }
    Ok((sign(root, RoleKind::Root, &keys)?, keys))
}

#[cfg(test)]
mod tests {
    use super::*;
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn tracked_root_bootstraps() -> TestResult {
        let pinned = serde_json::from_slice(include_bytes!("../../../docs/signing/tuf-root.json"))?;
        let (_state, trust) = bootstrap(pinned, "2026-12-01T00:00:00Z".parse()?)?;
        assert_eq!(trust.current_root().version, 1);
        assert_eq!(trust.current_root().spec_version, SPEC);
        assert_eq!(trust.current_root().keys.len(), 4);
        Ok(())
    }

    #[test]
    fn signs_in_place_and_rejects_tampering() -> TestResult {
        let now = Timestamp::now();
        let (root, mut keys) = control_root(now)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        let root = canonical(&root)?;
        let provenance = ("fixture-workflow".into(), "a".repeat(40));
        let generate_v = |meta_ver: u64, keys: &Keys| {
            generate("0.5.0", meta_ver, path, path, &root, keys, &provenance, now)
        };
        assert!(generate_v(1, &keys).is_err());
        for (name, bytes) in [
            ("z.tar.gz", b"world"),
            ("a.zip", b"hello"),
            ("a.zip.sig", b"extra"),
        ] {
            fs::write(path.join(name), bytes)?;
        }
        assert!(generate_v(0, &keys).is_err());
        let correct = keys.insert(RoleKind::Targets, Zeroizing::new([9; 32]));
        assert!(generate_v(2, &keys).is_err());
        assert!(!path.join(TIMESTAMP).exists());
        keys.extend(correct.map(|key| (RoleKind::Targets, key)));
        let summary = generate_v(4, &keys)?;
        assert_eq!(summary.target_count, 2);
        assert_eq!(summary.metadata_version, 4);
        let verify = |artifacts| verify_tuf_release(&path.join(ROOT), path, artifacts);
        let verified = verify(Some(path))?;
        assert_eq!(verified.artifacts_verified, 2);
        assert_eq!(verified.targets_version, 4);
        assert_eq!(verified.snapshot_version, 4);
        assert_eq!(verified.timestamp_version, 4);
        assert!(verified.negative_controls_passed);
        let mut targets: SignedMetadata<TargetsMetadata> = read_json(&path.join(TARGETS), true)?;
        assert_eq!(targets.signed.targets[0].length, 5);
        assert_eq!(
            targets.signed.targets[0].sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        fs::write(path.join("a.zip"), b"jello")?;
        assert!(verify(Some(path)).is_err());
        assert_eq!(verify(None)?.artifacts_verified, 0);
        flip_signature(&mut targets)?;
        fs::write(path.join(TARGETS), canonical(&targets)?)?;
        assert!(verify(None).is_err());
        Ok(())
    }

    #[test]
    fn package_files_includes_tar_xz() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        for name in [
            "numera-firefox-0.9.0-linux-x86_64.tar.xz",
            "numera-chromium-0.9.0-windows-x64.zip",
            "numera-firefox-0.9.0-linux-x86_64.tar.xz.sig",
        ] {
            fs::write(path.join(name), b"pkg")?;
        }
        let names: Vec<String> = package_files(path)?
            .into_iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(
            names,
            vec![
                "numera-chromium-0.9.0-windows-x64.zip",
                "numera-firefox-0.9.0-linux-x86_64.tar.xz",
            ]
        );
        Ok(())
    }
}
