use crate::{error, service::DaemonService};
use core_contracts::{
    ErrorEnvelope, MAX_FRAME_BYTES, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR,
    OperationName, ResponseKind, SuccessEnvelope, SuccessStatus, decode_request,
};
use core_domain::ErrorCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, io, sync::Arc, time::Duration};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalRole {
    Admin,
    SessionClient,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrincipalEntry {
    pub principal: String,
    pub role: PrincipalRole,
}

#[derive(Clone)]
pub struct Authentication {
    entries: Arc<[(PrincipalEntry, [u8; 32])]>,
}

impl fmt::Debug for Authentication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authentication").finish_non_exhaustive()
    }
}

impl Authentication {
    pub fn new(principal: &str, token: &str) -> io::Result<Self> {
        Self::with_principals(&[(principal, token, PrincipalRole::Admin)])
    }

    pub fn with_principals(entries: &[(&str, &str, PrincipalRole)]) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid local principal table.",
            )
        };
        if entries.is_empty() {
            return Err(invalid());
        }
        let mut principals = std::collections::BTreeSet::new();
        let mut digests = std::collections::BTreeSet::new();
        let mut validated = Vec::with_capacity(entries.len());
        for &(principal, token, role) in entries {
            let parsed = core_profiles::Principal::parse(principal).map_err(|_| invalid())?;
            if parsed.0 != principal
                || !principals.insert(principal)
                || !(32..=256).contains(&token.len())
                || !token.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(invalid());
            }
            let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
            if !digests.insert(digest) {
                return Err(invalid());
            }
            validated.push((
                PrincipalEntry {
                    principal: parsed.0,
                    role,
                },
                digest,
            ));
        }
        Ok(Self {
            entries: validated.into(),
        })
    }

    fn verify(&self, token: &str) -> Option<PrincipalEntry> {
        let digest = Sha256::digest(token.as_bytes());
        let matched =
            self.entries
                .iter()
                .enumerate()
                .fold(usize::MAX, |selected, (index, (_, stored))| {
                    let difference = stored
                        .iter()
                        .zip(&digest)
                        .fold(0, |acc, (a, b)| std::hint::black_box(acc | (a ^ b)));
                    let mask = 0usize.wrapping_sub(usize::from(difference == 0));
                    (selected & !mask) | (index & mask)
                });
        self.entries.get(matched).map(|(entry, _)| entry.clone())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthRequest {
    auth_token: String,
}

pub async fn serve(
    endpoint: &str,
    authentication: Authentication,
    service: Arc<DaemonService>,
) -> io::Result<()> {
    let permits = Arc::new(tokio::sync::Semaphore::new(32));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
        let path = std::path::Path::new(endpoint);
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "An absolute socket path is required.",
            ));
        }
        let listener = tokio::net::UnixListener::bind(path)?;
        let initial = std::fs::symlink_metadata(path)?;
        if !initial.file_type().is_socket() {
            return Err(io::Error::other("Socket path changed before setup."));
        }
        let _cleanup = SocketCleanup {
            path: path.to_owned(),
            device: initial.dev(),
            inode: initial.ino(),
        };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        loop {
            let permit = permits
                .clone()
                .acquire_owned()
                .await
                .map_err(io::Error::other)?;
            let (stream, _) = listener.accept().await?;
            let auth = authentication.clone();
            let svc = service.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _ = connection(stream, auth, svc).await;
            });
        }
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        if !endpoint.starts_with(r"\\.\pipe\") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "A local named pipe is required.",
            ));
        }
        let mut pending = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(endpoint)?;
        loop {
            let permit = permits
                .clone()
                .acquire_owned()
                .await
                .map_err(io::Error::other)?;
            pending.connect().await?;
            let next = ServerOptions::new()
                .reject_remote_clients(true)
                .create(endpoint)?;
            let stream = std::mem::replace(&mut pending, next);
            let auth = authentication.clone();
            let svc = service.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _ = connection(stream, auth, svc).await;
            });
        }
    }
}

