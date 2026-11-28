use core_domain::{OperationId, SessionId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Event,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventEnvelope {
    pub kind: EventKind,
    pub namespace: String,
    pub wire_major: u32,
    pub stream_id: String,
    pub sequence: u64,
    pub operation_id: Option<OperationId>,
    pub session_id: Option<SessionId>,
    pub event: Value,
}
