#![forbid(unsafe_code)]

use std::{net::SocketAddr, num::NonZeroU16, sync::Arc, time::Duration};

use core_contracts::{CoreError, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SessionId};
use rustls_pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, lookup_host},
    sync::oneshot,
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use zeroize::Zeroizing;

use crate::{
    core_error,
    credentials::{CredentialStore, ProtectedCredential},
    dns::plan_dns,
    policy::{ProxyHost, UnencryptedAuthPolicy, ValidatedProxySpec, validate_proxy_spec},
    tls::{ProxyTlsConfig, build_proxy_tls_config},
};

const HEADER_LIMIT: usize = 8192;
const HANDSHAKE: Duration = Duration::from_secs(5);
const MAX_TUNNELS: usize = 64;
type Attempt<T> = Result<T, ErrorCode>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportClassification {
    BrowserSessionProxy,
    SdkHttpDirect,
    ManagerScraperHttp,
}

pub const fn classify_transport(broker: bool, scraper: bool) -> TransportClassification {
    match (broker, scraper) {
        (true, _) => TransportClassification::BrowserSessionProxy,
        (false, true) => TransportClassification::ManagerScraperHttp,
        (false, false) => TransportClassification::SdkHttpDirect,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedNetwork {
    pub session_id: SessionId,
    pub relay_addr: Option<SocketAddr>,
    pub effective_dns_mode: ProxyDnsMode,
    pub bypass_entries: Vec<String>,
    pub transport_class: TransportClassification,
    pub limitations: Vec<String>,
    pub excluded_transports: Vec<String>,
}

#[derive(Debug)]
pub struct SessionRelay {
    prepared: PreparedNetwork,
    upstream: Arc<Upstream>,
    shutdown: Option<oneshot::Sender<()>>,
    listener: Option<JoinHandle<()>>,
}
impl SessionRelay {
    pub fn prepared(&self) -> &PreparedNetwork {
        &self.prepared
    }

    /// Starts a loopback RFC 1928 SOCKS5 `UDP ASSOCIATE` relay bound to this session's upstream.
    pub async fn start_udp_associate(&self) -> Result<crate::udp_relay::UdpRelay, CoreError> {
        crate::udp_relay::start_socks5_udp_associate(
            &self.upstream.spec,
            &self.upstream.principal,
            &self.upstream.session_id,
            &self.upstream.credentials,
        )
        .await
    }

    pub async fn shutdown(mut self) {
        if let Some(signal) = self.shutdown.take() {
            let _ = signal.send(());
        }
        if let Some(listener) = self.listener.as_mut() {
            let _ = listener.await;
        }
    }
}
impl Drop for SessionRelay {
    fn drop(&mut self) {
        if let Some(listener) = &self.listener {
            listener.abort();
        }
    }
}

struct Upstream {
    spec: ValidatedProxySpec,
    dns_mode: ProxyDnsMode,
    principal: String,
    session_id: SessionId,
    credentials: Arc<dyn CredentialStore>,
    tls: Option<ProxyTlsConfig>,
}

impl std::fmt::Debug for Upstream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upstream")
            .field("scheme", &self.spec.scheme)
            .field("host", &self.spec.host)
            .field("port", &self.spec.port)
            .field("dns_mode", &self.dns_mode)
            .field("principal", &self.principal)
            .field("session_id", &self.session_id)
            .field("has_credentials", &self.spec.secret_ref.is_some())
            .field("tls", &self.tls.is_some())
            .finish()
    }
}

