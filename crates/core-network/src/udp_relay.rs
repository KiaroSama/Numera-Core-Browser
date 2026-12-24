//! Loopback RFC 1928 SOCKS5 `UDP ASSOCIATE` relay with strict datagram framing.
#![forbid(unsafe_code)]

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    num::NonZeroU16,
    sync::Arc,
    time::Duration,
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, ProxyScheme, SessionId};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket, lookup_host},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};

use crate::{
    core_error,
    credentials::{CredentialStore, ProtectedCredential},
    policy::{ProxyHost, ValidatedProxySpec},
    relay::socks_handshake,
};

/// Maximum IPv4 UDP datagram payload size.
pub const MAX_UDP_DATAGRAM_BYTES: usize = 65_507;
/// Maximum RFC 1928 domain address length in bytes.
pub const MAX_DOMAIN_LEN: usize = 255;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const ATYP_IPV4: u8 = 0x01;
const ATYP_DOMAIN: u8 = 0x03;
const ATYP_IPV6: u8 = 0x04;
const CMD_UDP_ASSOCIATE: u8 = 0x03;

/// Parsed RFC 1928 UDP request/response datagram with `RSV=0x0000` and `FRAG=0x00`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Socks5UdpDatagram {
    pub host: ProxyHost,
    pub port: NonZeroU16,
    pub payload: Vec<u8>,
}

/// Ensures a socket address belongs to the local loopback interface.
pub fn ensure_loopback(addr: SocketAddr) -> Result<(), CoreError> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(core_error(
            ErrorCode::ProxyFailed,
            "UDP relay accepts loopback clients only.",
        ))
    }
}

/// Encodes an unfragmented RFC 1928 SOCKS5 UDP datagram with strict size bounds.
pub fn encode_udp_datagram(datagram: &Socks5UdpDatagram) -> Result<Vec<u8>, CoreError> {
    let addr_len = match &datagram.host {
        ProxyHost::Ipv4(_) => 1 + 4,
        ProxyHost::Domain(name) => {
            if name.is_empty() || name.len() > MAX_DOMAIN_LEN || !name.is_ascii() {
                return Err(core_error(
                    ErrorCode::ProxyFailed,
                    "Invalid SOCKS5 UDP domain target.",
                ));
            }
            1 + 1 + name.len()
        }
        ProxyHost::Ipv6(_) => 1 + 16,
    };
    let total = 3usize
        .saturating_add(addr_len)
        .saturating_add(2)
        .saturating_add(datagram.payload.len());
    if total > MAX_UDP_DATAGRAM_BYTES {
        return Err(core_error(
            ErrorCode::ProxyFailed,
            "SOCKS5 UDP datagram exceeds size bound.",
        ));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&[0x00, 0x00, 0x00]); // RSV = 0x0000, FRAG = 0x00
    match &datagram.host {
        ProxyHost::Ipv4(ip) => {
            out.push(ATYP_IPV4);
            out.extend_from_slice(&ip.octets());
        }
        ProxyHost::Domain(name) => {
            let len = u8::try_from(name.len())
                .map_err(|_| core_error(ErrorCode::ProxyFailed, "Domain length overflow."))?;
            out.push(ATYP_DOMAIN);
            out.push(len);
            out.extend_from_slice(name.as_bytes());
        }
        ProxyHost::Ipv6(ip) => {
            out.push(ATYP_IPV6);
            out.extend_from_slice(&ip.octets());
        }
    }
    out.extend_from_slice(&datagram.port.get().to_be_bytes());
    out.extend_from_slice(&datagram.payload);
    Ok(out)
}

