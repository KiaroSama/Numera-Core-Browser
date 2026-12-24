//! Chromium launch, identity, networking, and automation configuration.
#![forbid(unsafe_code)]

pub mod automation;
pub mod identity;
mod identity_parity;
pub mod launch;
pub mod mobile;
pub mod network;

pub use automation::{
    AutomationAccessScope, AutomationAttachment, AutomationProtocol, build_chromium_cdp_attachment,
    validate_automation_endpoint_url,
};
pub use identity::{ChromiumIdentityPolicy, build_chromium_identity_policy};
pub use launch::{
    ChromiumLaunchSpec, ChromiumLauncher, WorkerRuntime, validate_chromium_env,
    validate_chromium_extra_args,
};
pub use mobile::{ChromiumCdpDeviceMetrics, ChromiumMobilePolicy, build_chromium_mobile_policy};
pub use network::{ChromiumNetworkPolicy, build_chromium_network_policy};
