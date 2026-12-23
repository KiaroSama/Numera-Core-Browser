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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProxyHost;

    fn spec(scheme: ProxyScheme, dns_mode: ProxyDnsMode) -> Result<ValidatedProxySpec, CoreError> {
        let port = std::num::NonZeroU16::new(1080)
            .ok_or_else(|| core_error(ErrorCode::InvalidConfiguration, "port"))?;
        Ok(ValidatedProxySpec {
            scheme,
            host: ProxyHost::parse("proxy.example")?,
            port,
            dns_mode,
            bypass_entries: Vec::new(),
            secret_ref: None,
            limitations: Vec::new(),
        })
    }

    #[test]
    fn plans_dns_for_each_scheme_and_rejects_socks5h_local() -> Result<(), CoreError> {
        let h = plan_dns(&spec(ProxyScheme::Socks5h, ProxyDnsMode::Remote)?)?;
        assert_eq!(h.effective_mode, ProxyDnsMode::Remote);
        assert!(h.block_local_dns_fallback);
        assert!(plan_dns(&spec(ProxyScheme::Socks5h, ProxyDnsMode::Local)?).is_err());

        let s5 = plan_dns(&spec(ProxyScheme::Socks5, ProxyDnsMode::Local)?)?;
        assert_eq!(s5.effective_mode, ProxyDnsMode::Local);
        assert!(!s5.block_local_dns_fallback);

        let http = plan_dns(&spec(ProxyScheme::Http, ProxyDnsMode::Local)?)?;
        assert_eq!(http.effective_mode, ProxyDnsMode::Remote);
        Ok(())
    }
}
