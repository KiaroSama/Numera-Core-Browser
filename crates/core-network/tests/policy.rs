use std::num::NonZeroU16;

use core_contracts::{NetworkPolicy, ProxyBypassPolicy, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SecretRef, SessionId};
use core_network::{
    CredentialLease, CredentialStore, MemoryCredentialStore, ProtectedCredential, ProxyHost,
    UnencryptedAuthPolicy, build_proxy_tls_config, plan_dns, validate_network_policy,
    validate_proxy_spec,
};
use rustls_pki_types::{CertificateDer, ServerName};

fn proxy(scheme: ProxyScheme) -> ProxySpec {
    ProxySpec {
        scheme,
        host: "proxy.example".into(),
        port: NonZeroU16::MIN,
        dns_mode: ProxyDnsMode::Remote,
        bypass_policy: ProxyBypassPolicy::None,
        secret_ref: None,
    }
}

#[test]
fn accepts_exact_hosts_and_formats_ipv6_authority() -> Result<(), Box<dyn std::error::Error>> {
    let plain = ProxyHost::parse("::1")?;
    assert_eq!(plain, ProxyHost::parse("[::1]")?);
    assert_eq!(plain.connect_host(), "::1");
    assert_eq!(plain.authority(NonZeroU16::MIN), "[::1]:1");
    assert_eq!(
        ProxyHost::parse("Proxy.Example")?.connect_host(),
        "proxy.example"
    );
    assert!(matches!(ProxyHost::parse("127.0.0.1")?, ProxyHost::Ipv4(_)));
    Ok(())
}

#[test]
fn rejects_unsafe_hosts_and_bypass_expansions() {
    for host in [
        "",
        "[127.0.0.1]",
        "fe80::1%2",
        "http://user:pass@proxy.example",
        "u%40proxy.example",
        "user@proxy.example",
        "proxy.example/path",
        "proxy.example?query",
        "proxy.example#fragment",
        "a..example",
        "-a.example",
        "proxy.example ",
        "proxy\n.example",
    ] {
        assert_eq!(
            ProxyHost::parse(host).err().map(|error| error.code),
            Some(ErrorCode::InvalidConfiguration),
            "accepted invalid host: {host:?}"
        );
    }
    assert!(ProxyHost::parse(&"x".repeat(254)).is_err());
    for rule in [
        "",
        "*",
        "<local>",
        "<-loopback>",
        "proxy.example;<local>",
        "proxy.example,other.example",
        "http://proxy.example",
        "a..example",
        "example.com\t",
    ] {
        let mut spec = proxy(ProxyScheme::Https);
        spec.bypass_policy = ProxyBypassPolicy::Allowlisted(vec![rule.into()]);
        assert!(
            validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject).is_err(),
            "accepted invalid bypass: {rule:?}"
        );
    }
}

#[test]
fn dns_policy_has_no_remote_to_local_fallback() -> Result<(), Box<dyn std::error::Error>> {
    let mut spec = proxy(ProxyScheme::Socks5h);
    spec.dns_mode = ProxyDnsMode::Local;
    assert_eq!(
        validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject)
            .err()
            .map(|error| error.code),
        Some(ErrorCode::InvalidConfiguration)
    );
    spec.scheme = ProxyScheme::Http;
    let plan = plan_dns(&validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject)?)?;
    assert_eq!(plan.effective_mode, ProxyDnsMode::Remote);
    assert!(plan.block_local_dns_fallback);
    spec.scheme = ProxyScheme::Socks5;
    let plan = plan_dns(&validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject)?)?;
    assert_eq!(plan.effective_mode, ProxyDnsMode::Local);
    assert!(!plan.block_local_dns_fallback);
    Ok(())
}

