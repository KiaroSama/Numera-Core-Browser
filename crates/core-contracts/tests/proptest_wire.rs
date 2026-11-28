use core_contracts::{
    EmptyRequest, MAX_FRAME_BYTES, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR,
    OperationName, OperationPayload, RequestEnvelope, decode_request,
};
use core_domain::{ErrorCode, RequestId};
use proptest::prelude::*;

fn request(
    major: u32,
    id_tail: u64,
    deadline_ms: u32,
) -> Result<RequestEnvelope, core_domain::IdError> {
    Ok(RequestEnvelope {
        namespace: NCB_NAMESPACE.into(),
        wire_major: major,
        schema_revision: NCB_SCHEMA_REVISION,
        request_id: RequestId::parse(format!("f9871396-69cc-4092-af79-{id_tail:012x}"))?,
        deadline_ms,
        operation: OperationName::EnginesList,
        payload: OperationPayload::EnginesList(EmptyRequest {}),
        extensions: None,
    })
}

proptest! {
    #[test]
    fn valid_round_trips_preserve_correlation(id in 0_u64..(1<<48), deadline in 1_u32..=300_000) {
        let expected = request(NCB_WIRE_MAJOR, id, deadline).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let bytes = serde_json::to_vec(&expected).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decode_request(&bytes), Ok(expected));
    }

    #[test]
    fn invalid_majors_fail_before_mutation(major in prop_oneof![0_u32..2, 3_u32..=u32::MAX]) {
        let request = request(major, 1, 1).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let bytes = serde_json::to_vec(&request).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut mutations = 0;
        let result = decode_request(&bytes).inspect(|_| mutations += 1);
        prop_assert_eq!(mutations, 0);
        prop_assert_eq!(result.err().map(|e| e.error.code), Some(ErrorCode::ProtocolMismatch));
    }

    #[test]
    fn oversized_frames_fail_before_mutation(extra in 1_usize..=2048, byte in any::<u8>()) {
        let mut mutations = 0;
        let frame = vec![byte; MAX_FRAME_BYTES + extra];
        let result = decode_request(&frame).inspect(|_| mutations += 1);
        prop_assert_eq!(mutations, 0);
        let error = result.err().ok_or_else(|| TestCaseError::fail("accepted oversized frame"))?;
        prop_assert_eq!(error.error.code, ErrorCode::InvalidConfiguration);
        prop_assert!(error.error.message.contains("size limit"));
    }
}
