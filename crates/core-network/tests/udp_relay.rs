#![forbid(unsafe_code)]

use std::{
    error::Error,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    num::NonZeroU16,
    sync::Arc,
    time::Duration,
};

use core_contracts::{ProxyBypassPolicy, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SecretRef, SessionId};
use core_network::{
    CredentialLease, CredentialStore, MAX_UDP_DATAGRAM_BYTES, MemoryCredentialStore,
    ProtectedCredential, ProxyHost, Socks5UdpDatagram, UnencryptedAuthPolicy, decode_udp_datagram,
    encode_udp_datagram, ensure_loopback, start_socks5_udp_associate, validate_proxy_spec,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UdpSocket},
    time::timeout,
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn nonzero(port: u16) -> io::Result<NonZeroU16> {
    NonZeroU16::new(port).ok_or_else(|| io::Error::other("Expected a nonzero port."))
}

fn socks_spec(
    scheme: ProxyScheme,
    port: u16,
    secret_ref: Option<SecretRef>,
) -> TestResult<ProxySpec> {
    Ok(ProxySpec {
        scheme,
        host: "127.0.0.1".into(),
        port: nonzero(port)?,
        dns_mode: ProxyDnsMode::Remote,
        bypass_policy: ProxyBypassPolicy::None,
        secret_ref,
    })
}

#[test]
fn udp_datagram_roundtrips_ipv4_domain_and_ipv6() -> TestResult {
    let cases = [
        Socks5UdpDatagram {
            host: ProxyHost::Ipv4(Ipv4Addr::LOCALHOST),
            port: nonzero(5353)?,
            payload: b"ipv4-hello".to_vec(),
        },
        Socks5UdpDatagram {
            host: ProxyHost::Domain("echo.example".into()),
            port: nonzero(443)?,
            payload: b"domain-hello".to_vec(),
        },
        Socks5UdpDatagram {
            host: ProxyHost::Ipv6(Ipv6Addr::LOCALHOST),
            port: nonzero(8443)?,
            payload: b"ipv6-hello".to_vec(),
        },
    ];
    for expected in cases {
        let encoded = encode_udp_datagram(&expected)?;
        let decoded = decode_udp_datagram(&encoded)?;
        assert_eq!(decoded, expected);
    }
    Ok(())
}

#[test]
fn rejects_malformed_fragmented_and_oversized_datagrams() -> TestResult {
    // Too short
    assert!(decode_udp_datagram(&[0, 0, 0]).is_err());
    // Non-zero RSV
    assert!(decode_udp_datagram(&[0, 1, 0, 1, 127, 0, 0, 1, 0, 53]).is_err());
    // Fragmented packet (FRAG != 0)
    assert!(decode_udp_datagram(&[0, 0, 1, 1, 127, 0, 0, 1, 0, 53, 1, 2]).is_err());
    // Unknown ATYP
    assert!(decode_udp_datagram(&[0, 0, 0, 9, 127, 0, 0, 1, 0, 53]).is_err());
    // Zero port
    assert!(decode_udp_datagram(&[0, 0, 0, 1, 127, 0, 0, 1, 0, 0]).is_err());
    // Zero domain length
    assert!(decode_udp_datagram(&[0, 0, 0, 3, 0, 0, 53]).is_err());
    // Oversized datagram
    let oversized = Socks5UdpDatagram {
        host: ProxyHost::Ipv4(Ipv4Addr::LOCALHOST),
        port: nonzero(53)?,
        payload: vec![0xaa; MAX_UDP_DATAGRAM_BYTES],
    };
    assert!(encode_udp_datagram(&oversized).is_err());
    Ok(())
}

