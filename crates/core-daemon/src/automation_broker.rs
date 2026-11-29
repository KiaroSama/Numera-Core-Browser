use crate::{error, journal::SessionRecord, journal_error};
use core_contracts::{AutomationAttachRequest, CoreError};
use core_domain::{EngineFamily, ErrorCode, SecretRef, SessionId, SessionLifecycle};
use engine_chromium::{AutomationAccessScope, AutomationAttachment, build_chromium_cdp_attachment};
use std::{collections::BTreeMap, fmt, net::TcpListener, sync::Mutex, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct AutomationBroker {
    entries: Mutex<BTreeMap<SessionId, Entry>>,
}

struct Entry {
    principal: String,
    reference: SecretRef,
    token: String,
    task: JoinHandle<()>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl fmt::Debug for AutomationBroker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AutomationBroker").finish_non_exhaustive()
    }
}

impl AutomationBroker {
    pub(crate) fn attach_session(
        &self,
        principal: &str,
        session: &SessionRecord,
        req: &AutomationAttachRequest,
        test_worker: bool,
    ) -> Result<AutomationAttachment, CoreError> {
        if session.lifecycle != SessionLifecycle::Running {
            return Err(error(
                ErrorCode::RecoveryRequired,
                "The session is not running.",
            ));
        }
        match req.protocol.as_str() {
            "cdp" if session.engine == EngineFamily::Chromium => {}
            "cdp" | "webdriver" => return Err(unsupported()),
            _ => return Err(invalid()),
        }
        let scope = match req.access_scope.as_str() {
            "session_control" => AutomationAccessScope::SessionControl,
            "observe_only" => AutomationAccessScope::ObserveOnly,
            _ => return Err(invalid()),
        };
        if req.client_version.trim() != req.client_version
            || !(1..=64).contains(&req.client_version.chars().count())
            || req.client_version.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        if !test_worker {
            return Err(unsupported());
        }
        let body = serde_json::to_vec(&serde_json::json!({
            "protocol": "cdp",
            "session_id": session.id,
            "access_scope": scope,
            "runtime": "controlled_test_worker",
        }))
        .map_err(|_| journal_error())?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| unsupported())?;
        let listener =
            TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| unavailable())?;
        listener.set_nonblocking(true).map_err(|_| unavailable())?;
        let port = listener.local_addr().map_err(|_| unavailable())?.port();
        let listener = tokio::net::TcpListener::from_std(listener).map_err(|_| unavailable())?;
        let reference = SecretRef::parse(format!(
            "numera-attachment:{}:{}",
            session.id,
            Uuid::new_v4()
        ))
        .map_err(|_| journal_error())?;
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let mut attachment =
            build_chromium_cdp_attachment(port, &session.id, scope, reference.clone())?;
        attachment.fidelity_note = "Controlled test worker: validates authenticated discovery only. WebSocket and CDP commands are unavailable.".into();
        let mut entries = self.entries.lock().map_err(|_| journal_error())?;
        let header_token = token.clone();
        let task = runtime.spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = timeout(
                    Duration::from_secs(2),
                    serve(&mut stream, &header_token, &body),
                )
                .await;
            }
        });
        entries.insert(
            session.id.clone(),
            Entry {
                principal: principal.into(),
                reference,
                token,
                task,
            },
        );
        Ok(attachment)
    }

    pub(crate) fn revoke(&self, session: &SessionId) -> Result<(), CoreError> {
        self.entries
            .lock()
            .map_err(|_| journal_error())?
            .remove(session);
        Ok(())
    }

    pub(crate) fn token_for_ref(
        &self,
        principal: &str,
        session: &SessionId,
        reference: &SecretRef,
    ) -> Option<String> {
        let entries = self.entries.lock().ok()?;
        let entry = entries.get(session)?;
        (entry.principal == principal && &entry.reference == reference && !entry.task.is_finished())
            .then(|| entry.token.clone())
    }
}

async fn serve(stream: &mut TcpStream, token: &str, body: &[u8]) -> std::io::Result<()> {
    const MAX_HEADERS: usize = 4096;
    let mut header = Vec::new();
    let mut chunk = [0; 512];
    while !header.windows(4).any(|w| w == b"\r\n\r\n") {
        let count = stream.read(&mut chunk).await?;
        if count == 0 || header.len() + count > MAX_HEADERS {
            return Ok(());
        }
        header.extend_from_slice(&chunk[..count]);
    }
    let Some((headers, _)) = std::str::from_utf8(&header)
        .ok()
        .and_then(|s| s.split_once("\r\n\r\n"))
    else {
        return reply(stream, "400 Bad Request", b"").await;
    };
    let mut lines = headers.split("\r\n");
    let request = lines.next();
    let mut authorization = lines.filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("authorization")
            .then_some(value.trim())
    });
    let valid = authorization
        .next()
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|incoming| {
            incoming.len() == token.len()
                && incoming
                    .bytes()
                    .zip(token.bytes())
                    .fold(0, |acc, (a, b)| std::hint::black_box(acc | (a ^ b)))
                    == 0
        });
    if !valid || authorization.next().is_some() {
        return reply(stream, "401 Unauthorized", b"").await;
    }
    if request != Some("GET /json/version HTTP/1.1") {
        return reply(stream, "404 Not Found", b"").await;
    }
    reply(stream, "200 OK", body).await
}

async fn reply(stream: &mut TcpStream, status: &str, body: &[u8]) -> std::io::Result<()> {
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.shutdown().await
}

fn invalid() -> CoreError {
    error(
        ErrorCode::InvalidConfiguration,
        "Invalid automation attachment request.",
    )
}
fn unsupported() -> CoreError {
    error(
        ErrorCode::UnsupportedCapability,
        "The requested automation transport is unavailable for this runtime.",
    )
}
fn unavailable() -> CoreError {
    error(
        ErrorCode::InsufficientResources,
        "The local automation listener could not start.",
    )
}
