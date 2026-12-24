#![forbid(unsafe_code)]

use core_contracts::{ProxyBypassPolicy, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SessionId};
use core_network::{
    MemoryCredentialStore, ProxyHost, RouteEvidence, RouteTest, SessionRelay,
    TransportClassification, UnencryptedAuthPolicy, classify_transport, prepare_network,
    validate_proxy_spec, verify_route,
};
use engine_chromium::build_chromium_network_policy;
use rustls_pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{
    error::Error,
    io,
    net::SocketAddr,
    num::NonZeroU16,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const WAIT: Duration = Duration::from_secs(10);
const REMOTE_HOST: &str = "remote-only.invalid";

fn port(addr: SocketAddr) -> io::Result<NonZeroU16> {
    NonZeroU16::new(addr.port()).ok_or_else(|| io::Error::other("Expected a bound TCP port."))
}

fn spec(scheme: ProxyScheme, addr: SocketAddr) -> io::Result<ProxySpec> {
    Ok(ProxySpec {
        scheme,
        host: addr.ip().to_string(),
        port: port(addr)?,
        dns_mode: ProxyDnsMode::Remote,
        bypass_policy: ProxyBypassPolicy::None,
        secret_ref: None,
    })
}

async fn relay(
    spec: &ProxySpec,
    roots: Option<Vec<CertificateDer<'static>>>,
) -> TestResult<SessionRelay> {
    Ok(prepare_network(
        spec,
        UnencryptedAuthPolicy::Reject,
        "routing-fixture",
        SessionId::new_v4(),
        Arc::new(MemoryCredentialStore::new()),
        roots,
    )
    .await?)
}

fn target(addr: SocketAddr) -> io::Result<RouteTest> {
    Ok(RouteTest {
        target_host: addr.ip().to_string(),
        target_port: port(addr)?,
    })
}

async fn destination(
    tasks: &mut JoinSet<io::Result<()>>,
) -> io::Result<(SocketAddr, Arc<AtomicUsize>)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let addr = listener.local_addr()?;
    let hits = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&hits);
    tasks.spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await?;
            count.fetch_add(1, Ordering::SeqCst);
            let mut data = [0; 8];
            let exchange = async {
                stream.read_exact(&mut data).await?;
                stream.write_all(&data).await
            };
            let _ = timeout(WAIT, exchange).await;
        }
    });
    Ok((addr, hits))
}

async fn header(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<String> {
    let mut bytes = Vec::new();
    while bytes.len() < 4096 {
        bytes.push(stream.read_u8().await?);
        if bytes.ends_with(b"\r\n\r\n") {
            return String::from_utf8(bytes).map_err(io::Error::other);
        }
    }
    Err(io::Error::other(
        "Fixture received an oversized HTTP header.",
    ))
}

async fn forward(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    dest: SocketAddr,
) -> io::Result<()> {
    let request = header(&mut stream).await?;
    if !request.starts_with(&format!("CONNECT {dest} HTTP/1.1\r\n")) {
        return Err(io::Error::other(
            "Proxy received an unexpected CONNECT target.",
        ));
    }
    let mut peer = TcpStream::connect(dest).await?;
    stream
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    tokio::io::copy_bidirectional(&mut stream, &mut peer).await?;
    Ok(())
}

fn absent_route(evidence: &RouteEvidence, code: ErrorCode, tls: Option<bool>) {
    assert!(!evidence.routed_via_proxy);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(evidence.error_code, Some(code));
    assert_eq!(evidence.tls_verified, tls);
}

#[tokio::test]
async fn required_proxy_failure_never_routes_direct() -> TestResult {
    let mut tasks = JoinSet::new();
    let (dest, hits) = destination(&mut tasks).await?;
    let refusing = TcpListener::bind("127.0.0.1:0").await?;
    let failed = relay(&spec(ProxyScheme::Http, refusing.local_addr()?)?, None).await?;
    let mut refusing_proxy = JoinSet::new();
    refusing_proxy.spawn(async move {
        let (mut stream, _) = refusing.accept().await?;
        header(&mut stream).await?;
        stream
            .write_all(b"HTTP/1.1 503 Service Unavailable\r\n\r\n")
            .await
    });
    absent_route(
        &verify_route(&failed, &target(dest)?).await,
        ErrorCode::ProxyFailed,
        None,
    );
    task_result(&mut refusing_proxy).await?;
    failed.shutdown().await;
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let proxy = TcpListener::bind("127.0.0.1:0").await?;
    let active = relay(&spec(ProxyScheme::Http, proxy.local_addr()?)?, None).await?;
    let mut forwarding = JoinSet::new();
    forwarding.spawn(async move {
        for _ in 0..2 {
            let (stream, _) = proxy.accept().await?;
            forward(stream, dest).await?;
        }
        Ok::<(), io::Error>(())
    });
    let evidence = verify_route(&active, &target(dest)?).await;
    assert!(evidence.routed_via_proxy);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(evidence.error_code, None);
    let address = active
        .prepared()
        .relay_addr
        .ok_or_else(|| io::Error::other("Missing relay address."))?;
    timeout(WAIT, async {
        let mut stream = TcpStream::connect(address).await?;
        stream
            .write_all(format!("CONNECT {dest} HTTP/1.1\r\nHost: {dest}\r\n\r\n").as_bytes())
            .await?;
        assert!(header(&mut stream).await?.starts_with("HTTP/1.1 200 "));
        stream.write_all(b"via-core").await?;
        let mut response = [0; 8];
        stream.read_exact(&mut response).await?;
        assert_eq!(&response, b"via-core");
        Ok::<(), io::Error>(())
    })
    .await??;
    task_result(&mut forwarding).await?;
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    active.shutdown().await;
    Ok(())
}

async fn task_result(tasks: &mut JoinSet<io::Result<()>>) -> TestResult {
    timeout(WAIT, tasks.join_next())
        .await?
        .ok_or_else(|| io::Error::other("Missing proxy fixture task."))???;
    Ok(())
}

async fn https_case(
    dest: SocketAddr,
    san: &str,
    trust: bool,
    succeeds: bool,
) -> TestResult<RouteEvidence> {
    let cert = rcgen::generate_simple_self_signed(vec![san.into()])?;
    let der = cert.cert.der().clone();
    let key = PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()).into();
    // Keep ring provider on rustls 0.23.49 to avoid pulling aws-lc-rs CMake/NASM on Windows.
    #[allow(deprecated)]
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![der.clone()], key)?;
    let accept = TlsAcceptor::from(Arc::new(config));
    let proxy = TcpListener::bind("127.0.0.1:0").await?;
    let relay = relay(
        &spec(ProxyScheme::Https, proxy.local_addr()?)?,
        trust.then(|| vec![der]),
    )
    .await?;
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        let (stream, _) = proxy.accept().await?;
        match accept.accept(stream).await {
            Ok(stream) if succeeds => forward(stream, dest).await,
            Err(_) if !succeeds => Ok(()),
            _ => Err(io::Error::other("Unexpected fixture TLS handshake result.")),
        }
    });
    let evidence = verify_route(&relay, &target(dest)?).await;
    task_result(&mut tasks).await?;
    relay.shutdown().await;
    Ok(evidence)
}

