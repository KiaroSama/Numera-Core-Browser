//! Acceptance test harness crate for Numera Core Browser.
//!
//! Root native, identity, network, and paired Manager integration fixtures register
//! explicit Cargo test targets here starting in Phase G02.

use core_contracts::{NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR};
use core_domain::EngineFamily;

/// Returns the acceptance crate marker version for G01 wiring checks.
#[must_use]
pub const fn harness_schema_version() -> u32 {
    NCB_SCHEMA_REVISION
}

/// Returns the canonical NCB-2 contract identity exercised by acceptance fixtures.
#[must_use]
pub const fn contract_identity() -> (&'static str, u32, u32) {
    (NCB_NAMESPACE, NCB_WIRE_MAJOR, NCB_SCHEMA_REVISION)
}

/// Returns the closed set of genuine source-built browser engines covered by acceptance suites.
#[must_use]
pub const fn supported_engines() -> [EngineFamily; 2] {
    [EngineFamily::Chromium, EngineFamily::Firefox]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_seam_matches_ncb2_and_two_engine_scope() {
        assert_eq!(contract_identity(), ("numera.core", 2, 1));
        assert_eq!(
            supported_engines(),
            [EngineFamily::Chromium, EngineFamily::Firefox]
        );
    }
}