/// Decodes and validates an unfragmented RFC 1928 SOCKS5 UDP datagram.
pub fn decode_udp_datagram(frame: &[u8]) -> Result<Socks5UdpDatagram, CoreError> {
    let bad = || core_error(ErrorCode::ProxyFailed, "Malformed SOCKS5 UDP datagram.");
    if frame.len() < 4 || frame.len() > MAX_UDP_DATAGRAM_BYTES {
        return Err(bad());
    }
    if frame[0] != 0x00 || frame[1] != 0x00 {
        return Err(bad());
    }
    if frame[2] != 0x00 {
        return Err(core_error(
            ErrorCode::ProxyFailed,
            "Fragmented SOCKS5 UDP datagrams are rejected.",
        ));
    }
    let (host, port_offset) = match frame[3] {
        ATYP_IPV4 => {
            let bytes = frame.get(4..8).ok_or_else(bad)?;
            let octets: [u8; 4] = bytes.try_into().map_err(|_| bad())?;
            (ProxyHost::Ipv4(Ipv4Addr::from(octets)), 8)
        }
        ATYP_DOMAIN => {
            let len = usize::from(*frame.get(4).ok_or_else(bad)?);
            if len == 0 || len > MAX_DOMAIN_LEN {
                return Err(bad());
            }
            let end = 5usize.checked_add(len).ok_or_else(bad)?;
            let raw = frame.get(5..end).ok_or_else(bad)?;
            let text = std::str::from_utf8(raw).map_err(|_| bad())?;
            let host = ProxyHost::parse(text).map_err(|_| bad())?;
            (host, end)
        }
        ATYP_IPV6 => {
            let bytes = frame.get(4..20).ok_or_else(bad)?;
            let octets: [u8; 16] = bytes.try_into().map_err(|_| bad())?;
            (ProxyHost::Ipv6(Ipv6Addr::from(octets)), 20)
        }
        _ => return Err(bad()),
    };
    let port_end = port_offset.checked_add(2).ok_or_else(bad)?;
    let port_bytes = frame.get(port_offset..port_end).ok_or_else(bad)?;
    let port =
        NonZeroU16::new(u16::from_be_bytes([port_bytes[0], port_bytes[1]])).ok_or_else(bad)?;
    let payload = frame.get(port_end..).ok_or_else(bad)?.to_vec();
    Ok(Socks5UdpDatagram {
        host,
        port,
        payload,
    })
}

