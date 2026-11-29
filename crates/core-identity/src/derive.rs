use core_contracts::CoreError;
use core_domain::{ErrorCode, IdentitySeed};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct DerivationRevision(u32);

impl DerivationRevision {
    pub fn new(value: u32) -> Result<Self, CoreError> {
        if value == 0 {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Derivation revision must be positive.",
            ));
        }
        Ok(Self(value))
    }

    pub const fn value(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for DerivationRevision {
    type Error = CoreError;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl Default for DerivationRevision {
    fn default() -> Self {
        Self(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldDomain {
    Locale,
    Timezone,
    UserAgent,
    ScreenGeometry,
    HardwareConcurrency,
    DeviceMemory,
    WebglNoise,
    CanvasNoise,
    AudioNoise,
}

impl FieldDomain {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Locale => "locale",
            Self::Timezone => "timezone",
            Self::UserAgent => "user_agent",
            Self::ScreenGeometry => "screen_geometry",
            Self::HardwareConcurrency => "hardware_concurrency",
            Self::DeviceMemory => "device_memory",
            Self::WebglNoise => "webgl_noise",
            Self::CanvasNoise => "canvas_noise",
            Self::AudioNoise => "audio_noise",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DerivedValue {
    pub domain: FieldDomain,
    pub revision: DerivationRevision,
    pub digest_hex: String,
}

pub fn derive_profile_value(
    seed: &IdentitySeed,
    revision: DerivationRevision,
    domain: FieldDomain,
) -> DerivedValue {
    DerivedValue {
        domain,
        revision,
        digest_hex: hex::encode(derive_digest(seed, revision, domain)),
    }
}

pub(crate) fn derive_digest(
    seed: &IdentitySeed,
    revision: DerivationRevision,
    domain: FieldDomain,
) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"numera.identity.v1\0");
    // Persisted revisions use a fixed-width, big-endian encoding.
    hash.update(revision.value().to_be_bytes());
    hash.update(b"\0");
    hash.update(domain.as_str());
    hash.update(b"\0");
    hash.update(seed.as_hex());
    hash.finalize().into()
}

pub fn seed_commitment(seed: &IdentitySeed) -> String {
    let mut hash = Sha256::new();
    hash.update(b"numera.seed.commit.v1\0");
    hash.update(seed.as_hex());
    hex::encode(hash.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_revision_including_on_the_wire() {
        assert!(DerivationRevision::new(0).is_err());
        assert!(serde_json::from_str::<DerivationRevision>("0").is_err());
        assert_eq!(DerivationRevision::default().value(), 1);
    }

    #[test]
    fn seed_revision_and_domain_separate_outputs() -> Result<(), CoreError> {
        let seed = IdentitySeed::from_raw_bytes([7; 32]);
        let other = IdentitySeed::from_raw_bytes([8; 32]);
        let revision = DerivationRevision::default();
        let canvas = derive_profile_value(&seed, revision, FieldDomain::CanvasNoise);
        assert_eq!(
            canvas,
            derive_profile_value(&seed, revision, FieldDomain::CanvasNoise)
        );
        for (seed, revision, domain) in [
            (&seed, revision, FieldDomain::AudioNoise),
            (&other, revision, FieldDomain::CanvasNoise),
            (&seed, DerivationRevision::new(2)?, FieldDomain::CanvasNoise),
        ] {
            assert_ne!(
                canvas.digest_hex,
                derive_profile_value(seed, revision, domain).digest_hex
            );
        }
        assert_eq!(canvas.digest_hex.len(), 64);
        assert_ne!(seed_commitment(&seed), seed.as_hex());
        Ok(())
    }
}
