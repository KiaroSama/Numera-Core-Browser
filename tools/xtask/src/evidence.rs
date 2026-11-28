//! Structured evidence records for Numera Core Browser verification gates.
//!
//! Every capability or acceptance check terminates in exactly one of
//! `PASS`, `FAIL`, `BLOCKED`, or `NOT_RUN`.

use serde::{Deserialize, Serialize};

/// Canonical evidence outcome required by Constitution Principle I.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EvidenceOutcome {
    Pass,
    Fail,
    Blocked,
    NotRun,
}

/// One reproducible verification record emitted by `xtask`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRecord {
    pub check_id: String,
    pub phase: String,
    pub timestamp_utc: String,
    pub outcome: EvidenceOutcome,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}
