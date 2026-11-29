//! Chromium launch configuration and automation attachments.

pub mod automation;
pub mod launch;

pub use automation::{
    AutomationAccessScope, AutomationAttachment, AutomationProtocol, build_chromium_cdp_attachment,
    validate_automation_endpoint_url,
};
pub use launch::{ChromiumLaunchSpec, ChromiumLauncher, WorkerRuntime};
