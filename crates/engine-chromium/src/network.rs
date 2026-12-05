//! Translate a prepared browser network route into Chromium launch arguments.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use core_contracts::CoreError;
use core_domain::{ErrorCode, ProxyDnsMode, RetryHint};
use core_network::PreparedNetwork;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChromiumNetworkPolicy {
    pub cli_args: Vec<String>,
    pub relay_addr: Option<SocketAddr>,
    pub excluded_transports: Vec<String>,
    pub sandbox_and_gpu_preserved: bool,
}

pub fn build_chromium_network_policy(
    network: &PreparedNetwork,
) -> Result<ChromiumNetworkPolicy, CoreError> {
    let mut cli_args = Vec::new();
    if let Some(addr) = network.relay_addr {
        if addr.ip() != IpAddr::V4(Ipv4Addr::LOCALHOST) || addr.port() == 0 {
            return Err(invalid(
                "The Chromium proxy relay must listen on 127.0.0.1 with a nonzero port.",
            ));
        }
        if network
            .bypass_entries
            .iter()
            .any(|entry| !valid_bypass_entry(entry))
        {
            return Err(invalid(
                "Chromium proxy bypass entries must be explicit and cannot contain credentials or rule separators.",
            ));
        }
        cli_args.push(format!("--proxy-server=http://127.0.0.1:{}", addr.port()));
        if network.effective_dns_mode == ProxyDnsMode::Remote {
            cli_args.push("--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1".to_owned());
        }
        let mut bypass = "--proxy-bypass-list=<-loopback>".to_owned();
        for entry in &network.bypass_entries {
            bypass.push(';');
            bypass.push_str(entry);
        }
        cli_args.push(bypass);
        // A proxied session must never leak non-proxied WebRTC UDP.
        cli_args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_owned());
    }
    Ok(ChromiumNetworkPolicy {
        cli_args,
        relay_addr: network.relay_addr,
        excluded_transports: network.excluded_transports.clone(),
        sandbox_and_gpu_preserved: true,
    })
}

fn valid_bypass_entry(entry: &str) -> bool {
    !entry.is_empty()
        && !entry.contains("://")
        && !entry.contains(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '*' | '<' | '>' | '@' | ';' | ',')
        })
}

fn invalid(message: &str) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidConfiguration,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use core_domain::SessionId;
    use core_network::TransportClassification;

    use super::*;

    fn prepared(relay_addr: Option<SocketAddr>, dns_mode: ProxyDnsMode) -> PreparedNetwork {
        PreparedNetwork {
            session_id: SessionId::new_v4(),
            relay_addr,
            effective_dns_mode: dns_mode,
            bypass_entries: Vec::new(),
            transport_class: TransportClassification::BrowserSessionProxy,
            limitations: Vec::new(),
            excluded_transports: vec!["webrtc_udp_unproxied".into()],
        }
    }

    #[test]
    fn adds_resolver_rules_for_remote_dns() -> Result<(), CoreError> {
        let relay = Some(SocketAddr::from(([127, 0, 0, 1], 4321)));
        let network = prepared(relay, ProxyDnsMode::Remote);
        let policy = build_chromium_network_policy(&network)?;
        assert_eq!(policy.relay_addr, relay);
        assert_eq!(
            policy.cli_args,
            [
                "--proxy-server=http://127.0.0.1:4321",
                "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
                "--proxy-bypass-list=<-loopback>",
                "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            ]
        );
        Ok(())
    }

    #[test]
    fn rejects_incompatible_relay_addresses() -> Result<(), Box<dyn std::error::Error>> {
        for address in [
            "192.0.2.1:4321",
            "127.0.0.2:4321",
            "127.0.0.1:0",
            "[::1]:4321",
        ] {
            let network = prepared(Some(address.parse()?), ProxyDnsMode::Remote);
            assert_eq!(
                build_chromium_network_policy(&network)
                    .err()
                    .map(|error| error.code),
                Some(ErrorCode::InvalidConfiguration),
                "accepted relay {address}",
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_unsafe_bypass_rules_without_echoing_input() {
        let mut network = prepared(
            Some(SocketAddr::from(([127, 0, 0, 1], 4321))),
            ProxyDnsMode::Remote,
        );
        for rule in [
            "",
            "*.example.invalid",
            "<LOCAL>",
            "<-loopback>",
            "fixture@example.invalid",
            "https://example.invalid",
            "one;two",
            "one,two",
            "one two",
            "one\ntwo",
            "one\0two",
        ] {
            network.bypass_entries = vec![rule.into()];
            let error = build_chromium_network_policy(&network).err();
            assert!(error.is_some_and(|error| {
                error.code == ErrorCode::InvalidConfiguration && !error.message.contains("fixture@")
            }));
        }
    }

    #[test]
    fn keeps_sandbox_gpu_and_credentials_out_of_launch_overrides() -> Result<(), CoreError> {
        let mut network = prepared(None, ProxyDnsMode::Local);
        let direct = build_chromium_network_policy(&network)?;
        assert!(direct.cli_args.is_empty());
        assert_eq!(direct.relay_addr, None);
        assert!(direct.sandbox_and_gpu_preserved);
        assert_eq!(direct.excluded_transports, network.excluded_transports);

        network.relay_addr = Some(SocketAddr::from(([127, 0, 0, 1], 4321)));
        network.bypass_entries = vec!["one.example.invalid".into(), "two.example.invalid".into()];
        let proxy = build_chromium_network_policy(&network)?;
        assert!(proxy.sandbox_and_gpu_preserved);
        assert_eq!(proxy.excluded_transports, network.excluded_transports);
        assert_eq!(
            proxy.cli_args,
            [
                "--proxy-server=http://127.0.0.1:4321",
                "--proxy-bypass-list=<-loopback>;one.example.invalid;two.example.invalid",
                "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            ]
        );
        Ok(())
    }
}
