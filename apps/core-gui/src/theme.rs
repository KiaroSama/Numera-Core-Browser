//! Numera Browser palette tokens, pre-parsed color cache, WCAG contrast checks, and styles.

use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::{ChromeThemeMode, ErrorCode};
use iced::{Color, Theme};
use serde::Deserialize;

use crate::state::error;
pub use crate::theme_styles::{
    badge_style, button_style, card_style, link_button_style, page_style, rail_style, raised_style,
    rule_style, scrollbar_style, titlebar_control_style, titlebar_style, toggle_knob_style,
    toggle_track_style, tooltip_style,
};

const TOKENS: &str = include_str!("../../../contracts/ncb-2/theme-tokens-v1.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedChromeMode {
    Dark,
    Light,
}

/// Pre-parsed RGBA colors cached once per palette load so frames never re-parse hex strings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedColors {
    pub bg_rail: Color,
    pub surface_page: Color,
    pub surface_panel: Color,
    pub surface_raised: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub border_strong: Color,
    pub border_subtle: Color,
    pub accent: Color,
    pub accent_strong: Color,
    pub state_ok: Color,
    pub state_warn: Color,
    pub state_error: Color,
    pub focus_ring: Color,
    pub primary_fg: Color,
    pub primary_bg: Color,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Danger,
    Ghost,
    Icon,
    NavActive,
    NavIdle,
    PillActive,
    PillIdle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Ok,
    Warn,
    Error,
    Accent,
    Neutral,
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
    let (resolved_mode, colors_map, expected_focus) = if dark {
        (ResolvedChromeMode::Dark, &tokens.dark, "#b7adff")
    } else {
        (ResolvedChromeMode::Light, &tokens.light, "#5b4be0")
    };
    let color_hex = |name: &str| -> Result<String, CoreError> {
        let key = tokens.semantic.get(name).map_or(name, String::as_str);
        let value = colors_map
            .get(key)
            .ok_or_else(|| invalid("A required theme color is missing."))?;
        parse_hex_color(value)?;
        Ok(value.clone())
    };
    let focus_ring_hex = color_hex("focus-ring")?;
    if tokens.schema_version != 1
        || tokens.token_revision.is_empty()
        || !tokens.policy.website_appearance_isolated
        || focus_ring_hex != expected_focus
    {
        return Err(invalid(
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

    let (primary_fg_hex, primary_bg_hex) = match resolved_mode {
        ResolvedChromeMode::Dark => ("#141720", accent.as_str()),
        ResolvedChromeMode::Light => ("#ffffff", accent_strong.as_str()),
    };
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
        primary_fg: parse_hex_color(primary_fg_hex)?,
        primary_bg: parse_hex_color(primary_bg_hex)?,
    };

    Ok(InkVioletPalette {
        token_revision: tokens.token_revision.clone(),
        resolved_mode,
        website_appearance_isolated: tokens.policy.website_appearance_isolated,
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

pub fn color_or(hex: &str, fallback: Color) -> Color {
    parse_hex_color(hex).unwrap_or(fallback)
}

pub fn with_alpha(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

pub fn primary_button_fg_hex(palette: &InkVioletPalette) -> &'static str {
    match palette.resolved_mode {
        ResolvedChromeMode::Dark => "#141720",
        ResolvedChromeMode::Light => "#ffffff",
    }
}

pub fn primary_button_bg_hex(palette: &InkVioletPalette) -> &str {
    match palette.resolved_mode {
        ResolvedChromeMode::Dark => &palette.accent,
        ResolvedChromeMode::Light => &palette.accent_strong,
    }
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
        ResolvedChromeMode::Dark => "Numera Dark",
        ResolvedChromeMode::Light => "Numera Light",
    };
    Ok(Theme::custom(
        name,
        iced::theme::Palette {
            background: palette.colors.surface_page,
            text: palette.colors.text_primary,
            primary: palette.colors.accent,
            success: palette.colors.state_ok,
            warning: palette.colors.state_warn,
            danger: palette.colors.state_error,
        },
    ))
}

fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::button;

    #[test]
    fn palettes_meet_wcag_aa_and_build_all_styles() -> Result<(), CoreError> {
        let dark = load_palette(ChromeThemeMode::Dark, false)?;
        let light = load_palette(ChromeThemeMode::Light, true)?;
        let sys_dark = load_palette(ChromeThemeMode::System, true)?;
        let sys_light = load_palette(ChromeThemeMode::System, false)?;
        assert_eq!(dark.resolved_mode, ResolvedChromeMode::Dark);
        assert_eq!(light.resolved_mode, ResolvedChromeMode::Light);
        assert_eq!(sys_dark.resolved_mode, ResolvedChromeMode::Dark);
        assert_eq!(sys_light.resolved_mode, ResolvedChromeMode::Light);
        assert_eq!(dark.token_revision, "1.1.0");

        for palette in [&dark, &light] {
            let iced_theme = to_iced_theme(palette)?;
            let _ = page_style(palette);
            let _ = rail_style(palette);
            let _ = card_style(palette);
            let _ = raised_style(palette);
            let _ = rule_style(palette);
            let _ = toggle_track_style(palette, true, false);
            let _ = toggle_track_style(palette, false, true);
            let _ = toggle_knob_style(palette, true);
            for bg in [
                &palette.surface_page,
                &palette.surface_panel,
                &palette.surface_raised,
                &palette.bg_rail,
            ] {
                assert!(contrast_ratio(&palette.text_primary, bg)? >= 4.5);
                assert!(contrast_ratio(&palette.text_secondary, bg)? >= 4.5);
                assert!(contrast_ratio(&palette.focus_ring_hex, bg)? >= 3.0);
            }
            assert!(
                contrast_ratio(
                    primary_button_fg_hex(palette),
                    primary_button_bg_hex(palette)
                )? >= 4.5
            );
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Danger,
                ButtonVariant::Ghost,
                ButtonVariant::Icon,
                ButtonVariant::NavActive,
                ButtonVariant::NavIdle,
                ButtonVariant::PillActive,
                ButtonVariant::PillIdle,
            ] {
                let focused_fn = button_style(palette, variant, true);
                let idle_fn = button_style(palette, variant, false);
                for status in [
                    button::Status::Active,
                    button::Status::Hovered,
                    button::Status::Pressed,
                    button::Status::Disabled,
                ] {
                    let _ = focused_fn(&iced_theme, status);
                    let _ = idle_fn(&iced_theme, status);
                }
            }
        }
        let fallback = Color::from_rgb8(1, 2, 3);
        assert_eq!(color_or("not-hex", fallback), fallback);
        assert_eq!(with_alpha(fallback, 0.5).a, 0.5);
        assert!(parse_hex_color("#zzz").is_err());
        Ok(())
    }
}
