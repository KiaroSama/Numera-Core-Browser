//! Shared domain types for Numera Core Browser (NCB-2).
//!
//! Defines strongly typed identifiers, digests, engine/device enums, host facts,
//! package descriptors, effective configuration records, and theme primitives.

pub mod ids;
pub mod model;
pub mod support;
pub mod theme;

pub use ids::{
    ConfigDigest, IdError, IdentitySeed, LaunchId, OperationId, PackageDigest, ProfileId,
    RequestId, ResourceGrantRef, SecretRef, SessionId,
};
pub use model::{
    BuildPolicy, CapabilityStatus, DesktopOsProfile, DeviceMode, EffectiveConfig,
    EffectiveFieldOrigin, EffectiveFieldValue, EngineFamily, ErrorCode, GraphicsBackendKind,
    HostFacts, HostPlatform, LifetimePolicy, OperationState, ProxyDnsMode, ProxyScheme, RetryHint,
    SessionLifecycle, VerificationPolicy, VerifiedPackage,
};
pub use support::{
    DONATION_WALLETS, DonationWallet, SupportInfo, format_support_text, support_info,
};
pub use theme::{ChromeTheme, ChromeThemeMode, WebsiteAppearance};