#[test]
fn rejects_non_loopback_client_addr() -> TestResult {
    assert!(ensure_loopback(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9000)).is_ok());
    assert!(ensure_loopback(SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 9000)).is_ok());
    assert!(
        ensure_loopback(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            9000
        ))
        .is_err()
    );
    assert!(
        ensure_loopback(SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
            9000
        ))
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn loopback_mock_socks5_udp_associate_roundtrip_and_drops_fragments() -> TestResult {
    let target = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let target_addr = target.local_addr()?;

    let proxy_udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let proxy_udp_addr = proxy_udp.local_addr()?;
    let tcp_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let tcp_addr = tcp_listener.local_addr()?;

    let target_task = tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        let (len, from) = target.recv_from(&mut buf).await?;
        assert_eq!(&buf[..len], b"ping-udp");
        target.send_to(b"pong-udp", from).await?;
        Ok::<(), io::Error>(())
    });

    let proxy_task = tokio::spawn(async move {
        let (mut ctrl, _) = tcp_listener.accept().await?;
        let mut greeting = [0u8; 3];
        ctrl.read_exact(&mut greeting).await?;
        assert_eq!(greeting, [5, 1, 0]);
        ctrl.write_all(&[5, 0]).await?;
        let mut req = [0u8; 10];
        ctrl.read_exact(&mut req).await?;
        assert_eq!(req[0..4], [5, 3, 0, 1]);
        let mut reply = vec![5u8, 0, 0, 1, 127, 0, 0, 1];
        reply.extend_from_slice(&proxy_udp_addr.port().to_be_bytes());
        ctrl.write_all(&reply).await?;

        let mut buf = [0u8; 2048];
        let (len, client_src) = proxy_udp.recv_from(&mut buf).await?;
        let inbound = decode_udp_datagram(&buf[..len])
            .map_err(|_| io::Error::other("Proxy received invalid UDP datagram."))?;
        assert_eq!(inbound.payload, b"ping-udp");
        let dst = SocketAddr::new(
            match inbound.host {
                ProxyHost::Ipv4(ip) => IpAddr::V4(ip),
                ProxyHost::Ipv6(ip) => IpAddr::V6(ip),
                ProxyHost::Domain(_) => return Err(io::Error::other("Unexpected domain target.")),
            },
            inbound.port.get(),
        );
        let forward = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        forward.send_to(&inbound.payload, dst).await?;
        let (rlen, _) = forward.recv_from(&mut buf).await?;
        let outbound = encode_udp_datagram(&Socks5UdpDatagram {
            host: inbound.host,
            port: inbound.port,
            payload: buf[..rlen].to_vec(),
        })
        .map_err(|_| io::Error::other("Failed encoding reply datagram."))?;
        proxy_udp.send_to(&outbound, client_src).await?;
        // Per RFC 1928, keep TCP control open until the client tears down the association.
        let mut eof = [0u8; 1];
        let _ = ctrl.read(&mut eof).await;
        Ok::<(), io::Error>(())
    });

    let spec = validate_proxy_spec(
        &socks_spec(ProxyScheme::Socks5h, tcp_addr.port(), None)?,
        UnencryptedAuthPolicy::Reject,
    )?;
    assert!(spec.supports_udp_associate());
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::new());
    let relay = start_socks5_udp_associate(&spec, "local", &SessionId::new_v4(), &store).await?;

    let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    // Fragmented packet must be dropped by the relay before reaching the mock proxy.
    client
        .send_to(&[0, 0, 1, 1, 127, 0, 0, 1, 0, 53, 9, 9], relay.local_addr())
        .await?;

    let request = encode_udp_datagram(&Socks5UdpDatagram {
        host: ProxyHost::Ipv4(Ipv4Addr::LOCALHOST),
        port: nonzero(target_addr.port())?,
        payload: b"ping-udp".to_vec(),
    })?;
    client.send_to(&request, relay.local_addr()).await?;

    let mut reply_buf = [0u8; 2048];
    let (len, _) = timeout(Duration::from_secs(5), client.recv_from(&mut reply_buf)).await??;
    let reply = decode_udp_datagram(&reply_buf[..len])?;
    assert_eq!(reply.payload, b"pong-udp");

    relay.shutdown().await;
    timeout(Duration::from_secs(5), proxy_task).await???;
    timeout(Duration::from_secs(5), target_task).await???;
    Ok(())
}

#[tokio::test]
async fn udp_associate_fails_closed_on_auth_rejection_and_http_scheme() -> TestResult {
    let http_spec = validate_proxy_spec(
        &socks_spec(ProxyScheme::Http, 8080, None)?,
        UnencryptedAuthPolicy::Reject,
    )?;
    assert!(!http_spec.supports_udp_associate());
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::new());
    let http_err = start_socks5_udp_associate(&http_spec, "local", &SessionId::new_v4(), &store)
        .await
        .err()
        .ok_or_else(|| io::Error::other("Expected HTTP scheme rejection."))?;
    assert_eq!(http_err.code, ErrorCode::UnsupportedCapability);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let probe_user = format!("u-{}", std::process::id());
    let probe_secret = format!("p-{}-{}", std::process::id(), port);
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        let mut greeting = [0u8; 3];
        stream.read_exact(&mut greeting).await?;
        stream.write_all(&[5, 2]).await?;
        let _ = stream.read_u8().await?;
        let ulen = usize::from(stream.read_u8().await?);
        let mut u = vec![0u8; ulen];
        stream.read_exact(&mut u).await?;
        let plen = usize::from(stream.read_u8().await?);
        let mut p = vec![0u8; plen];
        stream.read_exact(&mut p).await?;
        stream.write_all(&[1, 1]).await?;
        Ok::<(), io::Error>(())
    });

    let session_id = SessionId::new_v4();
    let secret_ref = SecretRef::parse("udp-auth-fixture")?;
    let mem = Arc::new(MemoryCredentialStore::new());
    mem.insert(
        CredentialLease {
            secret_ref: secret_ref.clone(),
            principal: "local".into(),
            session_id: session_id.clone(),
        },
        ProtectedCredential::new(&probe_user, &probe_secret)?,
    )?;
    let spec = validate_proxy_spec(
        &socks_spec(ProxyScheme::Socks5h, port, Some(secret_ref))?,
        UnencryptedAuthPolicy::ExplicitlyAcknowledged,
    )?;
    let store: Arc<dyn CredentialStore> = mem;
    let err = start_socks5_udp_associate(&spec, "local", &session_id, &store)
        .await
        .err()
        .ok_or_else(|| io::Error::other("Expected auth rejection."))?;
    assert_eq!(err.code, ErrorCode::AuthenticationFailed);
    assert!(!err.message.contains(&probe_secret));
    timeout(Duration::from_secs(5), server).await???;
    Ok(())
}

