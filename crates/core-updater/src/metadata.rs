//! Signed update metadata, root rotation, and persistent rollback floors.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, PackageDigest};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use jiff::Timestamp;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::policy::{UpdateComponent, atomic_write_bytes, updater_error};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleKind {
    Root,
    Timestamp,
    Snapshot,
    Targets,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicKeyRecord {
    pub key_type: String,
    pub public_key_hex: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleThreshold {
    pub key_ids: Vec<String>,
    pub threshold: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureEntry {
    pub key_id: String,
    pub sig_hex: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedMetadata<T> {
    pub signed: T,
    pub signatures: Vec<SignatureEntry>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_utc: String,
    pub consistent_snapshot: bool,
    pub keys: BTreeMap<String, PublicKeyRecord>,
    pub roles: BTreeMap<RoleKind, RoleThreshold>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimestampMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_utc: String,
    pub snapshot_version: u64,
    pub snapshot_sha256: String,
    pub snapshot_length: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_utc: String,
    pub targets_version: u64,
    pub targets_sha256: String,
    pub targets_length: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CiProvenance {
    pub workflow_ref: String,
    pub commit_sha: String,
    pub artifact_sha256: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetArtifact {
    pub component: UpdateComponent,
    pub version: String,
    pub package_digest: PackageDigest,
    pub sha256: String,
    pub length: u64,
    pub min_profile_schema: u32,
    pub max_profile_schema: u32,
    pub ci_provenance: CiProvenance,
    pub publisher_approved: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetsMetadata {
    pub spec_version: String,
    pub version: u64,
    pub expires_utc: String,
    pub channel: String,
    pub upstream_observed: BTreeMap<UpdateComponent, String>,
    pub targets: Vec<TargetArtifact>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedMetadataSet {
    pub root_version: u64,
    pub timestamp: TimestampMetadata,
    pub snapshot: SnapshotMetadata,
    pub targets: TargetsMetadata,
}

pub fn derive_key_id(public_key_bytes: &[u8; 32]) -> String {
    hex::encode(Sha256::digest(public_key_bytes))
}

pub fn verifying_key_record(secret_bytes: &[u8; 32]) -> (String, PublicKeyRecord) {
    let public = SigningKey::from_bytes(secret_bytes)
        .verifying_key()
        .to_bytes();
    (
        derive_key_id(&public),
        PublicKeyRecord {
            key_type: "ed25519".into(),
            public_key_hex: hex::encode(public),
        },
    )
}

pub fn canonical_json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, CoreError> {
    fn sort(value: Value) -> Value {
        match value {
            Value::Array(values) => Value::Array(values.into_iter().map(sort).collect()),
            Value::Object(values) => {
                let sorted: BTreeMap<_, _> = values
                    .into_iter()
                    .map(|(key, value)| (key, sort(value)))
                    .collect();
                Value::Object(sorted.into_iter().collect())
            }
            other => other,
        }
    }
    let value =
        serde_json::to_value(value).map_err(|_| invalid("Cannot encode metadata as JSON."))?;
    serde_json::to_vec(&sort(value)).map_err(|_| invalid("Cannot encode canonical metadata."))
}

pub fn sign_canonical<T: Serialize>(
    signed: T,
    signers: &[(&str, [u8; 32])],
) -> Result<SignedMetadata<T>, CoreError> {
    let bytes = canonical_json_bytes(&signed)?;
    let signatures = signers
        .iter()
        .map(|(key_id, secret)| {
            let signature: Signature = SigningKey::from_bytes(secret).sign(&bytes);
            SignatureEntry {
                key_id: (*key_id).into(),
                sig_hex: hex::encode(signature.to_bytes()),
            }
        })
        .collect();
    Ok(SignedMetadata { signed, signatures })
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionFloor {
    root_version: u64,
    timestamp_version: u64,
    snapshot_version: u64,
    targets_version: u64,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionState {
    current: VersionFloor,
    pending: Option<VersionFloor>,
}
#[derive(Debug, Clone)]
pub struct TrustStore {
    dir: PathBuf,
    root: SignedMetadata<RootMetadata>,
}

impl TrustStore {
    /// The initial root must come from a trusted out-of-band distribution channel.
    pub fn bootstrap(
        state_dir: &Path,
        initial_root: SignedMetadata<RootMetadata>,
        now_utc: Timestamp,
    ) -> Result<Self, CoreError> {
        validate_root(&initial_root.signed)?;
        fresh(&initial_root.signed.expires_utc, now_utc)?;
        verify(&initial_root.signed, RoleKind::Root, &initial_root)?;
        let dir = state_dir.join("trust");
        fs::create_dir_all(&dir).map_err(|_| recovery("Cannot create the trust directory."))?;
        let _lock = lock_state(&dir)?;
        for filename in ["root.json", "versions.json"] {
            if dir
                .join(filename)
                .try_exists()
                .map_err(|_| recovery("Cannot inspect trust state."))?
            {
                return Err(blocked("A trust store already exists."));
            }
        }
        let floor = VersionFloor {
            root_version: initial_root.signed.version,
            ..VersionFloor::default()
        };
        write_floor(&dir, floor, None)?;
        write_state(&dir.join("root.json"), &initial_root)?;
        Ok(Self {
            dir,
            root: initial_root,
        })
    }

    pub fn load(state_dir: &Path) -> Result<Self, CoreError> {
        let dir = state_dir.join("trust");
        let _lock = lock_state(&dir)?;
        let root: SignedMetadata<RootMetadata> = read_state(&dir.join("root.json"))?;
        validate_root(&root.signed)?;
        verify(&root.signed, RoleKind::Root, &root)?;
        read_floor(&dir, root.signed.version)?;
        Ok(Self { dir, root })
    }

    pub fn current_root(&self) -> &RootMetadata {
        &self.root.signed
    }

    pub fn rotate_root(
        &mut self,
        next_root: SignedMetadata<RootMetadata>,
        now_utc: Timestamp,
    ) -> Result<&RootMetadata, CoreError> {
        let _lock = lock_state(&self.dir)?;
        let current = self.read_current_floor()?;
        let old_root = self.current_root();
        let next = &next_root.signed;
        if old_root.version.checked_add(1) != Some(next.version) {
            return Err(blocked("Root rotation requires a consecutive version."));
        }
        validate_root(next)?;
        fresh(&next.expires_utc, now_utc)?;
        verify(old_root, RoleKind::Root, &next_root)?;
        verify(next, RoleKind::Root, &next_root)?;
        let mut pending = VersionFloor {
            root_version: next.version,
            ..current
        };
        for role in [RoleKind::Timestamp, RoleKind::Snapshot] {
            if role_keys(old_root, role)? != role_keys(next, role)? {
                pending.timestamp_version = 0;
                pending.snapshot_version = 0;
            }
        }
        // Publishing the root selects the new floor; an interrupted rotation retains the old floor.
        write_floor(&self.dir, current, Some(pending))?;
        write_state(&self.dir.join("root.json"), &next_root)?;
        self.root = next_root;
        Ok(self.current_root())
    }

    pub fn verify_repository(
        &mut self,
        timestamp: &SignedMetadata<TimestampMetadata>,
        snapshot: &SignedMetadata<SnapshotMetadata>,
        targets: &SignedMetadata<TargetsMetadata>,
        now_utc: Timestamp,
    ) -> Result<VerifiedMetadataSet, CoreError> {
        let _lock = lock_state(&self.dir)?;
        let floor = self.read_current_floor()?;
        let root = self.current_root();
        fresh(&root.expires_utc, now_utc)?;
        let (time, snap, target) = (&timestamp.signed, &snapshot.signed, &targets.signed);
        let snap_link = (
            time.snapshot_version,
            time.snapshot_length,
            time.snapshot_sha256.as_str(),
        );
        let target_link = (
            snap.targets_version,
            snap.targets_length,
            snap.targets_sha256.as_str(),
        );
        verify(root, RoleKind::Timestamp, timestamp)?;
        check_version(
            (&time.spec_version, time.version, &time.expires_utc),
            floor.timestamp_version,
            now_utc,
        )?;
        check_link(snapshot, snap.version, snap_link)?;
        verify(root, RoleKind::Snapshot, snapshot)?;
        check_version(
            (&snap.spec_version, snap.version, &snap.expires_utc),
            floor.snapshot_version,
            now_utc,
        )?;
        check_link(targets, target.version, target_link)?;
        verify(root, RoleKind::Targets, targets)?;
        check_version(
            (&target.spec_version, target.version, &target.expires_utc),
            floor.targets_version,
            now_utc,
        )?;
        if target.targets.iter().any(|artifact| {
            !lower_hex(&artifact.sha256, 64)
                || !lower_hex(&artifact.ci_provenance.artifact_sha256, 64)
                || artifact.min_profile_schema > artifact.max_profile_schema
        }) {
            return Err(invalid("Invalid target digest or profile schema range."));
        }
        let current = VersionFloor {
            root_version: root.version,
            timestamp_version: time.version,
            snapshot_version: snap.version,
            targets_version: target.version,
        };
        write_floor(&self.dir, current, None)?;
        Ok(VerifiedMetadataSet {
            root_version: root.version,
            timestamp: time.clone(),
            snapshot: snap.clone(),
            targets: target.clone(),
        })
    }

    fn read_current_floor(&self) -> Result<VersionFloor, CoreError> {
        let on_disk: SignedMetadata<RootMetadata> = read_state(&self.dir.join("root.json"))?;
        if self.root != on_disk {
            return Err(recovery("Trusted root changed; reload the trust store."));
        }
        read_floor(&self.dir, self.current_root().version)
    }
}
fn validate_root(root: &RootMetadata) -> Result<(), CoreError> {
    validate_header(&root.spec_version, root.version)?;
    parse_expiry(&root.expires_utc)?;
    for (id, record) in &root.keys {
        let key = verifying_key(record).ok_or_else(|| invalid("Invalid Ed25519 public key."))?;
        if &derive_key_id(&key.to_bytes()) != id {
            return Err(invalid("Public key does not match its key ID."));
        }
    }
    for role in [
        RoleKind::Root,
        RoleKind::Timestamp,
        RoleKind::Snapshot,
        RoleKind::Targets,
    ] {
        let threshold = root
            .roles
            .get(&role)
            .ok_or_else(|| invalid("Required metadata role is missing."))?;
        let unique = role_keys(root, role)?;
        if threshold.threshold == 0
            || (threshold.threshold as usize) > unique.len()
            || unique.len() != threshold.key_ids.len()
            || unique.iter().any(|id| !root.keys.contains_key(*id))
        {
            return Err(invalid("Invalid role keys or threshold."));
        }
    }
    Ok(())
}
fn role_keys(root: &RootMetadata, role: RoleKind) -> Result<BTreeSet<&String>, CoreError> {
    root.roles
        .get(&role)
        .map(|role| role.key_ids.iter().collect())
        .ok_or_else(|| invalid("Required metadata role is missing."))
}
fn verifying_key(record: &PublicKeyRecord) -> Option<VerifyingKey> {
    if record.key_type != "ed25519" || !lower_hex(&record.public_key_hex, 64) {
        return None;
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(&record.public_key_hex, &mut bytes).ok()?;
    let key = VerifyingKey::from_bytes(&bytes).ok()?;
    (!key.is_weak()).then_some(key)
}
fn verify<T: Serialize>(
    root: &RootMetadata,
    role: RoleKind,
    metadata: &SignedMetadata<T>,
) -> Result<(), CoreError> {
    let role = root
        .roles
        .get(&role)
        .ok_or_else(|| invalid("Required metadata role is missing."))?;
    let bytes = canonical_json_bytes(&metadata.signed)?;
    let mut verified = BTreeSet::new();
    for entry in &metadata.signatures {
        if verified.contains(&entry.key_id)
            || !role.key_ids.contains(&entry.key_id)
            || !lower_hex(&entry.sig_hex, 128)
        {
            continue;
        }
        if let Some(key) = root.keys.get(&entry.key_id).and_then(verifying_key)
            && let Ok(raw) = hex::decode(&entry.sig_hex)
            && let Ok(signature) = Signature::from_slice(&raw)
            && key.verify_strict(&bytes, &signature).is_ok()
        {
            verified.insert(&entry.key_id);
            if verified.len() >= role.threshold as usize {
                return Ok(());
            }
        }
    }
    Err(signature_failed(
        "Metadata signature threshold was not met.",
    ))
}

type Header<'a> = (&'a str, u64, &'a str);

fn check_version(
    (spec, version, expires): Header<'_>,
    floor: u64,
    now: Timestamp,
) -> Result<(), CoreError> {
    validate_header(spec, version)?;
    if version < floor {
        return Err(blocked("Metadata version rolled back."));
    }
    fresh(expires, now)
}
fn validate_header(spec: &str, version: u64) -> Result<(), CoreError> {
    let patch = spec
        .strip_prefix("1.0.")
        .and_then(|value| value.parse::<u32>().ok());
    if version == 0 || patch.is_none() {
        return Err(invalid("Invalid metadata header."));
    }
    Ok(())
}
fn parse_expiry(value: &str) -> Result<Timestamp, CoreError> {
    if !(value.ends_with('Z') || value.ends_with("+00:00")) {
        return Err(invalid("Metadata expiry must be a UTC timestamp."));
    }
    value
        .parse()
        .map_err(|_| invalid("Invalid metadata expiry timestamp."))
}
fn fresh(expires: &str, now: Timestamp) -> Result<(), CoreError> {
    if parse_expiry(expires)? <= now {
        return Err(updater_error(
            ErrorCode::MetadataExpired,
            "Metadata expired.",
        ));
    }
    Ok(())
}
fn check_link<T: Serialize>(
    metadata: &SignedMetadata<T>,
    actual_version: u64,
    (linked_version, length, digest): (u64, u64, &str),
) -> Result<(), CoreError> {
    let bytes = canonical_json_bytes(metadata)?;
    if linked_version != actual_version
        || usize::try_from(length) != Ok(bytes.len())
        || hex::encode(Sha256::digest(&bytes)) != digest
    {
        return Err(signature_failed(
            "Metadata does not match its signed parent.",
        ));
    }
    Ok(())
}
fn lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}
fn read_floor(dir: &Path, root_version: u64) -> Result<VersionFloor, CoreError> {
    let state: VersionState = read_state(&dir.join("versions.json"))?;
    if state.current.root_version == root_version {
        return Ok(state.current);
    }
    state
        .pending
        .filter(|pending| {
            pending.root_version == root_version
                && state.current.root_version.checked_add(1) == Some(root_version)
        })
        .ok_or_else(|| recovery("Stored version floors do not match the trusted root."))
}
fn write_floor(
    dir: &Path,
    current: VersionFloor,
    pending: Option<VersionFloor>,
) -> Result<(), CoreError> {
    write_state(
        &dir.join("versions.json"),
        &VersionState { current, pending },
    )
}
fn lock_state(dir: &Path) -> Result<File, CoreError> {
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".trust.lock"))
        .map_err(|_| recovery("Cannot open the trust state lock."))?;
    lock.try_lock()
        .map_err(|_| recovery("Trust state is busy or cannot be locked."))?;
    Ok(lock)
}
fn read_state<T: DeserializeOwned>(path: &Path) -> Result<T, CoreError> {
    let file = File::open(path).map_err(|_| recovery("Cannot read persisted trust state."))?;
    serde_json::from_reader(file).map_err(|_| recovery("Persisted trust state is invalid."))
}
fn write_state<T: Serialize>(path: &Path, state: &T) -> Result<(), CoreError> {
    atomic_write_bytes(path, &canonical_json_bytes(state)?)
}
fn invalid(message: &str) -> CoreError {
    updater_error(ErrorCode::InvalidConfiguration, message)
}
fn blocked(message: &str) -> CoreError {
    updater_error(ErrorCode::UpdateBlocked, message)
}
fn recovery(message: &str) -> CoreError {
    updater_error(ErrorCode::RecoveryRequired, message)
}
fn signature_failed(message: &str) -> CoreError {
    updater_error(ErrorCode::SignatureFailed, message)
}
