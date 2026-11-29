//! Authenticated local client for the NCB-2 daemon.
#![forbid(unsafe_code)]
#![allow(
    clippy::result_large_err,
    reason = "The public IPC API retains the correlated wire error envelope."
)]

mod transport;

#[cfg(not(windows))]
use std::path::Path;
use std::{env, fmt, time::Duration};

use core_contracts::{
    CoreError, ErrorEnvelope, HelloRequest, HelloResult, MAX_DEADLINE_MS, MAX_FRAME_BYTES,
    NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationName, OperationPayload,
    RequestEnvelope, SuccessEnvelope, decode_request,
};
use core_domain::{ErrorCode, RequestId, RetryHint};
use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;
use transport::{Transport, encode};

const HANDSHAKE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEndpoint(pub String);

impl LocalEndpoint {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self(endpoint.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn default_for_user() -> Self {
        #[cfg(windows)]
        return Self::new(r"\\.\pipe\numera-core-daemon-v2");
        #[cfg(not(windows))]
        {
            let runtime = env::var("XDG_RUNTIME_DIR")
                .ok()
                .filter(|dir| Path::new(dir).is_absolute() && !dir.starts_with("//"));
            Self::new(
                Path::new(runtime.as_deref().map_or("/tmp", |dir| dir))
                    .join("numera-core-daemon-v2.sock")
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    }

    pub fn from_env_or_default() -> Self {
        match env::var("NUMERA_CORE_ENDPOINT") {
            Ok(endpoint) if !endpoint.is_empty() => Self::new(endpoint),
            _ => Self::default_for_user(),
        }
    }
}

pub struct CredentialRef {
    bearer_token: String,
}

impl CredentialRef {
    pub fn new(bearer_token: String) -> Result<Self, CoreError> {
        if bearer_token.is_empty()
            || bearer_token.len() > MAX_FRAME_BYTES / 6
            || bearer_token
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(error(
                ErrorCode::AuthenticationFailed,
                "Invalid daemon credential.",
            ));
        }
        Ok(Self { bearer_token })
    }

    pub fn token(&self) -> &str {
        &self.bearer_token
    }
}

impl fmt::Debug for CredentialRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialRef([REDACTED])")
    }
}

pub struct CoreClient {
    transport: Option<Transport>,
    hello: HelloResult,
}

impl fmt::Debug for CoreClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreClient")
            .field("connected", &self.transport.is_some())
            .finish_non_exhaustive()
    }
}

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
                    min_wire_major: NCB_WIRE_MAJOR,
                    max_wire_major: NCB_WIRE_MAJOR,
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
                    .map_err(|failure| failure.error)?
                    .result,
            )
            .map_err(|_| protocol_mismatch())?;
            if hello.selected_wire_major != NCB_WIRE_MAJOR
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

    pub async fn call(
        &mut self,
        request: &RequestEnvelope,
    ) -> Result<SuccessEnvelope, ErrorEnvelope> {
        let data = request_data(request)?;
        let id = &request.request_id;
        let mut transport = self
            .transport
            .take()
            .ok_or_else(|| envelope(id, unavailable()))?;
        let deadline = Duration::from_millis(u64::from(request.deadline_ms.min(MAX_DEADLINE_MS)));
        let bytes = timeout(deadline, transport.exchange(&data))
            .await
            .map_err(|_| {
                envelope(
                    id,
                    error(ErrorCode::OutcomeUnknown, "Daemon response timed out."),
                )
            })?
            .map_err(|e| envelope(id, transport_error(e.kind())))?;
        let reply = response(&bytes, id);
        if !matches!(&reply, Err(failure) if failure.error.code == ErrorCode::ProtocolMismatch) {
            self.transport = Some(transport);
        }
        reply
    }

    pub fn hello_result(&self) -> &HelloResult {
        &self.hello
    }

    pub fn disconnect(self) {
        drop(self);
    }
}

