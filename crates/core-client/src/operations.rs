//! Request construction and typed profile, operation, theme, and engine calls.

use core_contracts::{
    CachePurgeRequest, CapabilityQuery, EmptyRequest, ErrorEnvelope, NCB_NAMESPACE,
    NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationPayload, OperationRequest, PackageRequest,
    ProfileRegistration, ProfileRequest, RequestEnvelope, SuccessEnvelope, ThemeSetRequest,
};
use core_domain::{OperationId, ProfileId, RequestId};

use crate::CoreClient;

impl CoreClient {
    pub(crate) async fn call_payload(
        &mut self,
        request_id: RequestId,
        payload: OperationPayload,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call(&RequestEnvelope {
            namespace: NCB_NAMESPACE.into(),
            wire_major: NCB_WIRE_MAJOR,
            schema_revision: NCB_SCHEMA_REVISION,
            request_id,
            deadline_ms: 10_000,
            operation: payload.operation(),
            payload,
            extensions: None,
        })
        .await
    }

    pub(crate) async fn call_fresh(
        &mut self,
        payload: OperationPayload,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_payload(RequestId::new_v4(), payload).await
    }

    pub async fn register_profile(
        &mut self,
        req: ProfileRegistration,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::ProfileRegister(req))
            .await
    }

    pub async fn inspect_profile(
        &mut self,
        profile_id: ProfileId,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::ProfileInspect(ProfileRequest {
            profile_id,
        }))
        .await
    }

    pub async fn get_operation(
        &mut self,
        operation_id: OperationId,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::OperationGet(OperationRequest {
            operation_id,
        }))
        .await
    }

    pub async fn cancel_operation(
        &mut self,
        operation_id: OperationId,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::OperationCancel(OperationRequest {
            operation_id,
        }))
        .await
    }

    pub async fn set_theme(
        &mut self,
        req: ThemeSetRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::ThemeSet(req)).await
    }

    pub async fn capabilities(
        &mut self,
        query: CapabilityQuery,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::CapabilitiesGet(query))
            .await
    }

    pub async fn list_engines(&mut self) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::EnginesList(EmptyRequest {}))
            .await
    }

    pub async fn install_engine(
        &mut self,
        req: PackageRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::EnginesInstall(req)).await
    }

    pub async fn inspect_cache(&mut self) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::CacheInspect(EmptyRequest {}))
            .await
    }

    pub async fn purge_cache(
        &mut self,
        req: CachePurgeRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::CachePurge(req)).await
    }
}
