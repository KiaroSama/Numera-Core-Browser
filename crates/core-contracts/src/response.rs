use crate::{NCB_NAMESPACE, NCB_WIRE_MAJOR};
use core_domain::{
    ErrorCode, OperationId, OperationState, PackageDigest, ProfileId, RequestId, RetryHint,
    SessionId, SessionLifecycle,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResponseKind {
    Response,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuccessStatus {
    Ok,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorStatus {
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuccessEnvelope {
    pub kind: ResponseKind,
    pub namespace: String,
    pub wire_major: u32,
    pub request_id: RequestId,
    pub status: SuccessStatus,
    pub result: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ErrorEnvelope {
    pub kind: ResponseKind,
    pub namespace: String,
    pub wire_major: u32,
    pub request_id: Option<RequestId>,
    pub status: ErrorStatus,
    pub error: CoreError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoreError {
    pub code: ErrorCode,
    pub message: String,
    pub retry_hint: RetryHint,
    pub operation_id: Option<OperationId>,
    #[serde(deserialize_with = "bounded_details")]
    #[schemars(length(max = 32))]
    pub safe_details: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelloResult {
    pub selected_wire_major: u32,
    pub selected_schema_revision: u32,
    pub server_version: String,
    pub negotiated_features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationAccepted {
    pub operation_id: OperationId,
    pub state: OperationState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationView {
    pub operation_id: OperationId,
    pub state: OperationState,
    pub error: Option<CoreError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionView {
    pub session_id: SessionId,
    pub profile_id: ProfileId,
    pub lifecycle: SessionLifecycle,
    pub package_digest: PackageDigest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateReport {
    pub available: Vec<PackageDigest>,
    pub blocked: Vec<String>,
}

fn bounded_details<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    let details = BTreeMap::deserialize(d)?;
    if details.len() > 32 {
        return Err(serde::de::Error::custom("too many safe details"));
    }
    Ok(details)
}

impl ErrorEnvelope {
    pub fn new(request_id: Option<RequestId>, error: CoreError) -> Self {
        Self {
            kind: ResponseKind::Response,
            namespace: NCB_NAMESPACE.into(),
            wire_major: NCB_WIRE_MAJOR,
            request_id,
            status: ErrorStatus::Error,
            error,
        }
    }
}

impl CoreError {
    pub(crate) fn new(code: ErrorCode, message: &'static str) -> Self {
        Self {
            code,
            message: message.into(),
            retry_hint: RetryHint::Never,
            operation_id: None,
            safe_details: BTreeMap::new(),
        }
    }
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CoreError {}
