//! Firefox launch and native profile configuration.
#![forbid(unsafe_code)]

pub mod automation;
pub mod identity;
mod identity_parity;
pub mod launch;
pub mod mobile;
pub mod network;

pub use automation::{
    FirefoxAutomationAttachment, FirefoxAutomationProtocol, build_firefox_automation_attachment,
    validate_firefox_automation_url,
};
pub use identity::{FirefoxIdentityPrefs, build_firefox_identity_prefs};
pub use launch::{FirefoxLaunchSpec, build_firefox_launch_spec, validate_firefox_profile_dir};
pub use mobile::{
    FirefoxBidiOrientation, FirefoxBidiViewport, FirefoxMobilePolicy, build_firefox_mobile_policy,
};
pub use network::{FirefoxNetworkPrefs, build_firefox_network_prefs};

use std::{collections::BTreeMap, fmt::Write};

use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, RetryHint};
use serde::{Deserialize, Serialize};

pub const FIREFOX_PROFILE_FORMAT: &str = "firefox-v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirefoxBackendCapabilities {
    pub engine_family: EngineFamily,
    pub native_profile_format: String,
    pub supported_automation: Vec<String>,
    pub unsupported_automation: Vec<String>,
}

pub fn firefox_backend_capabilities() -> FirefoxBackendCapabilities {
    FirefoxBackendCapabilities {
        engine_family: EngineFamily::Firefox,
        native_profile_format: FIREFOX_PROFILE_FORMAT.into(),
        supported_automation: vec!["webdriver_bi_di".into(), "webdriver_classic".into()],
        unsupported_automation: vec!["playwright_juggler".into()],
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FirefoxPrefValue {
    Bool(bool),
    Int(i64),
    Str(String),
}

pub fn render_user_js(prefs: &BTreeMap<String, FirefoxPrefValue>) -> Result<String, CoreError> {
    let mut output = String::new();
    for (name, value) in prefs {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Invalid Firefox preference name.",
            ));
        }
        if matches!(value, FirefoxPrefValue::Str(text) if contains_line_break_or_control(text)) {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Firefox preference contains a control character or line break.",
            ));
        }
        let value = serde_json::to_string(value).map_err(|_| {
            core_error(
                ErrorCode::InvalidConfiguration,
                "Cannot encode Firefox preference.",
            )
        })?;
        writeln!(output, "user_pref(\"{name}\", {value});").map_err(|_| {
            core_error(
                ErrorCode::InvalidConfiguration,
                "Cannot render Firefox preference.",
            )
        })?;
    }
    Ok(output)
}

pub(crate) fn contains_line_break_or_control(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

pub(crate) fn core_error(code: ErrorCode, message: impl Into<String>) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}