/// Active loopback UDP relay backed by an authenticated SOCKS5 `UDP ASSOCIATE` session.
#[derive(Debug)]
pub struct UdpRelay {
    local_addr: SocketAddr,
    upstream_relay_addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl UdpRelay {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn upstream_relay_addr(&self) -> SocketAddr {
        self.upstream_relay_addr
    }

    pub async fn shutdown(mut self) {
        if let Some(signal) = self.shutdown.take() {
            let _ = signal.send(());
        }
        if let Some(task) = self.task.as_mut() {
            let _ = task.await;
        }
    }
}

impl Drop for UdpRelay {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// Opens a loopback SOCKS5 `UDP ASSOCIATE` relay for an already-validated proxy spec.
pub async fn start_socks5_udp_associate(
    spec: &ValidatedProxySpec,
    principal: &str,
    session_id: &SessionId,
    credentials: &Arc<dyn CredentialStore>,
) -> Result<UdpRelay, CoreError> {
    if !matches!(spec.scheme, ProxyScheme::Socks5 | ProxyScheme::Socks5h) {
        return Err(core_error(
            ErrorCode::UnsupportedCapability,
            "UDP ASSOCIATE requires a SOCKS5 or SOCKS5h proxy.",
        ));
    }
    let credential = spec
        .secret_ref
        .as_ref()
        .map(|secret| {
            credentials
                .resolve(principal, session_id, secret)
                .map_err(|_| {
                    core_error(
                        ErrorCode::AuthenticationFailed,
                        "Proxy credential resolution failed.",
                    )
                })
        })
        .transpose()?;
    start_with_credential(spec, credential.as_ref()).await
}

async fn start_with_credential(
    spec: &ValidatedProxySpec,
    auth: Option<&ProtectedCredential>,
) -> Result<UdpRelay, CoreError> {
    let fail = || core_error(ErrorCode::ProxyFailed, "SOCKS5 UDP ASSOCIATE failed.");
    let mut control = timeout(
        HANDSHAKE_TIMEOUT,
        TcpStream::connect((spec.host.connect_host().as_str(), spec.port.get())),
    )
    .await
    .map_err(|_| fail())?
    .map_err(|_| fail())?;
    let peer_ip = control.peer_addr().map_err(|_| fail())?.ip();

    timeout(HANDSHAKE_TIMEOUT, socks_handshake(&mut control, auth))
        .await
        .map_err(|_| fail())?
        .map_err(|code| match code {
            ErrorCode::AuthenticationFailed => core_error(
                ErrorCode::AuthenticationFailed,
                "SOCKS5 proxy authentication failed.",
            ),
            _ => fail(),
        })?;

    let upstream_relay_addr = timeout(
        HANDSHAKE_TIMEOUT,
        request_udp_associate(&mut control, peer_ip),
    )
    .await
    .map_err(|_| fail())??;

    let local_udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| fail())?;
    let local_addr = local_udp.local_addr().map_err(|_| fail())?;
    let bind_ip: IpAddr = match upstream_relay_addr.ip() {
        IpAddr::V4(ip) if ip.is_loopback() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_loopback() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let upstream_udp = UdpSocket::bind((bind_ip, 0)).await.map_err(|_| fail())?;

    let (shutdown, stop) = oneshot::channel();
    let task = tokio::spawn(forward_loop(
        control,
        local_udp,
        upstream_udp,
        upstream_relay_addr,
        stop,
    ));
    Ok(UdpRelay {
        local_addr,
        upstream_relay_addr,
        shutdown: Some(shutdown),
        task: Some(task),
    })
}

async fn request_udp_associate(
    control: &mut TcpStream,
    peer_ip: IpAddr,
) -> Result<SocketAddr, CoreError> {
    let fail = || core_error(ErrorCode::ProxyFailed, "SOCKS5 UDP ASSOCIATE was rejected.");
    let request = [5u8, CMD_UDP_ASSOCIATE, 0, ATYP_IPV4, 0, 0, 0, 0, 0, 0];
    control.write_all(&request).await.map_err(|_| fail())?;
    let mut header = [0u8; 4];
    control.read_exact(&mut header).await.map_err(|_| fail())?;
    if header[0] != 5 || header[1] != 0 || header[2] != 0 {
        return Err(fail());
    }
    let ip = match header[3] {
        ATYP_IPV4 => {
            let mut octets = [0u8; 4];
            control.read_exact(&mut octets).await.map_err(|_| fail())?;
            IpAddr::V4(Ipv4Addr::from(octets))
        }
        ATYP_IPV6 => {
            let mut octets = [0u8; 16];
            control.read_exact(&mut octets).await.map_err(|_| fail())?;
            IpAddr::V6(Ipv6Addr::from(octets))
        }
        ATYP_DOMAIN => {
            let len = usize::from(control.read_u8().await.map_err(|_| fail())?);
            if len == 0 || len > MAX_DOMAIN_LEN {
                return Err(fail());
            }
            let mut raw = vec![0u8; len];
            control.read_exact(&mut raw).await.map_err(|_| fail())?;
            let host = std::str::from_utf8(&raw).map_err(|_| fail())?;
            ProxyHost::parse(host)?;
            let mut port_bytes = [0u8; 2];
            control
                .read_exact(&mut port_bytes)
                .await
                .map_err(|_| fail())?;
            let port = u16::from_be_bytes(port_bytes);
            if port == 0 {
                return Err(fail());
            }
            let resolved = lookup_host((host, port))
                .await
                .map_err(|_| fail())?
                .next()
                .ok_or_else(fail)?;
            return Ok(resolved);
        }
        _ => return Err(fail()),
    };
    let mut port_bytes = [0u8; 2];
    control
        .read_exact(&mut port_bytes)
        .await
        .map_err(|_| fail())?;
    let port = u16::from_be_bytes(port_bytes);
    if port == 0 {
        return Err(fail());
    }
    let final_ip = if ip.is_unspecified() { peer_ip } else { ip };
    Ok(SocketAddr::new(final_ip, port))
}

async fn forward_loop(
    mut control: TcpStream,
    local_udp: UdpSocket,
    upstream_udp: UdpSocket,
    upstream_relay_addr: SocketAddr,
    mut stop: oneshot::Receiver<()>,
) {
    let mut client_peer: Option<SocketAddr> = None;
    let mut local_buf = vec![0u8; MAX_UDP_DATAGRAM_BYTES + 1];
    let mut upstream_buf = vec![0u8; MAX_UDP_DATAGRAM_BYTES + 1];
    let mut ctrl_buf = [0u8; 1];

    loop {
        tokio::select! {
            _ = &mut stop => break,
            ctrl = control.read(&mut ctrl_buf) => {
                if matches!(ctrl, Ok(0) | Err(_)) {
                    break;
                }
            }
            recv = local_udp.recv_from(&mut local_buf) => {
                let Ok((len, src)) = recv else { break };
                if ensure_loopback(src).is_err() || len > MAX_UDP_DATAGRAM_BYTES {
                    continue;
                }
                if client_peer.is_some_and(|peer| peer != src) {
                    continue;
                }
                let frame = &local_buf[..len];
                if decode_udp_datagram(frame).is_err() {
                    continue;
                }
                if client_peer.is_none() {
                    client_peer = Some(src);
                }
                let _ = upstream_udp.send_to(frame, upstream_relay_addr).await;
            }
            recv = upstream_udp.recv_from(&mut upstream_buf) => {
                let Ok((len, src)) = recv else { break };
                if src != upstream_relay_addr || len > MAX_UDP_DATAGRAM_BYTES {
                    continue;
                }
                let frame = &upstream_buf[..len];
                if decode_udp_datagram(frame).is_err() {
                    continue;
                }
                if let Some(peer) = client_peer {
                    let _ = local_udp.send_to(frame, peer).await;
                }
            }
        }
    }
}
