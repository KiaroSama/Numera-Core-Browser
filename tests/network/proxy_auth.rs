#![forbid(unsafe_code)]

use base64::{Engine, engine::general_purpose::STANDARD};
use core_cli::logging::{LogLevel, LogRecord, write_diagnostic};
use core_contracts::{CoreError, ProxyBypassPolicy, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SecretRef, SessionId};
use core_network::{
    CredentialLease, CredentialStore, MemoryCredentialStore, ProtectedCredential, RouteTest,
    UnencryptedAuthPolicy, prepare_network, validate_proxy_spec, verify_route,
};
use engine_chromium::build_chromium_network_policy;
use std::{error::Error, io, num::NonZeroU16, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
const USERNAME: &str = "fixture-proxy-user";
const ACCEPTED_PROBE: &str = "numera_probe_accept_alpha_99";
const REJECTED_PROBE: &str = "numera_probe_reject_beta_42";
const PRINCIPAL: &str = "fixture-principal";
const DESTINATION: &str = "auth-only.invalid";
const LIMITATION: &str = "proxy_password_auth_unencrypted_leg";

fn safe(text: &str) {
    assert!(
        ![ACCEPTED_PROBE, REJECTED_PROBE, USERNAME]
            .into_iter()
            .any(|probe| text.contains(probe)),
        "Fixture credentials appeared in diagnostic output."
    );
    for probe in [ACCEPTED_PROBE, REJECTED_PROBE] {
        assert!(
            !text.contains(&STANDARD.encode(format!("{USERNAME}:{probe}"))),
            "Encoded fixture credentials appeared in diagnostic output."
        );
    }
}

fn safe_error<T>(result: Result<T, CoreError>, code: ErrorCode) -> TestResult {
    let Err(error) = result else {
        return Err(io::Error::other("Expected a proxy policy error.").into());
    };
    assert_eq!(error.code, code);
    safe(&error.message);
    safe(&format!("{:?}", error.safe_details));
    safe(&serde_json::to_string(&error)?);
    Ok(())
}

fn credentials(
    session_id: &SessionId,
    secret_ref: &SecretRef,
    password: &str,
) -> TestResult<Arc<MemoryCredentialStore>> {
    let credential = ProtectedCredential::new(USERNAME, password)?;
    safe(&format!("{credential:?}"));
    let store = Arc::new(MemoryCredentialStore::new());
    store.insert(
        CredentialLease {
            secret_ref: secret_ref.clone(),
            principal: PRINCIPAL.into(),
            session_id: session_id.clone(),
        },
        credential,
    )?;
    safe(&format!("{store:?}"));
    Ok(store)
}

async fn fixture_http(mut client: TcpStream, accepted: bool) -> io::Result<()> {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        if bytes.len() == 4096 {
            return Err(io::Error::other(
                "Fixture received an oversized HTTP header.",
            ));
        }
        bytes.push(client.read_u8().await?);
    }
    let request = String::from_utf8(bytes).map_err(io::Error::other)?;
    assert!(request.starts_with(&format!("CONNECT {DESTINATION}:443 HTTP/1.1\r\n")));
    let expected_probe = if accepted {
        ACCEPTED_PROBE
    } else {
        REJECTED_PROBE
    };
    let encoded = STANDARD.encode(format!("{USERNAME}:{expected_probe}"));
    assert!(
        request
            .lines()
            .filter_map(|line| line.split_once(':'))
            .any(
                |(key, value)| key.eq_ignore_ascii_case("Proxy-Authorization")
                    && value.trim().strip_prefix("Basic ") == Some(encoded.as_str())
            ),
        "CONNECT did not send the expected fixture credential."
    );
    let response = if accepted {
        "HTTP/1.1 200 Connection Established\r\n\r\n"
    } else {
        "HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"
    };
    client.write_all(response.as_bytes()).await
}

async fn fixture_socks(mut client: TcpStream, accepted: bool) -> io::Result<()> {
    let mut greeting = [0; 3];
    client.read_exact(&mut greeting).await?;
    assert_eq!(greeting, [5, 1, 2]);
    client.write_all(&[5, 2]).await?;
    assert_eq!(client.read_u8().await?, 1);
    let username = read_socks_field(&mut client).await?;
    let password = read_socks_field(&mut client).await?;
    assert!(
        username == USERNAME.as_bytes(),
        "SOCKS sent a different fixture username."
    );
    let expected = if accepted {
        ACCEPTED_PROBE
    } else {
        REJECTED_PROBE
    };
    assert!(
        password == expected.as_bytes(),
        "SOCKS sent a different fixture password."
    );
    client.write_all(&[1, u8::from(!accepted)]).await?;
    if accepted {
        let mut connect = [0; 4];
        client.read_exact(&mut connect).await?;
        assert_eq!(connect, [5, 1, 0, 3]);
        assert_eq!(read_socks_field(&mut client).await?, DESTINATION.as_bytes());
        assert_eq!(client.read_u16().await?, 443);
        client.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
    }
    Ok(())
}

