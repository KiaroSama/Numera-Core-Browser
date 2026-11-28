use crate::{
    CoreError, ErrorEnvelope, HelloRequest, HelloResult, MAX_DEADLINE_MS, MIN_DEADLINE_MS,
    NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, RequestEnvelope, codec,
    request::RawRequest,
};
use core_domain::ErrorCode;

// Keep the complete correlated error envelope in the public result.
#[allow(clippy::result_large_err)]
pub fn decode_request(bytes: &[u8]) -> Result<RequestEnvelope, ErrorEnvelope> {
    decode_request_raw(bytes)
        .map_err(|error| ErrorEnvelope::new(codec::extract_request_id(bytes), error))
}

pub fn decode_request_raw(bytes: &[u8]) -> Result<RequestEnvelope, CoreError> {
    let raw: RawRequest = codec::parse(codec::frame_text(bytes)?)?;
    if raw.namespace != NCB_NAMESPACE || raw.wire_major != NCB_WIRE_MAJOR {
        return Err(CoreError::new(
            ErrorCode::ProtocolMismatch,
            "Unsupported namespace or wire major.",
        ));
    }
    if raw.schema_revision < NCB_SCHEMA_REVISION
        || !(MIN_DEADLINE_MS..=MAX_DEADLINE_MS).contains(&raw.deadline_ms)
    {
        return Err(codec::invalid("Invalid schema revision or deadline."));
    }
    let request = RequestEnvelope::try_from(raw)
        .map_err(|_| codec::invalid("Invalid payload for operation."))?;
    if let crate::OperationPayload::Hello(hello) = &request.payload {
        negotiate(hello)?;
    }
    Ok(request)
}

pub fn negotiate(req: &HelloRequest) -> Result<HelloResult, CoreError> {
    if req.min_wire_major > req.max_wire_major
        || req.min_schema_revision == 0
        || req.min_schema_revision > req.max_schema_revision
        || !(1..=128).contains(&req.client_name.chars().count())
        || !(1..=64).contains(&req.client_version.chars().count())
    {
        return Err(codec::invalid("Invalid hello range or client identity."));
    }
    if !(req.min_wire_major..=req.max_wire_major).contains(&NCB_WIRE_MAJOR)
        || !(req.min_schema_revision..=req.max_schema_revision).contains(&NCB_SCHEMA_REVISION)
    {
        return Err(CoreError::new(
            ErrorCode::ProtocolMismatch,
            "No common wire major or schema revision.",
        ));
    }
    Ok(HelloResult {
        selected_wire_major: NCB_WIRE_MAJOR,
        selected_schema_revision: NCB_SCHEMA_REVISION,
        server_version: env!("CARGO_PKG_VERSION").into(),
        negotiated_features: Vec::new(),
    })
}
