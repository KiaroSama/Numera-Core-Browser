//! Chromium launch configuration, identity policy, and automation attachments.

pub mod automation;
pub mod identity;
pub mod launch;

pub use automation::{
    AutomationAccessScope, AutomationAttachment, AutomationProtocol, build_chromium_cdp_attachment,
    validate_automation_endpoint_url,
};
pub use identity::{ChromiumIdentityPolicy, build_chromium_identity_policy};
pub use launch::{ChromiumLaunchSpec, ChromiumLauncher, WorkerRuntime};
