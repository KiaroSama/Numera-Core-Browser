//! Loopback Firefox automation descriptors with credentials kept outside endpoint URLs.

use core_contracts::CoreError;
use core_domain::{ErrorCode, SecretRef};
use serde::{Deserialize, Serialize};

use crate::core_error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirefoxAutomationProtocol {
    #[serde(rename = "webdriver_bi_di")]
    WebDriverBiDi,
    #[serde(rename = "webdriver_classic")]
    WebDriverClassic,
    PlaywrightJuggler,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirefoxAutomationAttachment {
    pub protocol: FirefoxAutomationProtocol,
    pub endpoint_url: String,
    pub secret_ref: SecretRef,
    pub fidelity_note: String,
}

pub fn validate_firefox_automation_url(url: &str) -> Result<(), CoreError> {
    let authority_and_path = url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("ws://127.0.0.1:"));
    let (port, path_and_query) = authority_and_path
        .and_then(|tail| tail.split_once('/'))
        .ok_or_else(invalid_endpoint)?;
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    if !port.bytes().all(|byte| byte.is_ascii_digit())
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
    core_error(
        ErrorCode::InvalidConfiguration,
        "Firefox automation endpoint must be an HTTP or WebSocket URL on 127.0.0.1 with a nonzero port, a path, and no credentials or fragment.",
    )
}

/// Describe an attachment without opening a connection or claiming the endpoint is live.
pub fn build_firefox_automation_attachment(
    protocol: FirefoxAutomationProtocol,
    endpoint_url: impl Into<String>,
    secret_ref: SecretRef,
) -> Result<FirefoxAutomationAttachment, CoreError> {
    let fidelity_note = match protocol {
        FirefoxAutomationProtocol::WebDriverBiDi => {
            "Firefox WebDriver BiDi is distinct from Playwright Juggler."
        }
        FirefoxAutomationProtocol::WebDriverClassic => {
            "Firefox WebDriver Classic is distinct from Playwright Juggler."
        }
        FirefoxAutomationProtocol::PlaywrightJuggler => {
            return Err(core_error(
                ErrorCode::UnsupportedCapability,
                "Native Playwright Juggler protocol is not built for this Firefox runtime; use webdriver_bi_di or webdriver_classic.",
            ));
        }
    };
    let endpoint_url = endpoint_url.into();
    validate_firefox_automation_url(&endpoint_url)?;
    Ok(FirefoxAutomationAttachment {
        protocol,
        endpoint_url,
        secret_ref,
        fidelity_note: fidelity_note.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_bidi_attachment_without_inline_secret() -> Result<(), Box<dyn std::error::Error>> {
        let protocol = FirefoxAutomationProtocol::WebDriverBiDi;
        let endpoint = "ws://127.0.0.1:9222/session/fixture?view=full";
        let secret_ref = SecretRef::parse("numera-attachment:fixture")?;
        let attachment =
            build_firefox_automation_attachment(protocol, endpoint, secret_ref.clone())?;
        assert_eq!(attachment.protocol, protocol);
        assert_eq!(attachment.endpoint_url, endpoint);
        assert_eq!(attachment.secret_ref, secret_ref);
        assert!(!attachment.endpoint_url.contains(secret_ref.as_str()));
        assert!(attachment.fidelity_note.contains("WebDriver BiDi"));
        assert!(attachment.fidelity_note.contains("Playwright Juggler"));
        assert_eq!(serde_json::to_string(&protocol)?, "\"webdriver_bi_di\"");
        Ok(())
    }

    #[test]
    fn builds_classic_attachment() -> Result<(), Box<dyn std::error::Error>> {
        let protocol = FirefoxAutomationProtocol::WebDriverClassic;
        let endpoint = "http://127.0.0.1:4444/session/fixture".to_owned();
        let attachment = build_firefox_automation_attachment(
            protocol,
            endpoint.clone(),
            SecretRef::parse("numera-attachment:fixture")?,
        )?;
        assert_eq!(attachment.protocol, protocol);
        assert_eq!(attachment.endpoint_url, endpoint);
        assert!(attachment.fidelity_note.contains("WebDriver Classic"));
        assert!(attachment.fidelity_note.contains("Playwright Juggler"));
        assert_eq!(serde_json::to_string(&protocol)?, "\"webdriver_classic\"");
        Ok(())
    }

    #[test]
    fn does_not_offer_playwright_juggler() -> Result<(), Box<dyn std::error::Error>> {
        let error = build_firefox_automation_attachment(
            FirefoxAutomationProtocol::PlaywrightJuggler,
            "ws://127.0.0.1:9222/session/fixture",
            SecretRef::parse("numera-attachment:fixture")?,
        )
        .err()
        .ok_or("Juggler unexpectedly available")?;
        assert_eq!(error.code, ErrorCode::UnsupportedCapability);
        assert_eq!(
            error.message,
            "Native Playwright Juggler protocol is not built for this Firefox runtime; use webdriver_bi_di or webdriver_classic."
        );
        Ok(())
    }

    #[test]
    fn rejects_nonlocal_or_credentialed_urls_without_echoing_input() {
        for endpoint in [
            "ws://localhost:9222/session/fixture",
            "ws://127.0.0.2:9222/session/fixture",
            "ws://127.0.0.1:0/session/fixture",
            "ws://127.0.0.1:65536/session/fixture",
            "ws://127.0.0.1:9222/",
            "ws://user:fixture-secret@127.0.0.1:9222/session/fixture",
            "ws://127.0.0.1:9222/session/fixture#fixture-secret",
            "ws://127.0.0.1:9222/session/fixture?view=\tfull",
            "ws://127.0.0.1:9222/session/fixture?view=%XX",
        ] {
            assert!(
                validate_firefox_automation_url(endpoint)
                    .err()
                    .is_some_and(|error| {
                        error.code == ErrorCode::InvalidConfiguration
                            && !error.message.contains("fixture-secret")
                    })
            );
        }
        for key in [
            "token",
            "key",
            "aUtH",
            "secret",
            "password",
            "api_key",
            "access_token",
            "bearer",
            "credential",
            "session_token",
            "api%5Fkey",
            "t%6Fken",
        ] {
            let endpoint =
                format!("ws://127.0.0.1:9222/session/fixture?view=full&{key}=fixture-secret");
            assert!(validate_firefox_automation_url(&endpoint).is_err());
        }
    }
}