async fn read_socks_field(client: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut field = vec![0; usize::from(client.read_u8().await?)];
    client.read_exact(&mut field).await?;
    Ok(field)
}

async fn authenticated_proxy(scheme: ProxyScheme, accepted: bool) -> TestResult {
    let upstream = TcpListener::bind("127.0.0.1:0").await?;
    let address = upstream.local_addr()?;
    let session_id = SessionId::new_v4();
    let reference = SecretRef::parse("fixture-proxy-credential")?;
    let spec = ProxySpec {
        scheme,
        host: address.ip().to_string(),
        port: nonzero(address.port())?,
        dns_mode: ProxyDnsMode::Remote,
        bypass_policy: ProxyBypassPolicy::None,
        secret_ref: Some(reference.clone()),
    };
    safe_error(
        validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject),
        ErrorCode::InvalidConfiguration,
    )?;
    let probe = if accepted {
        ACCEPTED_PROBE
    } else {
        REJECTED_PROBE
    };
    let store = credentials(&session_id, &reference, probe)?;
    safe_error(
        store.resolve("another-principal", &session_id, &reference),
        ErrorCode::AuthorizationDenied,
    )?;
    safe_error(
        store.resolve(PRINCIPAL, &SessionId::new_v4(), &reference),
        ErrorCode::AuthorizationDenied,
    )?;
    let relay = prepare_network(
        &spec,
        UnencryptedAuthPolicy::ExplicitlyAcknowledged,
        PRINCIPAL,
        session_id.clone(),
        store.clone(),
        None,
    )
    .await?;
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        let (client, _) = upstream.accept().await?;
        if scheme == ProxyScheme::Http {
            fixture_http(client, accepted).await
        } else {
            fixture_socks(client, accepted).await
        }
    });
    let prepared = relay.prepared();
    assert!(prepared.limitations.iter().any(|item| item == LIMITATION));
    let chromium = build_chromium_network_policy(prepared)?;
    let route = RouteTest {
        target_host: DESTINATION.into(),
        target_port: nonzero(443)?,
    };
    let evidence = verify_route(&relay, &route).await;
    timeout(Duration::from_secs(10), tasks.join_next())
        .await?
        .ok_or_else(|| io::Error::other("Missing proxy fixture task."))???;
    assert_eq!(evidence.routed_via_proxy, accepted);
    assert!(!evidence.direct_fallback_attempted);
    assert_eq!(
        evidence.error_code,
        (!accepted).then_some(ErrorCode::AuthenticationFailed)
    );
    let prepared_json = serde_json::to_string(prepared)?;
    let evidence_json = serde_json::to_string(&evidence)?;
    let diagnostics = [
        format!("{prepared:?}"),
        format!("{:?}", chromium.cli_args),
        prepared_json,
        evidence_json,
    ];
    for diagnostic in diagnostics {
        safe(&diagnostic);
        let mut rendered = Vec::new();
        write_diagnostic(
            &LogRecord::new(LogLevel::Debug, "proxy-fixture", diagnostic),
            &mut rendered,
        )?;
        safe(&String::from_utf8(rendered)?);
    }
    relay.shutdown().await;
    store.revoke_session(&session_id);
    safe_error(
        store.resolve(PRINCIPAL, &session_id, &reference),
        ErrorCode::AuthenticationFailed,
    )?;
    Ok(())
}

fn nonzero(port: u16) -> io::Result<NonZeroU16> {
    NonZeroU16::new(port).ok_or_else(|| io::Error::other("Expected a nonzero TCP port."))
}

#[tokio::test]
async fn credentials_never_reach_logs() -> TestResult {
    for scheme in [ProxyScheme::Http, ProxyScheme::Socks5, ProxyScheme::Socks5h] {
        authenticated_proxy(scheme, true).await?;
        authenticated_proxy(scheme, false).await?;
    }
    Ok(())
}