#[test]
fn unencrypted_auth_requires_acknowledgement() -> Result<(), Box<dyn std::error::Error>> {
    for scheme in [ProxyScheme::Http, ProxyScheme::Socks5, ProxyScheme::Socks5h] {
        let mut spec = proxy(scheme);
        spec.secret_ref = Some(SecretRef::parse("fixture-ref")?);
        assert!(validate_proxy_spec(&spec, UnencryptedAuthPolicy::Reject).is_err());
        let spec = validate_proxy_spec(&spec, UnencryptedAuthPolicy::ExplicitlyAcknowledged)?;
        assert_eq!(spec.limitations, ["proxy_password_auth_unencrypted_leg"]);
    }
    let mut https = proxy(ProxyScheme::Https);
    https.secret_ref = Some(SecretRef::parse("fixture-ref")?);
    let protected = validate_network_policy(
        &NetworkPolicy::RequiredProxy(https),
        UnencryptedAuthPolicy::Reject,
    )?
    .ok_or("missing validated proxy")?;
    assert!(protected.limitations.is_empty());
    Ok(())
}

#[test]
fn credentials_are_redacted_and_lease_scoped() -> Result<(), Box<dyn std::error::Error>> {
    let session_id = SessionId::new_v4();
    let secret_ref = SecretRef::parse("fixture-ref")?;
    let store = MemoryCredentialStore::new();
    let credential = ProtectedCredential::new("fixture-user", "fixture-pass")?;
    assert_eq!(
        format!("{credential:?}"),
        r#"ProtectedCredential { username: "[REDACTED]", password: "[REDACTED]" }"#
    );
    assert_eq!(
        credential.basic_auth_header().as_str(),
        "Basic Zml4dHVyZS11c2VyOmZpeHR1cmUtcGFzcw=="
    );
    assert!(ProtectedCredential::new("invalid:username", "test").is_err());
    assert!(ProtectedCredential::new("test", "line\nbreak").is_err());
    assert!(ProtectedCredential::new("é".repeat(128), "test").is_err());
    store.insert(
        CredentialLease {
            principal: "owner".into(),
            session_id: session_id.clone(),
            secret_ref: secret_ref.clone(),
        },
        credential,
    )?;
    assert_eq!(
        format!("{store:?}"),
        r#"MemoryCredentialStore { entries: 1, values: "[REDACTED]" }"#
    );
    for (principal, session) in [
        ("other", SessionId::new_v4()),
        ("other", session_id.clone()),
        ("owner", SessionId::new_v4()),
    ] {
        assert_eq!(
            store
                .resolve(principal, &session, &secret_ref)
                .err()
                .map(|error| error.code),
            Some(ErrorCode::AuthorizationDenied)
        );
    }
    assert_eq!(
        store.resolve("owner", &session_id, &secret_ref)?.username(),
        "fixture-user"
    );
    store.revoke_session(&session_id);
    assert_eq!(
        store
            .resolve("owner", &session_id, &secret_ref)
            .err()
            .map(|error| error.code),
        Some(ErrorCode::AuthenticationFailed)
    );
    Ok(())
}

#[test]
fn proxy_tls_requires_verification_and_valid_roots() -> Result<(), Box<dyn std::error::Error>> {
    let domain = ProxyHost::parse("proxy.example")?;
    let configured = build_proxy_tls_config(&domain, None)?;
    assert!(configured.verify_certificates);
    assert!(matches!(configured.server_name, ServerName::DnsName(_)));
    let ip = build_proxy_tls_config(&ProxyHost::parse("[::1]")?, None)?;
    assert!(ip.verify_certificates);
    assert!(matches!(ip.server_name, ServerName::IpAddress(_)));
    let invalid_root = CertificateDer::from(vec![1, 2, 3]);
    assert_eq!(
        build_proxy_tls_config(&domain, Some(&[invalid_root]))
            .err()
            .map(|error| error.code),
        Some(ErrorCode::TlsValidationFailed)
    );
    assert!(build_proxy_tls_config(&ProxyHost::Domain("invalid host".into()), None).is_err());
    Ok(())
}
