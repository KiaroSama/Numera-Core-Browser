use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::{ChromeThemeMode, ErrorCode};
use iced::{Color, Theme};
use serde::Deserialize;

use crate::error;

const TOKENS: &str = include_str!("../../../contracts/ncb-2/theme-tokens-v1.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedChromeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
}

#[derive(Deserialize)]
struct Tokens {
    schema_version: u32,
    token_revision: String,
    policy: Policy,
    dark: BTreeMap<String, String>,
    light: BTreeMap<String, String>,
    semantic: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Policy {
    website_appearance_isolated: bool,
}

pub fn load_palette(mode: ChromeThemeMode, host_dark: bool) -> Result<InkVioletPalette, CoreError> {
    let tokens: Tokens =
        serde_json::from_str(TOKENS).map_err(|_| invalid("Theme tokens are invalid."))?;
    let dark = match mode {
        ChromeThemeMode::Dark => true,
        ChromeThemeMode::Light => false,
        ChromeThemeMode::System => host_dark,
    };
    let (resolved_mode, colors, expected_focus) = if dark {
        (ResolvedChromeMode::Dark, &tokens.dark, "#B7ADFF")
    } else {
        (ResolvedChromeMode::Light, &tokens.light, "#5A48D6")
    };
    let color = |name: &str| -> Result<String, CoreError> {
        let key = tokens.semantic.get(name).map_or(name, String::as_str);
        let color = colors
            .get(key)
            .ok_or_else(|| invalid("A required theme color is missing."))?;
        parse_hex_color(color)?;
        Ok(color.clone())
    };
    let focus_ring_hex = color("focus-ring")?;
    if tokens.schema_version != 1
        || tokens.token_revision.is_empty()
        || !tokens.policy.website_appearance_isolated
        || focus_ring_hex != expected_focus
    {
        return Err(invalid(
            "Theme tokens do not match the Ink-Violet contract.",
        ));
    }
    Ok(InkVioletPalette {
        token_revision: tokens.token_revision.clone(),
        resolved_mode,
        website_appearance_isolated: tokens.policy.website_appearance_isolated,
        bg_rail: color("surface-rail")?,
        surface_page: color("surface-page")?,
        surface_panel: color("surface-panel")?,
        surface_raised: color("surface-raised")?,
        text_primary: color("text-primary")?,
        text_secondary: color("text-secondary")?,
        border_strong: color("border-strong")?,
        border_subtle: color("border-subtle")?,
        accent: color("accent")?,
        accent_strong: color("accent-strong")?,
        state_ok: color("state-ok")?,
        state_warn: color("state-warn")?,
        state_error: color("state-error")?,
        focus_ring_hex,
    })
}

fn rgb(hex: &str) -> Result<[u8; 3], CoreError> {
    let raw = hex
        .strip_prefix('#')
        .filter(|raw| raw.len() == 6 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| invalid("Expected a theme color in #RRGGBB format."))?;
    let value = u32::from_str_radix(raw, 16).map_err(|_| invalid("Invalid theme color."))?;
    let [_, red, green, blue] = value.to_be_bytes();
    Ok([red, green, blue])
}

pub fn parse_hex_color(hex: &str) -> Result<Color, CoreError> {
    let [r, g, b] = rgb(hex)?;
    Ok(Color::from_rgb8(r, g, b))
}

pub fn contrast_ratio(fg_hex: &str, bg_hex: &str) -> Result<f64, CoreError> {
    let luminance = |[r, g, b]: [u8; 3]| {
        let linear = |channel| {
            let srgb = f64::from(channel) / 255.0;
            if srgb <= 0.04045 {
                srgb / 12.92
            } else {
                ((srgb + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    };
    let fg = luminance(rgb(fg_hex)?);
    let bg = luminance(rgb(bg_hex)?);
    Ok((fg.max(bg) + 0.05) / (fg.min(bg) + 0.05))
}

pub fn to_iced_theme(palette: &InkVioletPalette) -> Result<Theme, CoreError> {
    let name = match palette.resolved_mode {
        ResolvedChromeMode::Dark => "Ink-Violet Dark",
        ResolvedChromeMode::Light => "Ink-Violet Light",
    };
    Ok(Theme::custom(
        name,
        iced::theme::Palette {
            background: parse_hex_color(&palette.surface_page)?,
            text: parse_hex_color(&palette.text_primary)?,
            primary: parse_hex_color(&palette.accent)?,
            success: parse_hex_color(&palette.state_ok)?,
            warning: parse_hex_color(&palette.state_warn)?,
            danger: parse_hex_color(&palette.state_error)?,
        },
    ))
}

fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}
