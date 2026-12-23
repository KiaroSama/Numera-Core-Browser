#![forbid(unsafe_code)]

pub mod activate;
pub mod cache;
pub mod metadata;
pub mod policy;
pub mod recovery;
pub mod stage;

pub use activate::*;
pub use cache::{inspect_cache, purge_cache};
pub use metadata::*;
pub use policy::*;
pub use recovery::*;
pub use stage::*;

use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, OperationId, OperationState, PackageDigest};
use policy::updater_error as error;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationAccepted {
    pub operation_id: OperationId,
    pub component: UpdateComponent,
    pub target_digest: PackageDigest,
    pub coalesced: bool,
    pub state: OperationState,
}

#[derive(Debug)]
pub struct UpdaterService {
    state_dir: PathBuf,
    policy_store: UpdatePolicyStore,
    stage_store: StageStore,
    active_store: ActiveStore,
    coalescer: InFlightCoalescer,
    leases: PackageLeaseRegistry,
}

impl UpdaterService {
    pub fn new(state_dir: PathBuf) -> Result<Self, CoreError> {
        Ok(Self {
            policy_store: UpdatePolicyStore::load_or_default(&state_dir)?,
            stage_store: StageStore::new(&state_dir),
            active_store: ActiveStore::new(&state_dir),
            coalescer: InFlightCoalescer::default(),
            leases: PackageLeaseRegistry::default(),
            state_dir,
        })
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }
    pub fn policy_store(&self) -> &UpdatePolicyStore {
        &self.policy_store
    }
    pub fn set_auto_stable(
        &mut self,
        component: UpdateComponent,
        enabled: bool,
    ) -> Result<ComponentPolicy, CoreError> {
        self.policy_store.set_auto_stable(component, enabled)
    }
    pub fn stage_store(&self) -> &StageStore {
        &self.stage_store
    }
    pub fn active_store(&self) -> &ActiveStore {
        &self.active_store
    }
    pub fn coalescer(&self) -> &InFlightCoalescer {
        &self.coalescer
    }
    pub fn leases(&self) -> &PackageLeaseRegistry {
        &self.leases
    }

    pub fn check_updates(
        &self,
        selection: UpdateSelection,
        verified: &VerifiedMetadataSet,
    ) -> Result<UpdateReport, CoreError> {
        selection.validate()?;
        let component = selection.component;
        let policy = self.policy_store.policy_for(component);
        let active = self.active_store.active_digest(component)?;
        let target = approved_target(&selection, verified);
        let staged = match target {
            Some(target) => self
                .stage_store
                .load_staged(component, &target.package_digest)?
                .map(|_| target.package_digest.clone()),
            None => None,
        };
        Ok(UpdateReport {
            component,
            channel: selection.channel,
            installed: active.clone(),
            active,
            latest_upstream_stable: verified.targets.upstream_observed.get(&component).cloned(),
            latest_approved_compatible: target.map(|target| target.package_digest.clone()),
            staged,
            blocked_reason: target
                .is_none()
                .then(|| "No matching publisher-approved target in the selected channel.".into()),
            auto_stable_enabled: policy.auto_stable_enabled,
            manual_update_available: true,
        })
    }

    pub fn apply_update(
        &self,
        selection: UpdateSelection,
        verified: &VerifiedMetadataSet,
    ) -> Result<OperationAccepted, CoreError> {
        selection.validate()?;
        let target = approved_target(&selection, verified).ok_or_else(|| {
            error(
                ErrorCode::UpdateBlocked,
                "No matching publisher-approved target in the selected channel.",
            )
        })?;
        let operation = self
            .coalescer
            .acquire_or_join(selection.component, &target.package_digest)?;
        Ok(OperationAccepted {
            operation_id: operation.operation_id,
            component: selection.component,
            target_digest: target.package_digest.clone(),
            coalesced: operation.coalesced,
            state: OperationState::Accepted,
        })
    }

    pub fn activate_package(
        &self,
        candidate: VerifiedCandidate,
        policy: ActivationPolicy,
    ) -> Result<ActivationResult, CoreError> {
        activate::activate_candidate(&self.stage_store, &self.active_store, candidate, policy)
    }

    pub fn rollback(&self, selection: RollbackSelection) -> Result<RollbackResult, CoreError> {
        let component = selection.component;
        let digest = &selection.target_digest;
        let target = self
            .stage_store
            .load_staged(component, digest)?
            .ok_or_else(|| {
                error(
                    ErrorCode::MissingPackage,
                    "The rollback target is not staged.",
                )
            })?;
        let restored_snapshot_id = if let Some((profile_dir, record)) = &selection.profile_state {
            let incompatible = || {
                error(
                    ErrorCode::IncompatibleProfileData,
                    "A compatible snapshot for this profile is required before rollback.",
                )
            };
            if record.schema_version == 0
                || !matches!(
                    (component, record.engine_family),
                    (UpdateComponent::Chromium, EngineFamily::Chromium)
                        | (UpdateComponent::Firefox, EngineFamily::Firefox)
                )
            {
                return Err(incompatible());
            }
            if record.schema_version > target.max_profile_schema {
                let snapshot = selection
                    .restore_snapshot
                    .as_ref()
                    .ok_or_else(incompatible)?;
                if snapshot.profile_id != record.profile_id
                    || !(target.min_profile_schema..=target.max_profile_schema)
                        .contains(&snapshot.source_schema_version)
                {
                    return Err(incompatible());
                }
                restore_profile_snapshot(snapshot, profile_dir)?;
                Some(snapshot.snapshot_id.clone())
            } else if record.schema_version < target.min_profile_schema {
                return Err(incompatible());
            } else {
                None
            }
        } else {
            None
        };
        let previous_digest = self.active_store.set_active_digest(component, digest)?;
        Ok(RollbackResult {
            component,
            active_digest: selection.target_digest,
            previous_digest,
            restored_snapshot_id,
        })
    }
}

fn approved_target<'a>(
    selection: &UpdateSelection,
    verified: &'a VerifiedMetadataSet,
) -> Option<&'a TargetArtifact> {
    if selection.channel != verified.targets.channel {
        return None;
    }
    verified
        .targets
        .targets
        .iter()
        .filter(|target| {
            target.component == selection.component
                && target.publisher_approved
                && selection
                    .target_digest
                    .as_ref()
                    .is_none_or(|digest| digest == &target.package_digest)
        })
        .max_by_key(|target| {
            let version: Vec<_> = target
                .version
                .split('.')
                .map(|segment| segment.parse::<u64>().ok())
                .collect();
            (
                version,
                target.version.as_str(),
                target.package_digest.as_str(),
            )
        })
}

pub fn check_updates(
    service: &UpdaterService,
    selection: UpdateSelection,
    verified: &VerifiedMetadataSet,
) -> Result<UpdateReport, CoreError> {
    service.check_updates(selection, verified)
}
pub fn apply_update(
    service: &UpdaterService,
    selection: UpdateSelection,
    verified: &VerifiedMetadataSet,
) -> Result<OperationAccepted, CoreError> {
    service.apply_update(selection, verified)
}
pub fn activate_package(
    service: &UpdaterService,
    candidate: VerifiedCandidate,
    policy: ActivationPolicy,
) -> Result<ActivationResult, CoreError> {
    service.activate_package(candidate, policy)
}
pub fn rollback(
    service: &UpdaterService,
    selection: RollbackSelection,
) -> Result<RollbackResult, CoreError> {
    service.rollback(selection)
}