/// Strips proxy-identifying request headers before forwarding over an upstream HTTP proxy.
pub fn sanitize_proxy_request_headers(raw_header: &str) -> String {
    let mut lines = raw_header.split("\r\n");
    let Some(request_line) = lines.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(raw_header.len());
    out.push_str(request_line);
    out.push_str("\r\n");
    for line in lines {
        if line.is_empty() {
            break;
        }
        let drop_header = line.split_once(':').is_some_and(|(name, _)| {
            let trimmed = name.trim();
            trimmed.eq_ignore_ascii_case("proxy-connection")
                || trimmed.eq_ignore_ascii_case("proxy-authorization")
                || trimmed.eq_ignore_ascii_case("x-forwarded-for")
                || trimmed.eq_ignore_ascii_case("via")
                || trimmed.eq_ignore_ascii_case("forwarded")
        });
        if !drop_header {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("\r\n");
    out
}

pub async fn prepare_network(
    spec: &ProxySpec,
    auth_policy: UnencryptedAuthPolicy,
    principal: &str,
    session_id: SessionId,
    credentials: Arc<dyn CredentialStore>,
    extra_roots: Option<Vec<CertificateDer<'static>>>,
) -> Result<SessionRelay, CoreError> {
    let spec = validate_proxy_spec(spec, auth_policy)?;
    let dns_mode = plan_dns(&spec)?.effective_mode;
    let tls = if spec.scheme == ProxyScheme::Https {
        Some(build_proxy_tls_config(&spec.host, extra_roots.as_deref())?)
    } else {
        None
    };
    if let Some(secret) = &spec.secret_ref {
        credentials.resolve(principal, &session_id, secret)?;
    }
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| core_error(ErrorCode::ProxyFailed, "Could not bind the session relay."))?;
    let addr = listener.local_addr().map_err(|_| {
        core_error(
            ErrorCode::ProxyFailed,
            "Could not read the session relay address.",
        )
    })?;
    let prepared = PreparedNetwork {
        session_id: session_id.clone(),
        relay_addr: Some(addr),
        effective_dns_mode: dns_mode,
        bypass_entries: spec.bypass_entries.clone(),
        transport_class: classify_transport(true, false),
        limitations: spec.limitations.clone(),
        excluded_transports: [
            "webrtc_udp_unproxied",
            "quic_udp_unproxied",
            "sdk_http_separate",
            "manager_scraper_http_separate",
        ]
        .map(String::from)
        .to_vec(),
    };
    let upstream = Arc::new(Upstream {
        spec,
        dns_mode,
        principal: principal.into(),
        session_id,
        credentials,
        tls,
    });
    let (signal, stop) = oneshot::channel();
    let listener_task = tokio::spawn(accept(listener, Arc::clone(&upstream), stop));
    Ok(SessionRelay {
        prepared,
        upstream,
        shutdown: Some(signal),
        listener: Some(listener_task),
    })
}
async fn accept(listener: TcpListener, upstream: Arc<Upstream>, mut stop: oneshot::Receiver<()>) {
    let mut tunnels = JoinSet::new();
    loop {
        tokio::select! {
            _ = &mut stop => break,
            _ = tunnels.join_next(), if !tunnels.is_empty() => {},
            accepted = listener.accept(), if tunnels.len() < MAX_TUNNELS => {
                let Ok((stream, _)) = accepted else { break };
                tunnels.spawn(serve(stream, Arc::clone(&upstream)));
            }
        }
    }
    drop(listener);
    tunnels.shutdown().await;
}

trait Tunnel: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Tunnel for T {}
async fn serve(mut client: TcpStream, upstream: Arc<Upstream>) {
    let result = async {
        let header = timeout(HANDSHAKE, read_header(&mut client))
            .await
            .map_err(failed)??;
        let (host, port) = parse_connect(&header)?;
        open_tunnel(&upstream, &host, port).await
    }
    .await;
    let (mut peer, success) = match result {
        Ok(peer) => (
            peer,
            if upstream.tls.is_some() {
                "HTTP/1.1 200 Connection Established\r\nX-Numera-Tls-Verified: true\r\n\r\n"
            } else {
                "HTTP/1.1 200 Connection Established\r\n\r\n"
            },
        ),
        Err(code) => {
            let (status, label, tls) = match code {
                ErrorCode::AuthenticationFailed => (
                    "407 Proxy Authentication Required",
                    "authentication_failed",
                    "",
                ),
                ErrorCode::TlsValidationFailed => (
                    "502 Bad Gateway",
                    "tls_validation_failed",
                    "X-Numera-Tls-Verified: false\r\n",
                ),
                _ => ("502 Bad Gateway", "proxy_failed", ""),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nX-Numera-Error: {label}\r\n{tls}Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = timeout(HANDSHAKE, client.write_all(response.as_bytes())).await;
            return;
        }
    };
    if matches!(
        timeout(HANDSHAKE, client.write_all(success.as_bytes())).await,
        Ok(Ok(()))
    ) {
        let _ = tokio::io::copy_bidirectional(&mut client, &mut peer).await;
    }
}
fn failed<T>(_: T) -> ErrorCode {
    ErrorCode::ProxyFailed
}
async fn read_header(stream: &mut (impl AsyncRead + Unpin)) -> Attempt<String> {
    let mut bytes = Vec::new();
    // Do not read beyond the header; tunneled bytes may follow it immediately.
    while bytes.len() < HEADER_LIMIT {
        bytes.push(stream.read_u8().await.map_err(failed)?);
        if bytes.ends_with(b"\r\n\r\n") {
            return String::from_utf8(bytes).map_err(failed);
        }
    }
    Err(ErrorCode::ProxyFailed)
}
fn parse_connect(header: &str) -> Attempt<(ProxyHost, NonZeroU16)> {
    let line = header.split("\r\n").next().ok_or(ErrorCode::ProxyFailed)?;
    let authority = line
        .strip_prefix("CONNECT ")
        .and_then(|s| s.strip_suffix(" HTTP/1.1"))
        .ok_or(ErrorCode::ProxyFailed)?;
    let (host, port) = authority.rsplit_once(':').ok_or(ErrorCode::ProxyFailed)?;
    let host = if let Some(inner) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        ProxyHost::Ipv6(inner.parse().map_err(failed)?)
    } else {
        if host.contains(':') {
            return Err(ErrorCode::ProxyFailed);
        }
        ProxyHost::parse(host).map_err(failed)?
    };
    if !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErrorCode::ProxyFailed);
    }
    Ok((host, port.parse().map_err(failed)?))
}
async fn open_tunnel(
    up: &Upstream,
    host: &ProxyHost,
    port: NonZeroU16,
) -> Attempt<Box<dyn Tunnel>> {
    let credential = up
        .spec
        .secret_ref
        .as_ref()
        .map(|secret| {
            up.credentials
                .resolve(&up.principal, &up.session_id, secret)
                .map_err(|_| ErrorCode::AuthenticationFailed)
        })
        .transpose()?;
    let tcp = timeout(
        HANDSHAKE,
        TcpStream::connect((up.spec.host.connect_host().as_str(), up.spec.port.get())),
    )
    .await
    .map_err(failed)?
    .map_err(failed)?;
    let auth = credential.as_ref();
    if let Some(tls) = &up.tls {
        let mut stream = timeout(
            HANDSHAKE,
            tls.connector().connect(tls.server_name.clone(), tcp),
        )
        .await
        .map_err(|_| ErrorCode::TlsValidationFailed)?
        .map_err(|_| ErrorCode::TlsValidationFailed)?;
        timeout(HANDSHAKE, http_connect(&mut stream, host, port, auth))
            .await
            .map_err(failed)??;
        return Ok(Box::new(stream));
    }
    let mut stream = tcp;
    match up.spec.scheme {
        ProxyScheme::Http => timeout(HANDSHAKE, http_connect(&mut stream, host, port, auth))
            .await
            .map_err(failed)??,
        ProxyScheme::Socks5 | ProxyScheme::Socks5h => timeout(
            HANDSHAKE,
            socks_connect(&mut stream, host, port, up.dns_mode, auth),
        )
        .await
        .map_err(failed)??,
        ProxyScheme::Https => return Err(ErrorCode::TlsValidationFailed),
    }
    Ok(Box::new(stream))
}
async fn http_connect(
    stream: &mut impl Tunnel,
    host: &ProxyHost,
    port: NonZeroU16,
    auth: Option<&ProtectedCredential>,
) -> Attempt<()> {
    let target = host.authority(port);
    let header = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    stream.write_all(header.as_bytes()).await.map_err(failed)?;
    if let Some(auth) = auth {
        stream
            .write_all(b"Proxy-Authorization: ")
            .await
            .map_err(failed)?;
        stream
            .write_all(auth.basic_auth_header().as_bytes())
            .await
            .map_err(failed)?;
        stream.write_all(b"\r\n").await.map_err(failed)?;
    }
    stream.write_all(b"\r\n").await.map_err(failed)?;
    stream.flush().await.map_err(failed)?;
    match status(&read_header(stream).await?) {
        Some("200") => Ok(()),
        Some("407") => Err(ErrorCode::AuthenticationFailed),
        _ => Err(ErrorCode::ProxyFailed),
    }
}
fn status(header: &str) -> Option<&str> {
    let mut parts = header.split("\r\n").next()?.split(' ');
    if !matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
        return None;
    }
    parts.next()
}
pub(crate) async fn socks_handshake(
    stream: &mut TcpStream,
    auth: Option<&ProtectedCredential>,
) -> Attempt<()> {
    let method = if auth.is_some() { 2 } else { 0 };
    stream.write_all(&[5, 1, method]).await.map_err(failed)?;
    let mut reply = [0; 2];
    stream.read_exact(&mut reply).await.map_err(failed)?;
    if reply != [5, method] {
        return Err(if auth.is_some() {
            ErrorCode::AuthenticationFailed
        } else {
            ErrorCode::ProxyFailed
        });
    }
    if let Some(auth) = auth {
        let (u, p) = (auth.username().as_bytes(), auth.password().as_bytes());
        let mut message = Zeroizing::new(Vec::with_capacity(3 + u.len() + p.len()));
        message.extend_from_slice(&[1, u8::try_from(u.len()).map_err(failed)?]);
        message.extend_from_slice(u);
        message.push(u8::try_from(p.len()).map_err(failed)?);
        message.extend_from_slice(p);
        stream.write_all(&message).await.map_err(failed)?;
        stream.read_exact(&mut reply).await.map_err(failed)?;
        if reply != [1, 0] {
            return Err(ErrorCode::AuthenticationFailed);
        }
    }
    Ok(())
}

