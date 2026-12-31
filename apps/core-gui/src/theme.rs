//! Ink-Violet / GoLogin Saturn palette tokens, WCAG contrast checks, and CSS token export.

use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::{ChromeThemeMode, ErrorCode};
use serde::Deserialize;

use crate::state::error;

const TOKENS: &str = include_str!("../../../contracts/ncb-2/theme-tokens-v1.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedChromeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// Pre-parsed RGB colors cached once per palette load.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedColors {
    pub bg_rail: RgbColor,
    pub surface_page: RgbColor,
    pub surface_panel: RgbColor,
    pub surface_raised: RgbColor,
    pub text_primary: RgbColor,
    pub text_secondary: RgbColor,
    pub border_strong: RgbColor,
    pub border_subtle: RgbColor,
    pub accent: RgbColor,
    pub accent_strong: RgbColor,
    pub state_ok: RgbColor,
    pub state_warn: RgbColor,
    pub state_error: RgbColor,
    pub focus_ring: RgbColor,
    pub primary_fg: RgbColor,
    pub primary_bg: RgbColor,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InkVioletPalette {
    pub token_revision: String,
    pub resolved_mode: ResolvedChromeMode,
    pub website_appearance_isolated: bool,
    pub bg_rail: String,
    pub surface_page: String,
    pub surface_panel: String,
    pub surface_raised: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub border_strong: String,
    pub border_subtle: String,
    pub accent: String,
    pub accent_strong: String,
    pub state_ok: String,
    pub state_warn: String,
    pub state_error: String,
    pub focus_ring_hex: String,
    pub colors: ResolvedColors,
}

#[derive(Deserialize)]
struct ThemeDocument {
    token_revision: String,
    themes: BTreeMap<String, ThemeRamp>,
}

#[derive(Deserialize)]
struct ThemeRamp {
    #[serde(rename = "bg-rail")]
    bg_rail: String,
    #[serde(rename = "surface-page")]
    surface_page: String,
    #[serde(rename = "surface-panel")]
    surface_panel: String,
    #[serde(rename = "surface-raised")]
    surface_raised: String,
    #[serde(rename = "text-primary")]
    text_primary: String,
    #[serde(rename = "text-secondary")]
    text_secondary: String,
    #[serde(rename = "border-strong")]
    border_strong: String,
    #[serde(rename = "border-subtle")]
    border_subtle: String,
    accent: String,
    #[serde(rename = "accent-strong")]
    accent_strong: String,
    #[serde(rename = "state-ok")]
    state_ok: String,
    #[serde(rename = "state-warn")]
    state_warn: String,
    #[serde(rename = "state-error")]
    state_error: String,
    #[serde(rename = "focus-ring")]
    focus_ring: String,
}

pub fn resolve_chrome_mode(mode: ChromeThemeMode, host_dark: bool) -> ResolvedChromeMode {
    match mode {
        ChromeThemeMode::System => {
            if host_dark {
                ResolvedChromeMode::Dark
            } else {
                ResolvedChromeMode::Light
            }
        }
        ChromeThemeMode::Dark => ResolvedChromeMode::Dark,
        ChromeThemeMode::Light => ResolvedChromeMode::Light,
    }
}

pub fn load_palette(mode: ResolvedChromeMode) -> Result<InkVioletPalette, CoreError> {
    let doc: ThemeDocument = serde_json::from_str(TOKENS).map_err(|_| {
        error(
            ErrorCode::InvalidConfiguration,
            "Theme token file cannot be parsed.",
        )
    })?;
    let key = match mode {
        ResolvedChromeMode::Dark => "dark",
        ResolvedChromeMode::Light => "light",
    };
    let ramp = doc.themes.get(key).ok_or_else(|| {
        error(
            ErrorCode::InvalidConfiguration,
            "Requested theme ramp is missing.",
        )
    })?;
    let primary_bg = match mode {
        ResolvedChromeMode::Dark => &ramp.accent_strong,
        ResolvedChromeMode::Light => &ramp.accent,
    };
    let primary_fg = "#ffffff";
    let colors = ResolvedColors {
        bg_rail: parse_hex_color(&ramp.bg_rail)?,
        surface_page: parse_hex_color(&ramp.surface_page)?,
        surface_panel: parse_hex_color(&ramp.surface_panel)?,
        surface_raised: parse_hex_color(&ramp.surface_raised)?,
        text_primary: parse_hex_color(&ramp.text_primary)?,
        text_secondary: parse_hex_color(&ramp.text_secondary)?,
        border_strong: parse_hex_color(&ramp.border_strong)?,
        border_subtle: parse_hex_color(&ramp.border_subtle)?,
        accent: parse_hex_color(&ramp.accent)?,
        accent_strong: parse_hex_color(&ramp.accent_strong)?,
        state_ok: parse_hex_color(&ramp.state_ok)?,
        state_warn: parse_hex_color(&ramp.state_warn)?,
        state_error: parse_hex_color(&ramp.state_error)?,
        focus_ring: parse_hex_color(&ramp.focus_ring)?,
        primary_fg: parse_hex_color(primary_fg)?,
        primary_bg: parse_hex_color(primary_bg)?,
    };
    Ok(InkVioletPalette {
        token_revision: doc.token_revision,
        resolved_mode: mode,
        website_appearance_isolated: true,
        bg_rail: ramp.bg_rail.clone(),
        surface_page: ramp.surface_page.clone(),
        surface_panel: ramp.surface_panel.clone(),
        surface_raised: ramp.surface_raised.clone(),
        text_primary: ramp.text_primary.clone(),
        text_secondary: ramp.text_secondary.clone(),
        border_strong: ramp.border_strong.clone(),
        border_subtle: ramp.border_subtle.clone(),
        accent: ramp.accent.clone(),
        accent_strong: ramp.accent_strong.clone(),
        state_ok: ramp.state_ok.clone(),
        state_warn: ramp.state_warn.clone(),
        state_error: ramp.state_error.clone(),
        focus_ring_hex: ramp.focus_ring.clone(),
        colors,
    })
}

pub fn primary_button_bg_hex(palette: &InkVioletPalette) -> &str {
    match palette.resolved_mode {
        ResolvedChromeMode::Dark => &palette.accent_strong,
        ResolvedChromeMode::Light => &palette.accent,
    }
}

pub fn primary_button_fg_hex(_palette: &InkVioletPalette) -> &str {
    "#ffffff"
}

pub fn to_tauri_theme(palette: &InkVioletPalette) -> Result<tauri::Theme, CoreError> {
    let _ = contrast_ratio(&palette.text_primary, &palette.surface_page)?;
    Ok(match palette.resolved_mode {
        ResolvedChromeMode::Dark => tauri::Theme::Dark,
        ResolvedChromeMode::Light => tauri::Theme::Light,
    })
}

pub fn parse_hex_color(hex: &str) -> Result<RgbColor, CoreError> {
    let raw = hex.strip_prefix('#').unwrap_or(hex);
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Theme token color must be a 6-digit hex value.",
        ));
    }
    let byte = |range: std::ops::Range<usize>| -> Result<f32, CoreError> {
        let value = u8::from_str_radix(&raw[range], 16).map_err(|_| {
            error(
                ErrorCode::InvalidConfiguration,
                "Theme token color contains invalid hex digits.",
            )
        })?;
        Ok(f32::from(value) / 255.0)
    };
    Ok(RgbColor {
        r: byte(0..2)?,
        g: byte(2..4)?,
        b: byte(4..6)?,
    })
}

pub fn contrast_ratio(fg: &str, bg: &str) -> Result<f64, CoreError> {
    let l1 = relative_luminance(fg)?;
    let l2 = relative_luminance(bg)?;
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Ok((hi + 0.05) / (lo + 0.05))
}

fn relative_luminance(hex: &str) -> Result<f64, CoreError> {
    let c = parse_hex_color(hex)?;
    let channel = |v: f32| -> f64 {
        let s = f64::from(v);
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok(0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b))
}
