use core_contracts::CoreError;
use core_domain::{ErrorCode, ProxyDnsMode, ProxyScheme};
use serde::{Deserialize, Serialize};

use crate::{ValidatedProxySpec, core_error};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DnsResolutionPlan {
    pub effective_mode: ProxyDnsMode,
    pub block_local_dns_fallback: bool,
}

pub fn plan_dns(spec: &ValidatedProxySpec) -> Result<DnsResolutionPlan, CoreError> {
    let effective_mode = match spec.scheme {
        ProxyScheme::Socks5h if spec.dns_mode == ProxyDnsMode::Local => {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "SOCKS5h requires remote DNS.",
            ));
        }
        ProxyScheme::Socks5h | ProxyScheme::Http | ProxyScheme::Https => ProxyDnsMode::Remote,
        ProxyScheme::Socks5 => spec.dns_mode,
    };
    Ok(DnsResolutionPlan {
        effective_mode,
        block_local_dns_fallback: effective_mode == ProxyDnsMode::Remote,
    })
}
