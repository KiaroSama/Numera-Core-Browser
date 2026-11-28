//! Core enums, manifests, host facts, and effective configuration models for NCB-2.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::{ConfigDigest, PackageDigest};

/// Supported genuine source-built browser engine families (WebKit is out of scope).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EngineFamily {
    Chromium,
    Firefox,
}

/// Active host operating systems and 64-bit architectures (macOS and 32-bit are excluded).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum HostPlatform {
    #[serde(rename = "windows_x86_64")]
    WindowsX8664,
    #[serde(rename = "linux_x86_64")]
    LinuxX8664,
}

impl HostPlatform {
    /// Detects the active compiled host platform, returning `None` on unsupported targets.
    #[must_use]
    pub const fn current() -> Option<Self> {
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            Some(Self::WindowsX8664)
        }
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            Some(Self::LinuxX8664)
        }
        #[cfg(not(any(
            all(target_os = "windows", target_arch = "x86_64"),
            all(target_os = "linux", target_arch = "x86_64")
        )))]
        {
            None
        }
    }
}

/// Device presentation mode applied to a browser profile.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum DeviceMode {
    #[serde(rename = "desktop")]
    Desktop,
    #[serde(rename = "android-emulated")]
    AndroidEmulated,
    #[serde(rename = "ios-emulated")]
    IosEmulated,
}

/// Emulated desktop OS identity profile (distinct from the host binary platform).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DesktopOsProfile {
    Windows,
    Macos,
    Linux,
}

/// Engine package selection policy for launch planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BuildPolicy {
    ApprovedStable,
    PinnedDigest,
}

/// Session lifetime rule after client detach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LifetimePolicy {
    RetainUntilExplicitStop,
    StopOnExplicitOwnerRelease,
}

/// Durable asynchronous operation states defined by NCB-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    Accepted,
    Running,
    CancelRequested,
    Succeeded,
    Failed,
    Cancelled,
    OutcomeUnknown,
}

impl OperationState {
    /// Returns `true` when the operation has reached an immutable terminal state.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::OutcomeUnknown
        )
    }
}

/// Durable browser session lifecycle states defined by NCB-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionLifecycle {
    Admitted,
    Starting,
    Running,
    Stopping,
    Stopped,
    Failed,
    RecoveryRequired,
}

/// Truthful feature support level in a scoped `CapabilitySet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityStatus {
    Supported,
    Partial,
    Unsupported,
}

/// Retry guidance attached to every `CoreError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetryHint {
    Never,
    AfterBackoff,
    ReconcileFirst,
}

/// Allowed proxy URL schemes. SOCKS4 and implicit aliases are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProxyScheme {
    Http,
    Https,
    Socks5,
    Socks5h,
}

/// DNS resolution mode for proxy traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProxyDnsMode {
    Local,
    Remote,
}

/// Stable NCB-2 error code taxonomy (21 canonical codes).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ProtocolMismatch,
    AuthenticationFailed,
    AuthorizationDenied,
    InvalidConfiguration,
    UnsupportedCapability,
    MissingPackage,
    IncompatibleEngine,
    IncompatibleProfileData,
    OwnershipConflict,
    AdmissionTimeout,
    InsufficientResources,
    ProxyFailed,
    TlsValidationFailed,
    LaunchFailed,
    SignatureFailed,
    MetadataExpired,
    UpdateBlocked,
    Cancelled,
    OutcomeUnknown,
    EventCursorExpired,
    RecoveryRequired,
}

/// Observed host graphics backend classification reported truthfully by diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackendKind {
    HardwareAccelerated,
    SoftwareFallback,
    HeadlessUnprobed,
}

/// Observed host operating system, architecture, display, and graphics facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostFacts {
    pub os: String,
    pub arch: String,
    pub supported_platform: Option<HostPlatform>,
    pub display_available: bool,
    pub graphics_backend: GraphicsBackendKind,
    pub graphics_notes: String,
}

/// Verification trust channel attached to an engine package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationPolicy {
    SignedProduction,
    UnsignedDevelopment,
}

/// Metadata describing an immutable, verified engine package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifiedPackage {
    pub engine_family: EngineFamily,
    pub package_id: String,
    pub upstream_version: String,
    pub patch_revision: String,
    pub host_platform: HostPlatform,
    pub digest: PackageDigest,
    pub runtime_root: String,
    pub verification_policy: VerificationPolicy,
}

/// Provenance of an individual value inside `EffectiveConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveFieldOrigin {
    RealHost,
    Configured,
    SeedDerived,
    Unsupported,
}

/// One resolved configuration field recorded in `EffectiveConfig`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectiveFieldValue {
    pub value: String,
    pub origin: EffectiveFieldOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<String>,
}

/// Frozen effective configuration resolved for a launch plan or running session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectiveConfig {
    pub engine_family: EngineFamily,
    pub package_digest: PackageDigest,
    pub config_digest: ConfigDigest,
    pub device_mode: DeviceMode,
    pub desktop_os_profile: DesktopOsProfile,
    pub seed_derivation_revision: u32,
    pub native_profile_format: String,
    pub fields: BTreeMap<String, EffectiveFieldValue>,
    pub unsupported_requests: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_platform_wire_names_match_ncb2_spec() {
        let win = serde_json::to_string(&HostPlatform::WindowsX8664);
        let lin = serde_json::to_string(&HostPlatform::LinuxX8664);
        assert_eq!(win.as_deref().ok(), Some("\"windows_x86_64\""));
        assert_eq!(lin.as_deref().ok(), Some("\"linux_x86_64\""));
    }
}
