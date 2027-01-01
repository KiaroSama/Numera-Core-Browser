//! Verify staged candidates, activate them, and retain packages leased by sessions.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};

use core_contracts::{CacheCategory, CachePurgeRequest, CoreError};
use core_domain::{ErrorCode, PackageDigest, SessionId};
use serde::{Deserialize, Serialize};

use crate::cache::{dir_tree_bytes, purge_cache};
use crate::policy::{UpdateComponent, atomic_write_bytes, updater_error};
use crate::stage::{StageStore, StagedPackage};

pub(crate) fn lock_error() -> CoreError {
    updater_error(
        ErrorCode::RecoveryRequired,
        "Update state could not be locked.",
    )
}

pub(crate) fn storage_error(error: io::Error) -> CoreError {
    updater_error(
        ErrorCode::UpdateBlocked,
        &format!("Cannot access update storage: {error}"),
    )
}

static ACTIVE_MUTATION: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedCandidate {
    pub staged: StagedPackage,
    pub verified_targets_version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationPolicy {
    pub allow_core_handover: bool,
    pub active_daemon_sessions: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivationOutcome {
    Activated,
    DeferredCoreHandover,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationResult {
    pub component: UpdateComponent,
    pub active_digest: PackageDigest,
    pub previous_digest: Option<PackageDigest>,
    pub outcome: ActivationOutcome,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardedActivationResult {
    pub activation: ActivationResult,
    pub purged_digests: Vec<PackageDigest>,
    pub reclaimed_bytes: u64,
}

#[derive(Debug, Default)]
pub struct PackageLeaseRegistry {
    leases: Mutex<BTreeMap<SessionId, (UpdateComponent, PackageDigest)>>,
}

impl PackageLeaseRegistry {
    pub fn acquire_lease(
        &self,
        session_id: SessionId,
        component: UpdateComponent,
        digest: PackageDigest,
    ) -> Result<(), CoreError> {
        let mut leases = self.leases.lock().map_err(|_| lock_error())?;
        let lease = (component, digest);
        match leases.entry(session_id) {
            Entry::Vacant(entry) => {
                entry.insert(lease);
            }
            Entry::Occupied(entry) if entry.get() == &lease => {}
            Entry::Occupied(_) => {
                return Err(updater_error(
                    ErrorCode::OwnershipConflict,
                    "The session already holds a different package lease.",
                ));
            }
        }
        Ok(())
    }

    pub fn release_lease(&self, session_id: &SessionId) -> Result<(), CoreError> {
        self.leases
            .lock()
            .map_err(|_| lock_error())?
            .remove(session_id);
        Ok(())
    }

    pub fn is_leased(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<bool, CoreError> {
        Ok(self
            .leases
            .lock()
            .map_err(|_| lock_error())?
            .values()
            .any(|(owner, leased)| *owner == component && leased == digest))
    }

    pub fn leased_digests(
        &self,
        component: UpdateComponent,
    ) -> Result<BTreeSet<PackageDigest>, CoreError> {
        let leases = self.leases.lock().map_err(|_| lock_error())?;
        Ok(digests_for(&leases, component))
    }
}

fn digests_for(
    leases: &BTreeMap<SessionId, (UpdateComponent, PackageDigest)>,
    component: UpdateComponent,
) -> BTreeSet<PackageDigest> {
    leases
        .values()
        .filter(|(owner, _)| *owner == component)
        .map(|(_, digest)| digest.clone())
        .collect()
}

#[derive(Debug, Clone)]
pub struct ActiveStore {
    state_dir: PathBuf,
}

impl ActiveStore {
    pub fn new(state_dir: &Path) -> Self {
        Self {
            state_dir: state_dir.to_path_buf(),
        }
    }

    fn pointer_path(&self, component: UpdateComponent) -> PathBuf {
        self.state_dir
            .join("active")
            .join(format!("{component}.json"))
    }

    pub fn active_digest(
        &self,
        component: UpdateComponent,
    ) -> Result<Option<PackageDigest>, CoreError> {
        let path = self.pointer_path(component);
        // Active pointers are owned regular files, never links or special files.
        // Inspect before opening so a named pipe cannot block update recovery.
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if is_regular_pointer(&metadata) => {}
            Ok(_) => return Err(invalid_pointer()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(storage_error(error)),
        }
        let file = File::open(&path).map_err(storage_error)?;
        if !is_regular_pointer(&file.metadata().map_err(storage_error)?) {
            return Err(invalid_pointer());
        }
        let mut bytes = Vec::new();
        file.take(1025)
            .read_to_end(&mut bytes)
            .map_err(storage_error)?;
        if bytes.len() > 1024 {
            return Err(invalid_pointer());
        }
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| invalid_pointer())
    }

    pub fn set_active_digest(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<Option<PackageDigest>, CoreError> {
        let _guard = ACTIVE_MUTATION.lock().map_err(|_| lock_error())?;
        let previous = self.active_digest(component)?;
        self.write_pointer(component, digest)?;
        Ok(previous)
    }

    fn write_pointer(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<(), CoreError> {
        let bytes = serde_json::to_vec(digest).map_err(|_| invalid_pointer())?;
        atomic_write_bytes(&self.pointer_path(component), &bytes)
    }
}

fn is_regular_pointer(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    metadata.is_file() && !metadata.file_type().is_symlink()
}

fn invalid_pointer() -> CoreError {
    updater_error(
        ErrorCode::RecoveryRequired,
        "The active package pointer is invalid.",
    )
}

pub fn activate_candidate(
    stage_store: &StageStore,
    active_store: &ActiveStore,
    candidate: VerifiedCandidate,
    policy: ActivationPolicy,
) -> Result<ActivationResult, CoreError> {
    let _guard = ACTIVE_MUTATION.lock().map_err(|_| lock_error())?;
    let staged = candidate.staged;
    let component = staged.component;
    let persisted = stage_store
        .load_staged(component, &staged.package_digest)?
        .ok_or_else(|| {
            updater_error(
                ErrorCode::MissingPackage,
                "The verified candidate is no longer staged.",
            )
        })?;
    if persisted != staged {
        return Err(updater_error(
            ErrorCode::SignatureFailed,
            "The staged candidate changed after verification.",
        ));
    }
    let previous_digest = active_store.active_digest(component)?;
    if component == UpdateComponent::Core
        && policy.active_daemon_sessions > 0
        && !policy.allow_core_handover
    {
        return Ok(ActivationResult {
            component,
            active_digest: previous_digest.clone().unwrap_or(staged.package_digest),
            previous_digest,
            outcome: ActivationOutcome::DeferredCoreHandover,
            note: "Core activation was deferred because active sessions cannot be handed over yet."
                .into(),
        });
    }
    active_store.write_pointer(component, &staged.package_digest)?;
    Ok(ActivationResult {
        component,
        active_digest: staged.package_digest,
        previous_digest,
        outcome: ActivationOutcome::Activated,
        note: "Activated for new sessions. Existing leases were not changed.".into(),
    })
}

pub fn collect_unreferenced_packages(
    stage_store: &StageStore,
    active_store: &ActiveStore,
    leases: &PackageLeaseRegistry,
    component: UpdateComponent,
) -> Result<Vec<PackageDigest>, CoreError> {
    let _guard = ACTIVE_MUTATION.lock().map_err(|_| lock_error())?;
    let active = active_store.active_digest(component)?;
    let packages = stage_store.list_packages(component)?;
    let guard = leases.leases.lock().map_err(|_| lock_error())?;
    let leased = digests_for(&guard, component);
    let mut deleted = Vec::new();
    for digest in packages {
        if active.as_ref() != Some(&digest) && !leased.contains(&digest) {
            stage_store.delete_package_dir(component, &digest)?;
            deleted.push(digest);
        }
    }
    drop(guard);
    Ok(deleted)
}

/// Activates a verified candidate and, when activated, immediately reclaims unreferenced packages and scratch caches.
pub fn apply_guarded_update(
    state_dir: &Path,
    stage_store: &StageStore,
    active_store: &ActiveStore,
    leases: &PackageLeaseRegistry,
    candidate: VerifiedCandidate,
    policy: ActivationPolicy,
) -> Result<GuardedActivationResult, CoreError> {
    let component = candidate.staged.component;
    let activation = activate_candidate(stage_store, active_store, candidate, policy)?;
    if activation.outcome != ActivationOutcome::Activated {
        return Ok(GuardedActivationResult {
            activation,
            purged_digests: Vec::new(),
            reclaimed_bytes: 0,
        });
    }
    let active = active_store.active_digest(component)?;
    let leased = leases.leased_digests(component)?;
    let mut reclaimed_bytes = 0u64;
    for digest in stage_store.list_packages(component)? {
        if active.as_ref() != Some(&digest) && !leased.contains(&digest) {
            reclaimed_bytes = reclaimed_bytes
                .saturating_add(dir_tree_bytes(&stage_store.package_dir(component, &digest)));
        }
    }
    let purged_digests =
        collect_unreferenced_packages(stage_store, active_store, leases, component)?;
    let scratch_purge = purge_cache(
        state_dir,
        active_store,
        leases,
        &CachePurgeRequest {
            categories: Some(vec![
                CacheCategory::TempScratch,
                CacheCategory::StaleDownloads,
            ]),
            dry_run: false,
        },
    )?;
    reclaimed_bytes = reclaimed_bytes.saturating_add(scratch_purge.reclaimed_bytes);
    Ok(GuardedActivationResult {
        activation,
        purged_digests,
        reclaimed_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_store_rejects_non_regular_pointer() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let store = ActiveStore::new(temp.path());
        let component = UpdateComponent::Chromium;
        let pointer = store.pointer_path(component);
        std::fs::create_dir_all(&pointer)?;
        assert_eq!(
            store.active_digest(component).err().map(|error| error.code),
            Some(ErrorCode::RecoveryRequired)
        );
        std::fs::remove_dir(&pointer)?;

        #[cfg(unix)]
        {
            let outside = temp.path().join("other.json");
            let digest = PackageDigest::from_bytes(b"unrelated-package");
            std::fs::write(&outside, serde_json::to_vec(&digest)?)?;
            std::os::unix::fs::symlink(&outside, &pointer)?;
            assert_eq!(
                store.active_digest(component).err().map(|error| error.code),
                Some(ErrorCode::RecoveryRequired)
            );
            assert_eq!(std::fs::read(&outside)?, serde_json::to_vec(&digest)?);
            std::fs::remove_file(&pointer)?;
        }

        assert_eq!(store.active_digest(component)?, None);
        let digest = PackageDigest::from_bytes(b"active-package");
        store.set_active_digest(component, &digest)?;
        assert_eq!(store.active_digest(component)?, Some(digest));
        Ok(())
    }

    #[test]
    fn lease_registry_and_active_store_handle_edges() -> Result<(), CoreError> {
        let registry = PackageLeaseRegistry::default();
        let s1 = SessionId::new_v4();
        let d1 = PackageDigest::from_bytes(b"pkg-1");
        let d2 = PackageDigest::from_bytes(b"pkg-2");
        registry.acquire_lease(s1.clone(), UpdateComponent::Chromium, d1.clone())?;
        assert!(registry.is_leased(UpdateComponent::Chromium, &d1)?);
        assert!(!registry.is_leased(UpdateComponent::Chromium, &d2)?);
        assert!(
            registry
                .leased_digests(UpdateComponent::Chromium)?
                .contains(&d1)
        );
        registry.release_lease(&s1)?;
        assert!(!registry.is_leased(UpdateComponent::Chromium, &d1)?);

        if let Ok(temp) = tempfile::tempdir() {
            let store = ActiveStore::new(temp.path());
            assert_eq!(store.active_digest(UpdateComponent::Firefox)?, None);
            store.set_active_digest(UpdateComponent::Firefox, &d2)?;
            assert_eq!(store.active_digest(UpdateComponent::Firefox)?, Some(d2));
            let _ = std::fs::write(store.pointer_path(UpdateComponent::Firefox), "not-a-digest");
            assert!(store.active_digest(UpdateComponent::Firefox).is_err());
        }
        Ok(())
    }
}