#[cfg(unix)]
struct SocketCleanup {
    path: std::path::PathBuf,
    device: u64,
    inode: u64,
}
#[cfg(unix)]
impl Drop for SocketCleanup {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        if std::fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.dev() == self.device && m.ino() == self.inode)
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

async fn connection<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    auth: Authentication,
    service: Arc<DaemonService>,
) -> io::Result<()> {
    let mut buf = BufReader::new(stream);
    let entry = match tokio::time::timeout(Duration::from_secs(5), read_frame(&mut buf, 1024)).await
    {
        Ok(Ok(Some(frame))) => serde_json::from_slice::<AuthRequest>(&frame)
            .ok()
            .and_then(|a| auth.verify(&a.auth_token)),
        _ => None,
    };
    let Some(entry) = entry else {
        return send(
            &mut buf,
            &ErrorEnvelope::new(
                None,
                error(
                    ErrorCode::AuthenticationFailed,
                    "Local authentication failed.",
                ),
            ),
        )
        .await;
    };
    buf.write_all(b"{\"auth\":\"ok\"}\n").await?;
    let mut negotiated = false;
    loop {
        let frame = match read_frame(&mut buf, MAX_FRAME_BYTES).await {
            Ok(Some(frame)) => frame,
            Ok(None) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                return send(
                    &mut buf,
                    &ErrorEnvelope::new(
                        None,
                        error(
                            ErrorCode::InvalidConfiguration,
                            "The IPC frame was rejected.",
                        ),
                    ),
                )
                .await;
            }
            Err(err) => return Err(err),
        };
        let request = match decode_request(&frame) {
            Ok(request) => request,
            Err(err) => {
                send(&mut buf, &err).await?;
                continue;
            }
        };
        let id = request.request_id.clone();
        let hello = request.operation == OperationName::Hello;
        let result = if !hello && (!negotiated || request.schema_revision != NCB_SCHEMA_REVISION) {
            Err(error(
                ErrorCode::ProtocolMismatch,
                "Negotiate the schema before calling this operation.",
            ))
        } else {
            let svc = service.clone();
            let entry = entry.clone();
            tokio::task::spawn_blocking(move || {
                svc.dispatch_with_role(&entry.principal, entry.role, request)
            })
            .await
            .map_err(io::Error::other)?
        };
        match result {
            Ok(result) => {
                negotiated |= hello;
                let reply = SuccessEnvelope {
                    kind: ResponseKind::Response,
                    namespace: NCB_NAMESPACE.into(),
                    wire_major: NCB_WIRE_MAJOR,
                    request_id: id.clone(),
                    status: SuccessStatus::Ok,
                    result,
                };
                match send(&mut buf, &reply).await {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                        send(
                            &mut buf,
                            &ErrorEnvelope::new(
                                Some(id),
                                error(
                                    ErrorCode::InsufficientResources,
                                    "The response exceeds the frame limit.",
                                ),
                            ),
                        )
                        .await?
                    }
                    Err(err) => return Err(err),
                }
            }
            Err(err) => send(&mut buf, &ErrorEnvelope::new(Some(id), err)).await?,
        }
    }
}

async fn read_frame(
    input: &mut (impl AsyncBufRead + Unpin),
    cap: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut result = Vec::new();
    loop {
        let available = input.fill_buf().await?;
        if available.is_empty() {
            return if result.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete frame.",
                ))
            };
        }
        let newline = available.iter().position(|b| *b == b'\n');
        let count = newline.map_or(available.len(), |offset| offset + 1);
        if result.len() + count > cap {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Frame exceeds the limit.",
            ));
        }
        result.extend_from_slice(&available[..count]);
        input.consume(count);
        if newline.is_some() {
            return Ok(Some(result));
        }
    }
}

async fn send<S: AsyncWrite + Unpin>(stream: &mut S, message: &impl Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(message).map_err(io::Error::other)?;
    if bytes.len() >= MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Frame exceeds the limit.",
        ));
    }
    bytes.push(b'\n');
    stream.write_all(&bytes).await
}