#[test]
fn udp_codec_rejects_invalid_domains_and_truncated_frames() -> TestResult {
    for bad_domain in ["", "a".repeat(256).as_str(), "bad-é.example"] {
        let msg = Socks5UdpDatagram {
            host: ProxyHost::Domain(bad_domain.into()),
            port: nonzero(53)?,
            payload: b"x".to_vec(),
        };
        assert!(encode_udp_datagram(&msg).is_err());
    }
    // Truncated IPv4, IPv6, domain, and port
    assert!(decode_udp_datagram(&[0, 0, 0, 1, 127, 0]).is_err());
    assert!(decode_udp_datagram(&[0, 0, 0, 4, 0, 0, 0, 1]).is_err());
    assert!(decode_udp_datagram(&[0, 0, 0, 3, 5, b'a', b'b']).is_err());
    assert!(decode_udp_datagram(&[0, 0, 0, 3]).is_err());
    assert!(decode_udp_datagram(&[0, 0, 0, 3, 2, 0xff, 0xfe, 0, 53]).is_err());
    assert!(decode_udp_datagram(&[0, 0, 0, 1, 127, 0, 0, 1, 0]).is_err());
    Ok(())
}

#[tokio::test]
async fn udp_associate_handles_unspecified_ip_domain_and_rejects_bad_replies() -> TestResult {
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::new());

    // Missing secret in store fails with AuthenticationFailed.
    let missing_spec = validate_proxy_spec(
        &socks_spec(
            ProxyScheme::Socks5h,
            1080,
            Some(SecretRef::parse("missing")?),
        )?,
        UnencryptedAuthPolicy::ExplicitlyAcknowledged,
    )?;
    let missing_err =
        start_socks5_udp_associate(&missing_spec, "local", &SessionId::new_v4(), &store)
            .await
            .err()
            .ok_or_else(|| io::Error::other("Expected missing credential failure."))?;
    assert_eq!(missing_err.code, ErrorCode::AuthenticationFailed);

    // Reply cases: REP!=0, port=0, 0.0.0.0 fallback to peer_ip, ATYP_DOMAIN("localhost").
    let cases: [(&[u8], bool); 4] = [
        (&[5, 1, 0, 1, 127, 0, 0, 1, 0x10, 0x00], false),
        (&[5, 0, 0, 1, 127, 0, 0, 1, 0x00, 0x00], false),
        (&[5, 0, 0, 1, 0, 0, 0, 0, 0x10, 0x01], true),
        (
            &[
                5, 0, 0, 3, 9, b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't', 0x10, 0x02,
            ],
            true,
        ),
    ];
    for (reply_bytes, should_succeed) in cases {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let reply_vec = reply_bytes.to_vec();
        let server = tokio::spawn(async move {
            let (mut ctrl, _) = listener.accept().await?;
            let mut greeting = [0u8; 3];
            ctrl.read_exact(&mut greeting).await?;
            ctrl.write_all(&[5, 0]).await?;
            let mut req = [0u8; 10];
            ctrl.read_exact(&mut req).await?;
            ctrl.write_all(&reply_vec).await?;
            let mut eof = [0u8; 1];
            let _ = ctrl.read(&mut eof).await;
            Ok::<(), io::Error>(())
        });
        let spec = validate_proxy_spec(
            &socks_spec(ProxyScheme::Socks5h, port, None)?,
            UnencryptedAuthPolicy::Reject,
        )?;
        let res = start_socks5_udp_associate(&spec, "local", &SessionId::new_v4(), &store).await;
        if should_succeed {
            let relay = res?;
            assert!(relay.upstream_relay_addr().ip().is_loopback());
            relay.shutdown().await;
        } else {
            assert!(res.is_err());
        }
        timeout(Duration::from_secs(5), server).await???;
    }
    Ok(())
}
