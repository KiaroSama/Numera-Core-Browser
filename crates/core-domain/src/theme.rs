//! Browser-chrome theme types aligned with Numera Browser and isolated from website identity.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Visual theme mode for the launcher and browser chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChromeThemeMode {
    Light,
    Dark,
    System,
}

/// Browser-chrome theme configuration shared across CLI, GUI, and Manager.
///
/// Mutating `ChromeTheme` MUST NEVER alter `WebsiteAppearance` (`prefers-color-scheme`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChromeTheme {
    pub token_revision: String,
    pub mode: ChromeThemeMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_color_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_avatar_id: Option<String>,
}

/// Independent website-visible color scheme preference (`prefers-color-scheme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WebsiteAppearance {
    Light,
    Dark,
    FollowProfileDefault,
}
