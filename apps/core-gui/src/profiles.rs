//! Profile rows and website-identity isolation checks.

use std::path::PathBuf;

use core_domain::{EngineFamily, ProfileId, WebsiteAppearance};

pub use crate::state::format_rtl_isolated;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    pub profile_id: ProfileId,
    pub display_name: String,
    pub engine_family: EngineFamily,
    pub device_preset_id: String,
    pub data_dir: PathBuf,
    pub website_appearance: WebsiteAppearance,
    pub identity_seed_commitment: String,
    pub active_session: bool,
}

pub fn verify_website_identity_unchanged(before: &ProfileRow, after: &ProfileRow) -> bool {
    before.profile_id == after.profile_id
        && before.website_appearance == after.website_appearance
        && before.identity_seed_commitment == after.identity_seed_commitment
}
