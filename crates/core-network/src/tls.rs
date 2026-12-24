use std::{fmt, sync::Arc};

use core_contracts::CoreError;
use core_domain::ErrorCode;
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::{CertificateDer, ServerName};
use tokio_rustls::TlsConnector;

use crate::{ProxyHost, core_error};

pub struct ProxyTlsConfig {
    pub server_name: ServerName<'static>,
    pub verify_certificates: bool,
    client_config: Arc<ClientConfig>,
}

impl ProxyTlsConfig {
    pub fn connector(&self) -> TlsConnector {
        TlsConnector::from(Arc::clone(&self.client_config))
    }
}

impl fmt::Debug for ProxyTlsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyTlsConfig")
            .field("server_name", &self.server_name)
            .field("verify_certificates", &self.verify_certificates)
            .finish_non_exhaustive()
    }
}

pub fn build_proxy_tls_config(
    host: &ProxyHost,
    extra_roots: Option<&[CertificateDer<'static>]>,
) -> Result<ProxyTlsConfig, CoreError> {
    let address = host.connect_host();
    ProxyHost::parse(&address)?;
    let server_name = ServerName::try_from(address).map_err(|_| {
        core_error(
            ErrorCode::TlsValidationFailed,
            "Invalid TLS proxy server name.",
        )
    })?;

    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(extra_roots) = extra_roots {
        for root in extra_roots {
            roots.add(root.clone()).map_err(|_| {
                core_error(
                    ErrorCode::TlsValidationFailed,
                    "Invalid additional proxy trust root.",
                )
            })?;
        }
    }
    // Keep ring provider on rustls 0.23.49 to avoid pulling aws-lc-rs CMake/NASM on Windows.
    #[allow(deprecated)]
    let client_config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| {
                core_error(
                    ErrorCode::TlsValidationFailed,
                    "Cannot configure proxy TLS protocols.",
                )
            })?
            .with_root_certificates(roots)
            .with_no_client_auth();

    Ok(ProxyTlsConfig {
        server_name,
        verify_certificates: true,
        client_config: Arc::new(client_config),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_tls_config_and_rejects_bad_root() -> Result<(), CoreError> {
        let host = ProxyHost::parse("proxy.example")?;
        let cfg = build_proxy_tls_config(&host, None)?;
        assert!(cfg.verify_certificates);
        let debug_text = format!("{cfg:?}");
        assert!(debug_text.contains("ProxyTlsConfig"));
        let _ = cfg.connector();

        let bad_root = CertificateDer::from(vec![0xff, 0x00]);
        let err = build_proxy_tls_config(&host, Some(&[bad_root]))
            .err()
            .map(|e| e.code);
        assert_eq!(err, Some(ErrorCode::TlsValidationFailed));
        Ok(())
    }
}
