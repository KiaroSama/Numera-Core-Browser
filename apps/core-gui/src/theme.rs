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
    schema_version: u32,
    token_revision: String,
    policy: ThemePolicy,
    dark: BTreeMap<String, String>,
    light: BTreeMap<String, String>,
    semantic: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ThemePolicy {
    website_appearance_isolated: bool,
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

fn parsed_theme_doc() -> Result<&'static ThemeDocument, CoreError> {
    static DOC: std::sync::OnceLock<Option<ThemeDocument>> = std::sync::OnceLock::new();
    DOC.get_or_init(|| serde_json::from_str(TOKENS).ok())
        .as_ref()
        .ok_or_else(|| {
            error(
                ErrorCode::InvalidConfiguration,
                "Theme token file cannot be parsed.",
            )
        })
}

pub fn load_palette(mode: ResolvedChromeMode) -> Result<InkVioletPalette, CoreError> {
    let doc = parsed_theme_doc()?;
    let (colors_map, expected_focus) = match mode {
        ResolvedChromeMode::Dark => (&doc.dark, "#b7adff"),
        ResolvedChromeMode::Light => (&doc.light, "#5b4be0"),
    };
    let color_hex = |name: &str| -> Result<String, CoreError> {
        let key = doc.semantic.get(name).map_or(name, String::as_str);
        let value = colors_map.get(key).ok_or_else(|| {
            error(
                ErrorCode::InvalidConfiguration,
                "A required theme color is missing.",
            )
        })?;
        parse_hex_color(value)?;
        Ok(value.clone())
    };
    let focus_ring_hex = color_hex("focus-ring")?;
    if doc.schema_version != 1
        || doc.token_revision.is_empty()
        || !doc.policy.website_appearance_isolated
        || focus_ring_hex != expected_focus
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Theme tokens do not match the Numera Browser palette contract.",
        ));
    }
    let bg_rail = color_hex("surface-rail")?;
    let surface_page = color_hex("surface-page")?;
    let surface_panel = color_hex("surface-panel")?;
    let surface_raised = color_hex("surface-raised")?;
    let text_primary = color_hex("text-primary")?;
    let text_secondary = color_hex("text-secondary")?;
    let border_strong = color_hex("border-strong")?;
    let border_subtle = color_hex("border-subtle")?;
    let accent = color_hex("accent")?;
    let accent_strong = color_hex("accent-strong")?;
    let state_ok = color_hex("state-ok")?;
    let state_warn = color_hex("state-warn")?;
    let state_error = color_hex("state-error")?;
    let primary_bg = match mode {
        ResolvedChromeMode::Dark => accent_strong.as_str(),
        ResolvedChromeMode::Light => accent.as_str(),
    };
    let primary_fg = "#ffffff";
    let colors = ResolvedColors {
        bg_rail: parse_hex_color(&bg_rail)?,
        surface_page: parse_hex_color(&surface_page)?,
        surface_panel: parse_hex_color(&surface_panel)?,
        surface_raised: parse_hex_color(&surface_raised)?,
        text_primary: parse_hex_color(&text_primary)?,
        text_secondary: parse_hex_color(&text_secondary)?,
        border_strong: parse_hex_color(&border_strong)?,
        border_subtle: parse_hex_color(&border_subtle)?,
        accent: parse_hex_color(&accent)?,
        accent_strong: parse_hex_color(&accent_strong)?,
        state_ok: parse_hex_color(&state_ok)?,
        state_warn: parse_hex_color(&state_warn)?,
        state_error: parse_hex_color(&state_error)?,
        focus_ring: parse_hex_color(&focus_ring_hex)?,
        primary_fg: parse_hex_color(primary_fg)?,
        primary_bg: parse_hex_color(primary_bg)?,
    };
    Ok(InkVioletPalette {
        token_revision: doc.token_revision.clone(),
        resolved_mode: mode,
        website_appearance_isolated: doc.policy.website_appearance_isolated,
        bg_rail,
        surface_page,
        surface_panel,
        surface_raised,
        text_primary,
        text_secondary,
        border_strong,
        border_subtle,
        accent,
        accent_strong,
        state_ok,
        state_warn,
        state_error,
        focus_ring_hex,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_contrast_and_tauri_theme_helpers_work() -> Result<(), CoreError> {
        assert_eq!(
            resolve_chrome_mode(ChromeThemeMode::System, true),
            ResolvedChromeMode::Dark
        );
        assert_eq!(
            resolve_chrome_mode(ChromeThemeMode::System, false),
            ResolvedChromeMode::Light
        );
        assert_eq!(
            resolve_chrome_mode(ChromeThemeMode::Dark, false),
            ResolvedChromeMode::Dark
        );
        assert_eq!(
            resolve_chrome_mode(ChromeThemeMode::Light, true),
            ResolvedChromeMode::Light
        );

        let dark = load_palette(ResolvedChromeMode::Dark)?;
        assert_eq!(primary_button_bg_hex(&dark), dark.accent_strong);
        assert_eq!(primary_button_fg_hex(&dark), "#ffffff");
        assert_eq!(to_tauri_theme(&dark)?, tauri::Theme::Dark);

        let light = load_palette(ResolvedChromeMode::Light)?;
        assert_eq!(primary_button_bg_hex(&light), light.accent);
        assert_eq!(to_tauri_theme(&light)?, tauri::Theme::Light);

        assert!(contrast_ratio(&dark.text_primary, &dark.surface_page)? >= 4.5);
        assert!(contrast_ratio(&light.text_primary, &light.surface_page)? >= 4.5);
        assert!(parse_hex_color("#fff").is_err());
        assert!(parse_hex_color("#zzzzzz").is_err());
        Ok(())
    }
}
