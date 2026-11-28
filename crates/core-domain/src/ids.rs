//! Canonical validated identifiers, digests, seeds, and scoped references for NCB-2.

use std::fmt;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

/// Maximum permitted byte length for opaque principal-scoped references.
pub const MAX_REF_LEN: usize = 256;

/// Errors returned when constructing validated domain identifiers or digests.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IdError {
    /// UUID string is not canonical lowercase hyphenated format.
    #[error("{kind} must be a canonical lowercase hyphenated UUID")]
    InvalidUuid { kind: &'static str },
    /// Digest string does not match `sha256:<64 lowercase hex chars>`.
    #[error("{kind} must be formatted as sha256:<64 lowercase hex chars>")]
    InvalidDigest { kind: &'static str },
    /// Identity seed does not contain exactly 64 lowercase hexadecimal chars (32 bytes).
    #[error("identity seed must be exactly 64 lowercase hexadecimal characters")]
    InvalidIdentitySeed,
    /// Opaque reference violated length, character, or security boundaries.
    #[error("{kind} is invalid: {reason}")]
    InvalidRef {
        kind: &'static str,
        reason: &'static str,
    },
}

fn validate_canonical_uuid(value: &str, kind: &'static str) -> Result<String, IdError> {
    if value.len() != 36 {
        return Err(IdError::InvalidUuid { kind });
    }
    let parsed = Uuid::parse_str(value).map_err(|_| IdError::InvalidUuid { kind })?;
    let canonical = parsed.hyphenated().to_string();
    if value != canonical {
        return Err(IdError::InvalidUuid { kind });
    }
    Ok(canonical)
}

fn validate_sha256_digest(value: &str, kind: &'static str) -> Result<String, IdError> {
    let Some(hex_part) = value.strip_prefix("sha256:") else {
        return Err(IdError::InvalidDigest { kind });
    };
    if hex_part.len() != 64 || !is_lower_hex(hex_part) {
        return Err(IdError::InvalidDigest { kind });
    }
    Ok(value.to_owned())
}

fn is_lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_printable_non_ws_ascii(s: &str) -> bool {
    s.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

macro_rules! define_uuid_id {
    ($name:ident, $kind:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
        #[schemars(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates a new random v4 canonical identifier.
            #[must_use]
            pub fn new_v4() -> Self {
                Self(Uuid::new_v4().hyphenated().to_string())
            }

            /// Validates and constructs an identifier from a canonical lowercase hyphenated UUID.
            pub fn parse(value: impl AsRef<str>) -> Result<Self, IdError> {
                validate_canonical_uuid(value.as_ref(), $kind).map(Self)
            }

            /// Returns the canonical lowercase hyphenated string representation.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse(s)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Self::parse(raw).map_err(de::Error::custom)
            }
        }
    };
}

macro_rules! define_digest_id {
    ($name:ident, $kind:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
        #[schemars(transparent)]
        pub struct $name(String);

        impl $name {
            /// Parses a `sha256:<64 lowercase hex>` digest string.
            pub fn parse(value: impl AsRef<str>) -> Result<Self, IdError> {
                validate_sha256_digest(value.as_ref(), $kind).map(Self)
            }

            /// Computes a `sha256:` digest directly from raw bytes.
            #[must_use]
            pub fn from_bytes(bytes: &[u8]) -> Self {
                let digest = Sha256::digest(bytes);
                Self(format!("sha256:{}", hex::encode(digest)))
            }

            /// Returns the algorithm-tagged digest string.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse(s)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Self::parse(raw).map_err(de::Error::custom)
            }
        }
    };
}

define_uuid_id!(
    RequestId,
    "request_id",
    "Correlates an NCB-2 request and its response."
);
define_uuid_id!(
    OperationId,
    "operation_id",
    "Identifies a durable asynchronous NCB-2 operation."
);
define_uuid_id!(
    SessionId,
    "session_id",
    "Identifies a durable browser session owned by Core."
);
define_uuid_id!(
    ProfileId,
    "profile_id",
    "Identifies an isolated browser profile."
);
define_uuid_id!(
    LaunchId,
    "launch_id",
    "Identifies a single planned or admitted launch attempt."
);

define_digest_id!(
    PackageDigest,
    "package_digest",
    "SHA-256 digest of a verified immutable engine package."
);
define_digest_id!(
    ConfigDigest,
    "config_digest",
    "SHA-256 digest of a LaunchPlan or frozen EffectiveConfig."
);

/// 32-byte deterministic profile identity seed serialized as 64 lowercase hexadecimal chars.
#[derive(Clone, PartialEq, Eq, Hash, JsonSchema)]
#[schemars(transparent)]
pub struct IdentitySeed(String);

impl IdentitySeed {
    /// Parses a 64-character lowercase hexadecimal identity seed.
    pub fn parse(value: impl AsRef<str>) -> Result<Self, IdError> {
        let s = value.as_ref();
        if s.len() != 64 || !is_lower_hex(s) {
            return Err(IdError::InvalidIdentitySeed);
        }
        Ok(Self(s.to_owned()))
    }

