//! Firefox-native preferences for a prepared browser network route.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use core_contracts::CoreError;
use core_domain::{ErrorCode, ProxyDnsMode};
use core_network::{PreparedNetwork, ProxyHost};
use serde::{Deserialize, Serialize};

use crate::{FirefoxPrefValue, core_error};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirefoxNetworkPrefs {
    pub prefs: BTreeMap<String, FirefoxPrefValue>,
    pub relay_addr: Option<SocketAddr>,
    pub excluded_transports: Vec<String>,
    pub sandbox_and_gpu_preserved: bool,
}

pub fn build_firefox_network_prefs(
    network: &PreparedNetwork,
) -> Result<FirefoxNetworkPrefs, CoreError> {
    use FirefoxPrefValue::{Bool, Int, Str};

    let mut prefs = BTreeMap::new();
    if let Some(addr) = network.relay_addr {
        if addr.ip() != IpAddr::V4(Ipv4Addr::LOCALHOST) || addr.port() == 0 {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "The Firefox proxy relay must listen on 127.0.0.1 with a nonzero port.",
            ));
        }
        if network
            .bypass_entries
            .iter()
            .any(|entry| ProxyHost::parse(entry).is_err())
        {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Firefox proxy bypass entries must be exact hosts or IP literals.",
            ));
        }
        let port = i64::from(addr.port());
        let remote_dns = network.effective_dns_mode == ProxyDnsMode::Remote;
        prefs.extend([
            ("network.proxy.type".into(), Int(1)),
            ("network.proxy.http".into(), Str("127.0.0.1".into())),
            ("network.proxy.http_port".into(), Int(port)),
            ("network.proxy.ssl".into(), Str("127.0.0.1".into())),
            ("network.proxy.ssl_port".into(), Int(port)),
            (
                "network.proxy.allow_hijacking_localhost".into(),
                Bool(false),
            ),
            (
                "network.proxy.no_proxies_on".into(),
                Str(network.bypass_entries.join(", ")),
            ),
            ("network.proxy.socks_remote_dns".into(), Bool(remote_dns)),
            ("network.dns.disablePrefetch".into(), Bool(remote_dns)),
            (
                "media.peerconnection.ice.proxy_only_if_behind_proxy".into(),
                Bool(true),
            ),
            ("media.peerconnection.ice.no_host".into(), Bool(true)),
            (
                "media.peerconnection.ice.default_address_only".into(),
                Bool(true),
            ),
            (
                "media.peerconnection.ice.obfuscate_host_addresses".into(),
                Bool(true),
            ),
        ]);
    } else {
        prefs.insert("network.proxy.type".into(), Int(0));
    }
    Ok(FirefoxNetworkPrefs {
        prefs,
        relay_addr: network.relay_addr,
        excluded_transports: network.excluded_transports.clone(),
        sandbox_and_gpu_preserved: true,
    })
}

#[cfg(test)]
mod tests {
    use core_domain::SessionId;
    use core_network::TransportClassification;

    use super::*;
    use FirefoxPrefValue::{Bool, Int, Str};

    fn prepared(
        relay_addr: Option<SocketAddr>,
        effective_dns_mode: ProxyDnsMode,
    ) -> PreparedNetwork {
        PreparedNetwork {
            session_id: SessionId::new_v4(),
            relay_addr,
            effective_dns_mode,
            bypass_entries: Vec::new(),
            transport_class: TransportClassification::BrowserSessionProxy,
            limitations: Vec::new(),
            excluded_transports: vec!["webrtc_udp_unproxied".into()],
        }
    }

    #[test]
    fn direct_mode_disables_proxy_without_other_overrides() -> Result<(), CoreError> {
        let network = prepared(None, ProxyDnsMode::Local);
        let policy = build_firefox_network_prefs(&network)?;
        assert_eq!(
            policy.prefs,
            BTreeMap::from([("network.proxy.type".into(), Int(0))])
        );
        assert_eq!(policy.relay_addr, None);
        assert_eq!(policy.excluded_transports, network.excluded_transports);
        assert!(policy.sandbox_and_gpu_preserved);
        Ok(())
    }

    #[test]
    fn remote_dns_sets_native_prefs_without_credentials() -> Result<(), CoreError> {
        let relay = Some(SocketAddr::from(([127, 0, 0, 1], 4321)));
        let mut network = prepared(relay, ProxyDnsMode::Remote);
        network.bypass_entries = vec!["one.example.invalid".into(), "two.example.invalid".into()];
        network
            .limitations
            .push("fixture-user:fixture-password".into());
        let policy = build_firefox_network_prefs(&network)?;
        assert_eq!(policy.relay_addr, relay);
        assert_eq!(policy.excluded_transports, network.excluded_transports);
        assert!(policy.sandbox_and_gpu_preserved);
        assert_eq!(
            policy.prefs,
            BTreeMap::from([
                ("network.proxy.type".into(), Int(1)),
                ("network.proxy.http".into(), Str("127.0.0.1".into())),
                ("network.proxy.http_port".into(), Int(4321)),
                ("network.proxy.ssl".into(), Str("127.0.0.1".into())),
                ("network.proxy.ssl_port".into(), Int(4321)),
                (
                    "network.proxy.allow_hijacking_localhost".into(),
                    Bool(false)
                ),
                (
                    "network.proxy.no_proxies_on".into(),
                    Str("one.example.invalid, two.example.invalid".into())
                ),
                ("network.proxy.socks_remote_dns".into(), Bool(true)),
                ("network.dns.disablePrefetch".into(), Bool(true)),
                (
                    "media.peerconnection.ice.proxy_only_if_behind_proxy".into(),
                    Bool(true)
                ),
                ("media.peerconnection.ice.no_host".into(), Bool(true)),
                (
                    "media.peerconnection.ice.default_address_only".into(),
                    Bool(true)
                ),
                (
                    "media.peerconnection.ice.obfuscate_host_addresses".into(),
                    Bool(true)
                ),
            ])
        );
        Ok(())
    }

    #[test]
    fn rejects_relays_other_than_exact_ipv4_localhost() -> Result<(), Box<dyn std::error::Error>> {
        for input in [
            "127.0.0.2:4321",
            "127.0.0.1:0",
            "[::1]:4321",
            "192.0.2.1:4321",
        ] {
            let network = prepared(Some(input.parse()?), ProxyDnsMode::Remote);
            assert_eq!(
                build_firefox_network_prefs(&network)
                    .err()
                    .map(|error| error.code),
                Some(ErrorCode::InvalidConfiguration)
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_unsafe_bypass_entries_without_echoing_credentials() {
        let mut network = prepared(
            Some(SocketAddr::from(([127, 0, 0, 1], 4321))),
            ProxyDnsMode::Remote,
        );
        for input in [
            "",
            "*.example.invalid",
            "<LOCAL>",
            "<-loopback>",
            "fixture-secret@example.invalid",
            "https://example.invalid",
            "one,two",
            "one;two",
            "one two",
            "one\ntwo",
            "one\0two",
        ] {
            network.bypass_entries = vec![input.into()];
            assert!(
                build_firefox_network_prefs(&network)
                    .err()
                    .is_some_and(|error| {
                        error.code == ErrorCode::InvalidConfiguration
                            && !error.message.contains("fixture-secret")
                    })
            );
        }
    }
}
