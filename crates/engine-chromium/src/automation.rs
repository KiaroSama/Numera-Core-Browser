//! Loopback automation descriptors with credentials kept outside the endpoint URL.

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint, SecretRef, SessionId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationProtocol {
    Cdp,
    #[serde(rename = "webdriver")]
    WebDriver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationAccessScope {
    SessionControl,
    ObserveOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationAttachment {
    pub protocol: AutomationProtocol,
    pub supported_client_range: String,
    pub access_scope: AutomationAccessScope,
    pub endpoint_url: String,
    pub attachment_ref: SecretRef,
    pub fidelity_note: String,
}

pub fn validate_automation_endpoint_url(url: &str) -> Result<(), CoreError> {
    let authority_and_path = url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("ws://127.0.0.1:"));
    let (port, path_and_query) = authority_and_path
        .and_then(|tail| tail.split_once('/'))
        .ok_or_else(invalid_endpoint)?;
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    if port.is_empty()
        || !port.bytes().all(|byte| byte.is_ascii_digit())
        || !port.parse::<u16>().is_ok_and(|port| port != 0)
        || path.is_empty()
        || url.contains(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '@' | '#' | '\\')
        })
        || !url.split('%').skip(1).all(|tail| {
            tail.as_bytes()
                .get(..2)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Err(invalid_endpoint());
    }
    for parameter in query.split(['&', ';']) {
        let key = parameter.split_once('=').map_or(parameter, |(key, _)| key);
        if credential_key(key) {
            return Err(invalid_endpoint());
        }
    }
    Ok(())
}

fn credential_key(key: &str) -> bool {
    const CREDENTIAL_KEYS: &[&[u8]] = &[
        b"token",
        b"key",
        b"auth",
        b"secret",
        b"password",
        b"api_key",
        b"access_token",
        b"bearer",
        b"credential",
        b"session_token",
    ];
    let mut bytes = key.bytes();
    let decoded: Vec<_> = std::iter::from_fn(|| match bytes.next()? {
        b'%' => {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            u8::try_from((high << 4) | low).ok()
        }
        b'+' => Some(b' '),
        byte => Some(byte),
    })
    .collect();
    CREDENTIAL_KEYS
        .iter()
        .any(|blocked| blocked.eq_ignore_ascii_case(&decoded))
}

fn invalid_endpoint() -> CoreError {
    CoreError {
        code: ErrorCode::InvalidConfiguration,
        message: "Automation endpoint must be an HTTP or WebSocket URL on 127.0.0.1 with a nonzero port, a path, and no credentials or fragment.".into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

/// Build a CDP descriptor without opening a socket or claiming the endpoint is live.
pub fn build_chromium_cdp_attachment(
    port: u16,
    session_id: &SessionId,
    access_scope: AutomationAccessScope,
    attachment_ref: SecretRef,
) -> Result<AutomationAttachment, CoreError> {
    let endpoint_url = format!("ws://127.0.0.1:{port}/devtools/browser/{session_id}");
    validate_automation_endpoint_url(&endpoint_url)?;
    Ok(AutomationAttachment {
        protocol: AutomationProtocol::Cdp,
        supported_client_range: "playwright-cdp>=1.40,<2.0; puppeteer>=22.0".into(),
        access_scope,
        endpoint_url,
        attachment_ref,
        fidelity_note:
            "Chromium CDP attachment has lower fidelity than native Playwright protocol.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_clean_cdp_attachment() -> Result<(), Box<dyn std::error::Error>> {
        let session = SessionId::new_v4();
        let reference = SecretRef::parse("numera-attachment:fixture")?;
        let attachment = build_chromium_cdp_attachment(
            9222,
            &session,
            AutomationAccessScope::ObserveOnly,
            reference.clone(),
        )?;
        assert_eq!(attachment.protocol, AutomationProtocol::Cdp);
        assert_eq!(attachment.access_scope, AutomationAccessScope::ObserveOnly);
        assert_eq!(attachment.attachment_ref, reference);
        assert_eq!(
            attachment.endpoint_url,
            format!("ws://127.0.0.1:9222/devtools/browser/{session}")
        );
        assert!(!attachment.endpoint_url.contains(reference.as_str()));
        assert_eq!(
            attachment.supported_client_range,
            "playwright-cdp>=1.40,<2.0; puppeteer>=22.0"
        );
        assert_eq!(
            attachment.fidelity_note,
            "Chromium CDP attachment has lower fidelity than native Playwright protocol."
        );
        assert_eq!(
            serde_json::to_string(&AutomationProtocol::WebDriver)?,
            "\"webdriver\""
        );
        Ok(())
    }

    #[test]
    fn rejects_credentials_in_userinfo_and_query_keys() {
        let userinfo = "ws://user:fixture@127.0.0.1:9222/devtools";
        let error = validate_automation_endpoint_url(userinfo).err();
        assert!(
            error.is_some_and(|error| error.code == ErrorCode::InvalidConfiguration
                && !error.message.contains("fixture"))
        );
        for key in [
            "token",
            "key",
            "AuTh",
            "secret",
            "password",
            "api_key",
            "access_token",
            "bearer",
            "credential",
            "session_token",
            "t%6FkEN",
            "api%5fkey",
        ] {
            let endpoint = format!("http://127.0.0.1:9222/json?view=full&{key}=fixture");
            assert!(validate_automation_endpoint_url(&endpoint).is_err());
        }
        assert!(validate_automation_endpoint_url("ws://127.0.0.1:9222/devtools?token").is_err());
    }

    #[test]
    fn enforces_loopback_scheme_port_and_path() {
        for endpoint in [
            "ws://localhost:9222/devtools",
            "ws://127.0.0.2:9222/devtools",
            "ws://192.0.2.1:9222/devtools",
            "ws://127.0.0.1.example.invalid:9222/devtools",
            "https://127.0.0.1:9222/devtools",
            "ws://127.0.0.1:0/devtools",
            "ws://127.0.0.1:65536/devtools",
            "ws://127.0.0.1:+9222/devtools",
            "ws://127.0.0.1:9222",
            "ws://127.0.0.1:9222/",
        ] {
            assert!(validate_automation_endpoint_url(endpoint).is_err());
        }
        assert!(validate_automation_endpoint_url("http://127.0.0.1:65535/json?view=full").is_ok());
    }

    #[test]
    fn rejects_fragment_control_and_whitespace() {
        for suffix in [
            "#fragment",
            " #fragment",
            "?view=\tfull",
            "\u{7f}",
            "\u{a0}",
            "?view=%XX",
        ] {
            let endpoint = format!("ws://127.0.0.1:9222/devtools{suffix}");
            assert!(validate_automation_endpoint_url(&endpoint).is_err());
        }
    }
}