async fn socks_connect(
    stream: &mut TcpStream,
    host: &ProxyHost,
    port: NonZeroU16,
    dns: ProxyDnsMode,
    auth: Option<&ProtectedCredential>,
) -> Attempt<()> {
    socks_handshake(stream, auth).await?;
    let mut request = vec![5, 1, 0];
    let resolved;
    let host = if let ProxyHost::Domain(name) = host
        && dns == ProxyDnsMode::Local
    {
        let addr = lookup_host((name.as_str(), port.get()))
            .await
            .map_err(failed)?
            .next()
            .ok_or(ErrorCode::ProxyFailed)?;
        resolved = match addr {
            SocketAddr::V4(addr) => ProxyHost::Ipv4(*addr.ip()),
            SocketAddr::V6(addr) => ProxyHost::Ipv6(*addr.ip()),
        };
        &resolved
    } else {
        host
    };
    match host {
        ProxyHost::Domain(name) => {
            request.extend_from_slice(&[3, u8::try_from(name.len()).map_err(failed)?]);
            request.extend_from_slice(name.as_bytes());
        }
        ProxyHost::Ipv4(ip) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        ProxyHost::Ipv6(ip) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
    }
    request.extend_from_slice(&port.get().to_be_bytes());
    stream.write_all(&request).await.map_err(failed)?;
    let mut reply = [0; 4];
    stream.read_exact(&mut reply).await.map_err(failed)?;
    let rest = match reply {
        [5, 0, 0, 1] => 4,
        [5, 0, 0, 3] => usize::from(stream.read_u8().await.map_err(failed)?),
        [5, 0, 0, 4] => 16,
        _ => return Err(ErrorCode::ProxyFailed),
    };
    if rest == 0 {
        return Err(ErrorCode::ProxyFailed);
    }
    stream
        .read_exact(&mut [0; 257][..rest + 2])
        .await
        .map_err(failed)?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTest {
    pub target_host: String,
    pub target_port: NonZeroU16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteEvidence {
    pub routed_via_proxy: bool,
    pub direct_fallback_attempted: bool,
    pub tls_verified: Option<bool>,
    pub dns_mode_used: ProxyDnsMode,
    pub error_code: Option<ErrorCode>,
    pub excluded_transports: Vec<String>,
}

pub async fn verify_route(relay: &SessionRelay, test: &RouteTest) -> RouteEvidence {
    let prepared = relay.prepared();
    let mut evidence = RouteEvidence {
        routed_via_proxy: false,
        direct_fallback_attempted: false,
        tls_verified: None,
        dns_mode_used: prepared.effective_dns_mode,
        error_code: Some(ErrorCode::ProxyFailed),
        excluded_transports: prepared.excluded_transports.clone(),
    };
    let check = async {
        let addr = prepared.relay_addr.ok_or(ErrorCode::ProxyFailed)?;
        let host = ProxyHost::parse(&test.target_host).map_err(failed)?;
        let authority = host.authority(test.target_port);
        let mut client = TcpStream::connect(addr).await.map_err(failed)?;
        client
            .write_all(
                format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes(),
            )
            .await
            .map_err(failed)?;
        read_header(&mut client).await
    };
    if let Ok(Ok(header)) = timeout(HANDSHAKE, check).await {
        let has = |line: &str| header.split("\r\n").any(|field| field == line);
        if status(&header) == Some("200") {
            evidence.routed_via_proxy = true;
            evidence.error_code = None;
            if has("X-Numera-Tls-Verified: true") {
                evidence.tls_verified = Some(true);
            }
        } else if has("X-Numera-Error: tls_validation_failed") {
            evidence.error_code = Some(ErrorCode::TlsValidationFailed);
            if has("X-Numera-Tls-Verified: false") {
                evidence.tls_verified = Some(false);
            }
        } else if status(&header) == Some("407") && has("X-Numera-Error: authentication_failed") {
            evidence.error_code = Some(ErrorCode::AuthenticationFailed);
        }
    }
    evidence
}

#[cfg(test)]
mod tests {
    use super::sanitize_proxy_request_headers;

    #[test]
    fn sanitize_strips_proxy_leak_headers_and_preserves_target_headers() {
        let raw = "GET / HTTP/1.1\r\nHost: example.com\r\nProxy-Connection: keep-alive\r\nProxy-Authorization: Basic secret\r\nX-Forwarded-For: 10.0.0.1\r\nVia: 1.1 proxy\r\nForwarded: for=10.0.0.1\r\nUser-Agent: Test/1.0\r\n\r\n";
        let out = sanitize_proxy_request_headers(raw);
        assert!(out.starts_with("GET / HTTP/1.1\r\n"));
        assert!(out.contains("Host: example.com\r\n"));
        assert!(out.contains("User-Agent: Test/1.0\r\n"));
        assert!(!out.contains("Proxy-Connection"));
        assert!(!out.contains("Proxy-Authorization"));
        assert!(!out.contains("X-Forwarded-For"));
        assert!(!out.contains("Via:"));
        assert!(!out.contains("Forwarded:"));
        assert!(out.ends_with("\r\n\r\n"));
    }
}
