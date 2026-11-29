//! Session operations and protocol negotiation.

use std::time::Duration;

use core_contracts::{
    AutomationAttachRequest, CoreError, ErrorEnvelope, EventsSubscribeRequest, HelloRequest,
    HelloResult, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationName,
    OperationPayload, RequestEnvelope, SessionAttachRequest, SessionFilter, SessionLaunchRequest,
    SessionRequest, SessionStopRequest, SuccessEnvelope,
};
use core_domain::{ErrorCode, ProfileId, RequestId, SessionId};
use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;

use crate::{
    CoreClient, CredentialRef, LocalEndpoint, error, protocol_mismatch, request_data, response,
    transport::{Transport, encode},
    transport_error, unavailable,
};

const HANDSHAKE: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthReply {
    auth: String,
}

impl CoreClient {
    pub async fn connect(
        endpoint: LocalEndpoint,
        credential: CredentialRef,
    ) -> Result<Self, CoreError> {
        Self::connect_with_range(endpoint, credential, NCB_WIRE_MAJOR, NCB_WIRE_MAJOR).await
    }

    pub async fn connect_with_range(
        endpoint: LocalEndpoint,
        credential: CredentialRef,
        min_wire_major: u32,
        max_wire_major: u32,
    ) -> Result<Self, CoreError> {
        if min_wire_major > max_wire_major {
            return Err(protocol_mismatch());
        }
        let (transport, hello) = timeout(HANDSHAKE, async {
            let mut transport = Transport::open(endpoint.as_str())
                .await
                .map_err(|_| unavailable())?;
            let auth = encode(&json!({ "auth_token": credential.token() })).map_err(|_| {
                error(
                    ErrorCode::AuthenticationFailed,
                    "Invalid daemon credential.",
                )
            })?;
            let bytes = transport.exchange(&auth).await.map_err(|_| auth_failed())?;
            match serde_json::from_slice::<AuthReply>(&bytes) {
                Ok(reply) if reply.auth == "ok" => {}
                _ => return Err(auth_failed()),
            }
            let request = RequestEnvelope {
                namespace: NCB_NAMESPACE.into(),
                wire_major: NCB_WIRE_MAJOR,
                schema_revision: NCB_SCHEMA_REVISION,
                request_id: RequestId::new_v4(),
                deadline_ms: 5_000,
                operation: OperationName::Hello,
                payload: OperationPayload::Hello(HelloRequest {
                    min_wire_major,
                    max_wire_major,
                    min_schema_revision: NCB_SCHEMA_REVISION,
                    max_schema_revision: NCB_SCHEMA_REVISION,
                    client_name: "core-client".into(),
                    client_version: env!("CARGO_PKG_VERSION").into(),
                    requested_features: Vec::new(),
                }),
                extensions: None,
            };
            let data = request_data(&request).map_err(|failure| failure.error)?;
            let reply = transport
                .exchange(&data)
                .await
                .map_err(|e| transport_error(e.kind()))?;
            let hello: HelloResult = serde_json::from_value(
                response(&reply, &request.request_id)
                    .map_err(|_| protocol_mismatch())?
                    .result,
            )
            .map_err(|_| protocol_mismatch())?;
            if hello.selected_wire_major != NCB_WIRE_MAJOR
                || !(min_wire_major..=max_wire_major).contains(&hello.selected_wire_major)
                || hello.selected_schema_revision != NCB_SCHEMA_REVISION
            {
                return Err(protocol_mismatch());
            }
            Ok((transport, hello))
        })
        .await
        .map_err(|_| unavailable())??;
        Ok(Self {
            transport: Some(transport),
            hello,
        })
    }

    pub async fn plan(
        &mut self,
        snapshot: LaunchSnapshot,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::LaunchPlan(snapshot))
            .await
    }

    pub async fn launch(
        &mut self,
        req: SessionLaunchRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.launch_with_request_id(RequestId::new_v4(), req).await
    }

    /// Reuse the original ID and payload when retrying an uncertain launch.
    pub async fn launch_with_request_id(
        &mut self,
        request_id: RequestId,
        req: SessionLaunchRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_payload(request_id, OperationPayload::SessionLaunch(req))
            .await
    }

    pub async fn get_session(
        &mut self,
        session_id: SessionId,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::SessionGet(SessionRequest { session_id }))
            .await
    }

    pub async fn list_sessions(
        &mut self,
        profile_id: Option<ProfileId>,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::SessionList(SessionFilter { profile_id }))
            .await
    }

    pub async fn attach_session(
        &mut self,
        session_id: SessionId,
        mode: impl Into<String>,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::SessionAttach(SessionAttachRequest {
            session_id,
            mode: mode.into(),
        }))
        .await
    }

    pub async fn detach_session(
        &mut self,
        session_id: SessionId,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::SessionDetach(SessionRequest {
            session_id,
        }))
        .await
    }

    pub async fn stop_session(
        &mut self,
        session_id: SessionId,
        stop_policy: impl Into<String>,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::SessionStop(SessionStopRequest {
            session_id,
            stop_policy: stop_policy.into(),
        }))
        .await
    }

    pub async fn subscribe_events(
        &mut self,
        stream_id: impl Into<String>,
        after_sequence: Option<u64>,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::EventsSubscribe(EventsSubscribeRequest {
            stream_id: stream_id.into(),
            after_sequence,
        }))
        .await
    }

    pub async fn attach_automation(
        &mut self,
        req: AutomationAttachRequest,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        self.call_fresh(OperationPayload::AutomationAttach(req))
            .await
    }
}

fn auth_failed() -> CoreError {
    error(
        ErrorCode::AuthenticationFailed,
        "Daemon authentication failed.",
    )
}
