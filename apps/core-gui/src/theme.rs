//! Ink-Violet theme tokens, WCAG contrast helpers, and iced 0.14 style builders.

use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::{ChromeThemeMode, ErrorCode};
use iced::{
    Border, Color, Shadow, Theme,
    widget::{button, container, rule},
};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Danger,
    Ghost,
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
    let (resolved_mode, colors, expected_focus) = if dark {
        (ResolvedChromeMode::Dark, &tokens.dark, "#B7ADFF")
    } else {
        (ResolvedChromeMode::Light, &tokens.light, "#5A48D6")
    };
    let color = |name: &str| -> Result<String, CoreError> {
        let key = tokens.semantic.get(name).map_or(name, String::as_str);
        let value = colors
            .get(key)
            .ok_or_else(|| invalid("A required theme color is missing."))?;
        parse_hex_color(value)?;
        Ok(value.clone())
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

pub fn color_or(hex: &str, fallback: Color) -> Color {
    parse_hex_color(hex).unwrap_or(fallback)
}

pub fn with_alpha(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

pub fn primary_button_fg_hex(palette: &InkVioletPalette) -> &'static str {
    match palette.resolved_mode {
        ResolvedChromeMode::Dark => "#171826",
        ResolvedChromeMode::Light => "#FFFFFF",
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

pub fn button_style(
    palette: &InkVioletPalette,
    variant: ButtonVariant,
    focused: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    let page = color_or(&palette.surface_page, Color::BLACK);
    let panel = color_or(&palette.surface_panel, Color::BLACK);
    let raised = color_or(&palette.surface_raised, panel);
    let rail = color_or(&palette.bg_rail, page);
    let tx1 = color_or(&palette.text_primary, Color::WHITE);
    let border_subtle = color_or(&palette.border_subtle, tx1);
    let border_strong = color_or(&palette.border_strong, tx1);
    let accent = color_or(&palette.accent, tx1);
    let primary_bg = color_or(primary_button_bg_hex(palette), accent);
    let primary_fg = color_or(primary_button_fg_hex(palette), Color::WHITE);
    let danger = color_or(&palette.state_error, Color::from_rgb8(229, 72, 77));
    let ring = color_or(&palette.focus_ring_hex, accent);
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;

    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, fg, border_color, border_w, radius) = match variant {
            ButtonVariant::Primary => {
                let hover_bg = if dark {
                    ring
                } else {
                    color_or("#4A3AC2", primary_bg)
                };
                (
                    Some(if hovered { hover_bg } else { primary_bg }),
                    primary_fg,
                    if focused { ring } else { primary_bg },
                    if focused { 2.0 } else { 1.0 },
                    8.0,
                )
            }
            ButtonVariant::Secondary => (
                Some(if hovered { raised } else { panel }),
                tx1,
                if focused { ring } else { border_strong },
                if focused { 2.0 } else { 1.0 },
                8.0,
            ),
            ButtonVariant::Danger => (
                Some(if hovered {
                    with_alpha(danger, 0.22)
                } else {
                    with_alpha(danger, 0.12)
                }),
                tx1,
                if focused { ring } else { danger },
                if focused { 2.0 } else { 1.0 },
                8.0,
            ),
            ButtonVariant::Ghost => (
                if hovered { Some(raised) } else { None },
                tx1,
                if focused { ring } else { Color::TRANSPARENT },
                if focused { 2.0 } else { 0.0 },
                6.0,
            ),
            ButtonVariant::NavActive => (
                Some(with_alpha(accent, if dark { 0.20 } else { 0.14 })),
                tx1,
                if focused { ring } else { accent },
                if focused { 2.0 } else { 1.0 },
                8.0,
            ),
            ButtonVariant::NavIdle => (
                Some(if hovered { raised } else { rail }),
                tx1,
                if focused { ring } else { Color::TRANSPARENT },
                if focused { 2.0 } else { 0.0 },
                8.0,
            ),
            ButtonVariant::PillActive => (
                Some(primary_bg),
                primary_fg,
                if focused { ring } else { primary_bg },
                if focused { 2.0 } else { 1.0 },
                18.0,
            ),
            ButtonVariant::PillIdle => (
                Some(if hovered { raised } else { panel }),
                tx1,
                if focused { ring } else { border_subtle },
                if focused { 2.0 } else { 1.0 },
                18.0,
            ),
        };
        button::Style {
            background: bg.map(Into::into),
            text_color: fg,
            border: Border {
                color: border_color,
                width: border_w,
                radius: radius.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

pub fn page_style(palette: &InkVioletPalette) -> container::Style {
    container::Style {
        background: Some(color_or(&palette.surface_page, Color::BLACK).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rail_style(palette: &InkVioletPalette) -> container::Style {
    container::Style {
        background: Some(color_or(&palette.bg_rail, Color::BLACK).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border {
            color: color_or(&palette.border_subtle, Color::TRANSPARENT),
            width: 1.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn card_style(palette: &InkVioletPalette) -> container::Style {
    container::Style {
        background: Some(color_or(&palette.surface_panel, Color::BLACK).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border {
            color: color_or(&palette.border_subtle, Color::TRANSPARENT),
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn raised_style(palette: &InkVioletPalette) -> container::Style {
    container::Style {
        background: Some(color_or(&palette.surface_raised, Color::BLACK).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border {
            color: color_or(&palette.border_strong, Color::TRANSPARENT),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn badge_style(palette: &InkVioletPalette, tone: BadgeTone) -> container::Style {
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;
    let tint = match tone {
        BadgeTone::Ok => color_or(&palette.state_ok, Color::from_rgb8(79, 224, 176)),
        BadgeTone::Warn => color_or(&palette.state_warn, Color::from_rgb8(242, 184, 75)),
        BadgeTone::Error => color_or(&palette.state_error, Color::from_rgb8(255, 107, 122)),
        BadgeTone::Accent => color_or(&palette.accent, Color::from_rgb8(139, 124, 255)),
        BadgeTone::Neutral => color_or(&palette.border_strong, Color::from_rgb8(120, 126, 145)),
    };
    let bg_alpha = if dark { 0.16 } else { 0.14 };
    container::Style {
        background: Some(with_alpha(tint, bg_alpha).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border {
            color: with_alpha(tint, 0.55),
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rule_style(palette: &InkVioletPalette) -> rule::Style {
    rule::Style {
        color: color_or(&palette.border_subtle, Color::from_rgb8(60, 66, 80)),
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_palettes_styles_and_color_helpers_work() -> Result<(), CoreError> {
        let dark = load_palette(ChromeThemeMode::Dark, false)?;
        let light = load_palette(ChromeThemeMode::Light, true)?;
        let sys_dark = load_palette(ChromeThemeMode::System, true)?;
        let sys_light = load_palette(ChromeThemeMode::System, false)?;
        assert_eq!(dark.resolved_mode, ResolvedChromeMode::Dark);
        assert_eq!(light.resolved_mode, ResolvedChromeMode::Light);
        assert_eq!(sys_dark.resolved_mode, ResolvedChromeMode::Dark);
        assert_eq!(sys_light.resolved_mode, ResolvedChromeMode::Light);

        for palette in [&dark, &light] {
            let iced_theme = to_iced_theme(palette)?;
            let _ = page_style(palette);
            let _ = rail_style(palette);
            let _ = card_style(palette);
            let _ = raised_style(palette);
            let _ = rule_style(palette);
            assert!(!primary_button_fg_hex(palette).is_empty());
            assert!(!primary_button_bg_hex(palette).is_empty());
            assert!(
                contrast_ratio(
                    primary_button_fg_hex(palette),
                    primary_button_bg_hex(palette)
                )? >= 4.5
            );
            for tone in [
                BadgeTone::Ok,
                BadgeTone::Warn,
                BadgeTone::Error,
                BadgeTone::Accent,
                BadgeTone::Neutral,
            ] {
                let _ = badge_style(palette, tone);
            }
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Danger,
                ButtonVariant::Ghost,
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
        assert!(parse_hex_color("123456").is_err());
        assert!(parse_hex_color("#1234").is_err());
        Ok(())
    }
}