    /// Constructs a seed from exact 32-byte raw seed material.
    #[must_use]
    pub fn from_raw_bytes(bytes: [u8; 32]) -> Self {
        Self(hex::encode(bytes))
    }

    /// Returns the 64-character lowercase hex string.
    #[must_use]
    pub fn as_hex(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for IdentitySeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IdentitySeed([REDACTED])")
    }
}

impl Serialize for IdentitySeed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for IdentitySeed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(raw).map_err(de::Error::custom)
    }
}

/// Opaque principal-scoped secret handle. Never carries raw passwords or credentialed URLs.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
#[schemars(transparent)]
pub struct SecretRef(String);

impl SecretRef {
    /// Parses an opaque secret reference while rejecting inline URLs or whitespace.
    pub fn parse(value: impl AsRef<str>) -> Result<Self, IdError> {
        let s = value.as_ref();
        if s.is_empty() || s.len() > MAX_REF_LEN {
            return Err(IdError::InvalidRef {
                kind: "secret_ref",
                reason: "length must be 1..=256 bytes",
            });
        }
        if !is_printable_non_ws_ascii(s) {
            return Err(IdError::InvalidRef {
                kind: "secret_ref",
                reason: "must contain printable non-whitespace ASCII only",
            });
        }
        if s.contains("://") || s.contains('@') {
            return Err(IdError::InvalidRef {
                kind: "secret_ref",
                reason: "inline URLs or credentials are forbidden",
            });
        }
        Ok(Self(s.to_owned()))
    }

    /// Returns the opaque reference identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretRef([REDACTED])")
    }
}

impl Serialize for SecretRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SecretRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(raw).map_err(de::Error::custom)
    }
}

/// Opaque principal-scoped storage and profile root grant reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
#[schemars(transparent)]
pub struct ResourceGrantRef(String);

impl ResourceGrantRef {
    /// Parses a storage grant reference while blocking traversal sequences.
    pub fn parse(value: impl AsRef<str>) -> Result<Self, IdError> {
        let s = value.as_ref();
        if s.is_empty() || s.len() > MAX_REF_LEN {
            return Err(IdError::InvalidRef {
                kind: "resource_grant_ref",
                reason: "length must be 1..=256 bytes",
            });
        }
        if !is_printable_non_ws_ascii(s) {
            return Err(IdError::InvalidRef {
                kind: "resource_grant_ref",
                reason: "must contain printable non-whitespace ASCII only",
            });
        }
        if s.contains("..") {
            return Err(IdError::InvalidRef {
                kind: "resource_grant_ref",
                reason: "path traversal segments are forbidden",
            });
        }
        Ok(Self(s.to_owned()))
    }

    /// Returns the opaque grant reference string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ResourceGrantRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ResourceGrantRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ResourceGrantRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(raw).map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_uuid_rejects_uppercase_and_braces() {
        let valid = "550e8400-e29b-41d4-a716-446655440000";
        assert!(RequestId::parse(valid).is_ok());
        assert!(RequestId::parse("550E8400-E29B-41D4-A716-446655440000").is_err());
        assert!(RequestId::parse("{550e8400-e29b-41d4-a716-446655440000}").is_err());
        assert!(RequestId::parse("550e8400e29b41d4a716446655440000").is_err());
    }

    #[test]
    fn digest_and_seed_require_lowercase_hex() {
        let digest = PackageDigest::from_bytes(b"numera-core");
        assert!(digest.as_str().starts_with("sha256:"));
        assert_eq!(digest.as_str().len(), 71);
        assert!(PackageDigest::parse(digest.as_str().to_uppercase()).is_err());

        let seed = IdentitySeed::from_raw_bytes([0xab; 32]);
        assert_eq!(seed.as_hex().len(), 64);
        assert_eq!(format!("{seed:?}"), "IdentitySeed([REDACTED])");
        assert!(IdentitySeed::parse("AB".repeat(32)).is_err());
    }

    #[test]
    fn secret_ref_rejects_inline_credentials_and_urls() {
        assert!(SecretRef::parse("vault:proxy:01").is_ok());
        assert!(SecretRef::parse("http://user:pass@127.0.0.1:8080").is_err());
        assert!(SecretRef::parse("user:pass@proxy").is_err());
        assert!(SecretRef::parse("has space").is_err());
        assert_eq!(
            format!("{:?}", SecretRef::parse("vault:proxy:01").ok()),
            "Some(SecretRef([REDACTED]))"
        );
    }

    #[test]
    fn resource_grant_ref_rejects_traversal() {
        assert!(ResourceGrantRef::parse("grant:profile-001").is_ok());
        assert!(ResourceGrantRef::parse("../escape").is_err());
        assert!(ResourceGrantRef::parse("").is_err());
    }
}
