//! iced 0.14 widget style builders for the Numera Browser palette.

use iced::{
    Border, Color, Shadow, Theme,
    widget::{button, container, rule},
};

use crate::theme::{
    BadgeTone, ButtonVariant, InkVioletPalette, ResolvedChromeMode, color_or,
    primary_button_bg_hex, primary_button_fg_hex, with_alpha,
};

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
    let danger = color_or(&palette.state_error, Color::from_rgb8(255, 107, 122));
    let ring = color_or(&palette.focus_ring_hex, accent);
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;

    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let focus_border = |idle| {
            (
                if focused { ring } else { idle },
                if focused { 2.0 } else { 1.0 },
            )
        };
        let (bg, fg, (border_color, border_w), radius) = match variant {
            ButtonVariant::Primary => {
                let hover_bg = if dark {
                    ring
                } else {
                    color_or("#4b3cc9", primary_bg)
                };
                (
                    Some(if hovered { hover_bg } else { primary_bg }),
                    primary_fg,
                    focus_border(primary_bg),
                    8.0,
                )
            }
            ButtonVariant::Secondary => (
                Some(if hovered { raised } else { panel }),
                tx1,
                focus_border(border_strong),
                8.0,
            ),
            ButtonVariant::Danger => (
                Some(with_alpha(danger, if hovered { 0.22 } else { 0.12 })),
                tx1,
                focus_border(danger),
                8.0,
            ),
            ButtonVariant::Ghost => (
                hovered.then_some(raised),
                tx1,
                if focused {
                    (ring, 2.0)
                } else {
                    (Color::TRANSPARENT, 0.0)
                },
                6.0,
            ),
            ButtonVariant::Icon => (
                Some(if hovered { raised } else { panel }),
                tx1,
                focus_border(border_subtle),
                8.0,
            ),
            ButtonVariant::NavActive => (
                Some(with_alpha(accent, if dark { 0.16 } else { 0.11 })),
                tx1,
                focus_border(with_alpha(accent, 0.45)),
                8.0,
            ),
            ButtonVariant::NavIdle => (
                Some(if hovered { raised } else { rail }),
                tx1,
                if focused {
                    (ring, 2.0)
                } else {
                    (Color::TRANSPARENT, 0.0)
                },
                8.0,
            ),
            ButtonVariant::PillActive => {
                (Some(primary_bg), primary_fg, focus_border(primary_bg), 18.0)
            }
            ButtonVariant::PillIdle => (
                Some(if hovered { raised } else { panel }),
                tx1,
                focus_border(border_subtle),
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
            color: color_or(&palette.border_subtle, Color::TRANSPARENT),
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
        BadgeTone::Ok => color_or(&palette.state_ok, Color::from_rgb8(52, 211, 153)),
        BadgeTone::Warn => color_or(&palette.state_warn, Color::from_rgb8(245, 185, 66)),
        BadgeTone::Error => color_or(&palette.state_error, Color::from_rgb8(255, 107, 122)),
        BadgeTone::Accent => color_or(&palette.accent, Color::from_rgb8(139, 124, 255)),
        BadgeTone::Neutral => color_or(&palette.border_strong, Color::from_rgb8(92, 102, 125)),
    };
    let bg_alpha = if dark { 0.14 } else { 0.11 };
    container::Style {
        background: Some(with_alpha(tint, bg_alpha).into()),
        text_color: Some(color_or(&palette.text_primary, Color::WHITE)),
        border: Border {
            color: with_alpha(tint, 0.48),
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rule_style(palette: &InkVioletPalette) -> rule::Style {
    rule::Style {
        color: color_or(&palette.border_subtle, Color::from_rgb8(38, 44, 58)),
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}