#[tokio::test]
async fn proxy_tls_certificate_failure_is_terminal() -> TestResult {
    let mut tasks = JoinSet::new();
    let (dest, hits) = destination(&mut tasks).await?;
    for (san, trust) in [("127.0.0.1", false), ("wrong.example.test", true)] {
        let evidence = https_case(dest, san, trust, false).await?;
        absent_route(&evidence, ErrorCode::TlsValidationFailed, Some(false));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
    let evidence = https_case(dest, "127.0.0.1", true, true).await?;
    assert!(evidence.routed_via_proxy);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(evidence.tls_verified, Some(true));
    assert_eq!(evidence.error_code, None);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    Ok(())
}

async fn remote_dns_case(proxy: TcpListener) -> TestResult {
    let proxy_spec = spec(ProxyScheme::Socks5h, proxy.local_addr()?)?;
    let relay = relay(&proxy_spec, None).await?;
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        let (mut stream, _) = proxy.accept().await?;
        let mut greeting = [0; 3];
        stream.read_exact(&mut greeting).await?;
        assert_eq!(greeting, [5, 1, 0]);
        stream.write_all(&[5, 0]).await?;
        let mut connect = [0; 5];
        stream.read_exact(&mut connect).await?;
        assert_eq!(&connect[..4], &[5, 1, 0, 3]);
        let mut domain = vec![0; usize::from(connect[4])];
        stream.read_exact(&mut domain).await?;
        assert_eq!(domain, REMOTE_HOST.as_bytes());
        assert_eq!(stream.read_u16().await?, 443);
        stream.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await
    });
    let route = RouteTest {
        target_host: REMOTE_HOST.into(),
        target_port: port(SocketAddr::from(([127, 0, 0, 1], 443)))?,
    };
    let evidence = verify_route(&relay, &route).await;
    assert!(evidence.routed_via_proxy);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(evidence.dns_mode_used, ProxyDnsMode::Remote);
    assert_eq!(evidence.error_code, None);
    task_result(&mut tasks).await?;
    let policy = build_chromium_network_policy(relay.prepared())?;
    let address = relay
        .prepared()
        .relay_addr
        .ok_or_else(|| io::Error::other("Missing relay address."))?;
    assert!(
        policy
            .cli_args
            .contains(&format!("--proxy-server=http://{address}"))
    );
    assert!(
        policy
            .cli_args
            .iter()
            .any(|arg| arg == "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1")
    );
    assert!(policy.sandbox_and_gpu_preserved);
    assert_eq!(policy.excluded_transports, evidence.excluded_transports);
    for name in [
        "webrtc_udp_unproxied",
        "quic_udp_unproxied",
        "sdk_http_separate",
        "manager_scraper_http_separate",
    ] {
        assert!(policy.excluded_transports.iter().any(|entry| entry == name));
    }
    relay.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn ipv6_and_remote_dns_follow_policy() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let ipv6 = ProxyHost::parse("[::1]")?;
    assert_eq!(ipv6, ProxyHost::parse("::1")?);
    assert_eq!(
        ipv6.authority(port(addr)?),
        format!("[::1]:{}", addr.port())
    );
    let mut invalid = spec(ProxyScheme::Socks5h, addr)?;
    invalid.dns_mode = ProxyDnsMode::Local;
    assert!(
        matches!(validate_proxy_spec(&invalid, UnencryptedAuthPolicy::Reject), Err(error) if error.code == ErrorCode::InvalidConfiguration)
    );
    assert_eq!(
        classify_transport(true, false),
        TransportClassification::BrowserSessionProxy
    );
    assert_eq!(
        classify_transport(false, false),
        TransportClassification::SdkHttpDirect
    );
    assert_eq!(
        classify_transport(false, true),
        TransportClassification::ManagerScraperHttp
    );
    remote_dns_case(listener).await?;
    if let Ok(listener) = TcpListener::bind("[::1]:0").await {
        remote_dns_case(listener).await?;
    }
    Ok(())
}
