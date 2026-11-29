//! Validated browser-session network policy and protected proxy transport.
#![forbid(unsafe_code)]

pub mod credentials;
pub mod dns;
pub mod policy;
pub mod relay;
pub mod tls;

pub use credentials::{
    CredentialLease, CredentialStore, MemoryCredentialStore, ProtectedCredential,
};
pub use dns::{DnsResolutionPlan, plan_dns};
pub use policy::{
    ProxyHost, UnencryptedAuthPolicy, ValidatedProxySpec, validate_network_policy,
    validate_proxy_spec,
};
pub use relay::{
    PreparedNetwork, RouteEvidence, RouteTest, SessionRelay, TransportClassification,
    classify_transport, prepare_network, verify_route,
};
pub use tls::{ProxyTlsConfig, build_proxy_tls_config};

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};

pub(crate) fn core_error(code: ErrorCode, message: impl Into<String>) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}
