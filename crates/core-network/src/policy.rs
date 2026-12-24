use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    num::NonZeroU16,
};

use core_contracts::{CoreError, NetworkPolicy, ProxyBypassPolicy, ProxySpec};
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme, SecretRef};
use serde::{Deserialize, Serialize};

use crate::core_error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyHost {
    Domain(String),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
}

impl ProxyHost {
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let invalid = || core_error(ErrorCode::InvalidConfiguration, "Invalid proxy host.");
        if raw.is_empty()
            || raw.len() > 253
            || !raw.is_ascii()
            || raw.contains(['%', '@', '/', '\\', '?', '#'])
            || raw
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        {
            return Err(invalid());
        }
        if let Some(ipv6) = raw
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
        {
            return ipv6.parse().map(Self::Ipv6).map_err(|_| invalid());
        }
        if let Ok(addr) = raw.parse::<IpAddr>() {
            return Ok(match addr {
                IpAddr::V4(addr) => Self::Ipv4(addr),
                IpAddr::V6(addr) => Self::Ipv6(addr),
            });
        }
        if raw.split('.').all(valid_label)
            && !raw
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            Ok(Self::Domain(raw.to_ascii_lowercase()))
        } else {
            Err(invalid())
        }
    }

    pub fn authority(&self, port: NonZeroU16) -> String {
        match self {
            Self::Ipv6(addr) => format!("[{addr}]:{port}"),
            _ => format!("{}:{port}", self.connect_host()),
        }
    }

    pub fn connect_host(&self) -> String {
        match self {
            Self::Domain(domain) => domain.clone(),
            Self::Ipv4(addr) => addr.to_string(),
            Self::Ipv6(addr) => addr.to_string(),
        }
    }
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnencryptedAuthPolicy {
    #[default]
    Reject,
    ExplicitlyAcknowledged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidatedProxySpec {
    pub scheme: ProxyScheme,
    pub host: ProxyHost,
    pub port: NonZeroU16,
    pub dns_mode: ProxyDnsMode,
    pub bypass_entries: Vec<String>,
    pub secret_ref: Option<SecretRef>,
    pub limitations: Vec<String>,
}

impl ValidatedProxySpec {
    /// Returns `true` when the upstream proxy scheme supports RFC 1928 `UDP ASSOCIATE`.
    pub fn supports_udp_associate(&self) -> bool {
        matches!(self.scheme, ProxyScheme::Socks5 | ProxyScheme::Socks5h)
    }
}

pub fn validate_proxy_spec(
    spec: &ProxySpec,
    auth_policy: UnencryptedAuthPolicy,
) -> Result<ValidatedProxySpec, CoreError> {
    if spec.scheme == ProxyScheme::Socks5h && spec.dns_mode == ProxyDnsMode::Local {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "SOCKS5h requires remote DNS.",
        ));
    }
    let host = ProxyHost::parse(&spec.host)?;
    let bypass_entries = match &spec.bypass_policy {
        ProxyBypassPolicy::None => Vec::new(),
        ProxyBypassPolicy::Allowlisted(entries) => {
            for entry in entries {
                ProxyHost::parse(entry).map_err(|_| {
                    core_error(
                        ErrorCode::InvalidConfiguration,
                        "Proxy bypass entries must be exact hosts or IP literals.",
                    )
                })?;
            }
            entries.clone()
        }
    };
    let mut limitations = Vec::new();
    if spec.secret_ref.is_some() && spec.scheme != ProxyScheme::Https {
        if auth_policy != UnencryptedAuthPolicy::ExplicitlyAcknowledged {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Proxy password authentication over an unencrypted leg requires explicit acknowledgement.",
            ));
        }
        limitations.push("proxy_password_auth_unencrypted_leg".into());
    }
    Ok(ValidatedProxySpec {
        scheme: spec.scheme,
        host,
        port: spec.port,
        dns_mode: spec.dns_mode,
        bypass_entries,
        secret_ref: spec.secret_ref.clone(),
        limitations,
    })
}

pub fn validate_network_policy(
    policy: &NetworkPolicy,
    auth_policy: UnencryptedAuthPolicy,
) -> Result<Option<ValidatedProxySpec>, CoreError> {
    match policy {
        NetworkPolicy::Direct => Ok(None),
        NetworkPolicy::RequiredProxy(spec) => validate_proxy_spec(spec, auth_policy).map(Some),
    }
}
