//! Profile registration and native writer leases.

pub mod admission;
pub mod snapshot;
pub mod store;

pub use admission::{
    AdmissionRequest, AdmissionService, AdmittedProfile, ProfileLockRecord, acquire_profile_lock,
    generate_lease_nonce, lock_file_path, read_profile_lock, release_profile_lock,
    update_profile_lock,
};
pub use snapshot::validate_launch_snapshot;
pub use store::{
    Principal, ProfileService, RegisteredProfile, canonicalize_profile_dir, paths_overlap,
    resolve_profile_path,
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};

fn error(code: ErrorCode, message: &'static str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}