pub fn call_blocking(
    endpoint: LocalEndpoint,
    credential: CredentialRef,
    request: &RequestEnvelope,
) -> Result<SuccessEnvelope, ErrorEnvelope> {
    let id = &request.request_id;
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(envelope(
            id,
            error(
                ErrorCode::InvalidConfiguration,
                "Use async IPC inside a Tokio runtime.",
            ),
        ));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| envelope(id, unavailable()))?;
    runtime.block_on(async {
        let mut client = CoreClient::connect(endpoint, credential)
            .await
            .map_err(|error| envelope(id, error))?;
        client.call(request).await
    })
}

fn request_data(request: &RequestEnvelope) -> Result<Vec<u8>, ErrorEnvelope> {
    let data = encode(request).map_err(|_| {
        envelope(
            &request.request_id,
            error(
                ErrorCode::InvalidConfiguration,
                "Invalid request frame or IPC size limit exceeded.",
            ),
        )
    })?;
    decode_request(&data[..data.len() - 1])?;
    Ok(data)
}

fn response(bytes: &[u8], id: &RequestId) -> Result<SuccessEnvelope, ErrorEnvelope> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Reply {
        Success(SuccessEnvelope),
        Failure(ErrorEnvelope),
    }
    match serde_json::from_slice(bytes) {
        Ok(Reply::Success(reply))
            if &reply.request_id == id
                && reply.namespace == NCB_NAMESPACE
                && reply.wire_major == NCB_WIRE_MAJOR =>
        {
            Ok(reply)
        }
        Ok(Reply::Failure(reply))
            if reply.request_id.as_ref() == Some(id)
                && reply.namespace == NCB_NAMESPACE
                && reply.wire_major == NCB_WIRE_MAJOR =>
        {
            Err(reply)
        }
        _ => Err(envelope(id, protocol_mismatch())),
    }
}

fn envelope(id: &RequestId, error: CoreError) -> ErrorEnvelope {
    ErrorEnvelope::new(Some(id.clone()), error)
}

fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

fn auth_failed() -> CoreError {
    error(
        ErrorCode::AuthenticationFailed,
        "Daemon authentication failed.",
    )
}

fn unavailable() -> CoreError {
    error(
        ErrorCode::UnsupportedCapability,
        "Local daemon connection unavailable.",
    )
}

fn protocol_mismatch() -> CoreError {
    error(
        ErrorCode::ProtocolMismatch,
        "Invalid or uncorrelated daemon response.",
    )
}

fn transport_error(kind: std::io::ErrorKind) -> CoreError {
    match kind {
        std::io::ErrorKind::InvalidData => protocol_mismatch(),
        _ => error(
            ErrorCode::OutcomeUnknown,
            "Daemon connection interrupted before a reply was verified.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_debug_redacts_and_rejects_control_chars() -> Result<(), CoreError> {
        let credential = CredentialRef::new("fixture-token".into())?;
        assert_eq!(format!("{credential:?}"), "CredentialRef([REDACTED])");
        assert!(CredentialRef::new("two tokens".into()).is_err());
        Ok(())
    }

    #[test]
    fn response_must_correlate() -> Result<(), Box<dyn std::error::Error>> {
        let id = RequestId::new_v4();
        let reply = json!({"kind": "response", "namespace": NCB_NAMESPACE,
            "wire_major": NCB_WIRE_MAJOR, "request_id": id, "status": "ok", "result": {}});
        let data = encode(&reply)?;
        assert!(response(&data, &id).is_ok());
        assert!(
            matches!(response(&data, &RequestId::new_v4()), Err(reply) if reply.error.code == ErrorCode::ProtocolMismatch)
        );
        Ok(())
    }

    #[test]
    fn frame_cap_includes_newline() -> std::io::Result<()> {
        assert_eq!(
            encode(&"a".repeat(MAX_FRAME_BYTES - 3))?.len(),
            MAX_FRAME_BYTES
        );
        assert!(encode(&"a".repeat(MAX_FRAME_BYTES - 2)).is_err());
        Ok(())
    }
}
