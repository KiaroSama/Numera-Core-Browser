use core_contracts::{CoreError, LaunchSnapshot, MAX_DEADLINE_MS, validate_identity_request};
use core_domain::{BuildPolicy, DeviceMode, ErrorCode};

use crate::{RegisteredProfile, error, store::validate_profile_format};

pub fn validate_launch_snapshot(
    snapshot: &LaunchSnapshot,
    profile: &RegisteredProfile,
) -> Result<(), CoreError> {
    if snapshot.profile_id != profile.profile_id {
        return Err(error(
            ErrorCode::AuthorizationDenied,
            "Launch snapshot does not match the registered profile.",
        ));
    }
    if snapshot.engine != profile.engine_family {
        return Err(error(
            ErrorCode::IncompatibleEngine,
            "Launch engine does not match the registered profile.",
        ));
    }
    validate_profile_format(profile)?;
    if snapshot.idempotency_key.trim().is_empty()
        || snapshot.authority_ref.trim().is_empty()
        || snapshot.identity.schema_revision == 0
        || validate_identity_request(&snapshot.identity).is_err()
        || (snapshot.identity.desktop_os_profile.is_some()
            && snapshot.device_mode != DeviceMode::Desktop)
        || snapshot
            .execution_budget_ms
            .is_some_and(|value| !(1..=MAX_DEADLINE_MS).contains(&value))
        || (snapshot.build_policy == BuildPolicy::PinnedDigest && snapshot.package_digest.is_none())
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Launch snapshot contains invalid identity, authority, package, or budget settings.",
        ));
    }
    Ok(())
}
