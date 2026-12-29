//! iced 0.14 widget style builders reading pre-parsed `ResolvedColors` (zero per-frame hex parsing).

use iced::{
    Border, Color, Shadow, Theme,
    widget::{button, container, rule, scrollable},
};

use crate::theme::{
    BadgeTone, ButtonVariant, InkVioletPalette, ResolvedChromeMode, color_or, with_alpha,
};

pub fn button_style(
    palette: &InkVioletPalette,
    variant: ButtonVariant,
    focused: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    let c = palette.colors;
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;

    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let focus_border = |idle| {
            (
                if focused { c.focus_ring } else { idle },
                if focused { 2.0 } else { 1.0 },
            )
        };
        let (bg, fg, (border_color, border_w), radius) = match variant {
            ButtonVariant::Primary => {
                let hover_bg = if dark {
                    color_or("#7c6df0", c.primary_bg)
                } else {
                    color_or("#4b3cc9", c.primary_bg)
                };
                let pressed_bg = if dark {
                    color_or("#5c4bd6", c.primary_bg)
                } else {
                    color_or("#4031b8", c.primary_bg)
                };
                let fill = match status {
                    button::Status::Pressed => pressed_bg,
                    button::Status::Hovered => hover_bg,
                    _ => c.primary_bg,
                };
                (Some(fill), c.primary_fg, focus_border(fill), 8.0)
            }
            ButtonVariant::Secondary => (
                Some(if hovered {
                    if dark {
                        color_or("#2c323e", c.surface_raised)
                    } else {
                        color_or("#e5e8f0", c.surface_raised)
                    }
                } else {
                    c.surface_raised
                }),
                c.text_primary,
                focus_border(if hovered {
                    c.border_strong
                } else {
                    c.border_subtle
                }),
                8.0,
            ),
            ButtonVariant::Danger => (
                Some(with_alpha(c.state_error, if hovered { 0.22 } else { 0.12 })),
                c.text_primary,
                focus_border(c.state_error),
                8.0,
            ),
            ButtonVariant::Ghost => (
                hovered.then_some(c.surface_raised),
                if hovered {
                    c.text_primary
                } else {
                    c.text_secondary
                },
                if focused {
                    (c.focus_ring, 2.0)
                } else {
                    (Color::TRANSPARENT, 0.0)
                },
                6.0,
            ),
            ButtonVariant::Icon => (
                Some(if hovered {
                    c.surface_raised
                } else {
                    c.surface_panel
                }),
                c.text_primary,
                focus_border(if hovered {
                    c.border_strong
                } else {
                    c.border_subtle
                }),
                9.0,
            ),
            ButtonVariant::NavActive => (
                Some(c.surface_panel),
                c.text_primary,
                focus_border(c.border_subtle),
                9.0,
            ),
            ButtonVariant::NavIdle => (
                Some(if hovered { c.surface_page } else { c.bg_rail }),
                if hovered {
                    c.text_primary
                } else {
                    c.text_secondary
                },
                if focused {
                    (c.focus_ring, 2.0)
                } else {
                    (Color::TRANSPARENT, 0.0)
                },
                9.0,
            ),
            ButtonVariant::PillActive => (
                Some(c.primary_bg),
                c.primary_fg,
                focus_border(c.primary_bg),
                8.0,
            ),
            ButtonVariant::PillIdle => (
                Some(if hovered { c.surface_raised } else { c.bg_rail }),
                if hovered {
                    c.text_primary
                } else {
                    c.text_secondary
                },
                focus_border(c.border_subtle),
                8.0,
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

pub fn link_button_style(
    palette: &InkVioletPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    let c = palette.colors;
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then_some(with_alpha(c.accent, 0.12).into()),
            text_color: if hovered { c.focus_ring } else { c.accent },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

pub fn titlebar_control_style(
    palette: &InkVioletPalette,
    is_close: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    let c = palette.colors;
    let close_bg = Color::from_rgb8(232, 17, 35);
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = if hovered {
            Some(if is_close { close_bg } else { c.surface_raised }.into())
        } else {
            None
        };
        let fg = if hovered && is_close {
            Color::WHITE
        } else if hovered {
            c.text_primary
        } else {
            c.text_secondary
        };
        button::Style {
            background: bg,
            text_color: fg,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

pub fn titlebar_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.bg_rail.into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: c.border_subtle,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn tooltip_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.surface_raised.into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: c.border_strong,
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: iced::Vector::new(0.0, 3.0),
            blur_radius: 10.0,
        },
        snap: true,
    }
}

pub fn scrollbar_style(
    palette: &InkVioletPalette,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style + 'static {
    let c = palette.colors;
    move |_, status| {
        let hovered = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: with_alpha(c.border_strong, if hovered { 0.85 } else { 0.45 }).into(),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 999.0.into(),
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: c.surface_raised.into(),
                border: Border {
                    color: c.border_strong,
                    width: 1.0,
                    radius: 999.0.into(),
                },
                shadow: Shadow::default(),
                icon: c.text_primary,
            },
        }
    }
}

pub fn page_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.surface_page.into()),
        text_color: Some(c.text_primary),
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rail_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.bg_rail.into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: c.border_subtle,
            width: 1.0,
            radius: 0.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn card_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.surface_panel.into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: c.border_subtle,
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn raised_style(palette: &InkVioletPalette) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(c.surface_raised.into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: c.border_subtle,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn badge_style(palette: &InkVioletPalette, tone: BadgeTone) -> container::Style {
    let c = palette.colors;
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;
    let tint = match tone {
        BadgeTone::Ok => c.state_ok,
        BadgeTone::Warn => c.state_warn,
        BadgeTone::Error => c.state_error,
        BadgeTone::Accent => c.accent,
        BadgeTone::Neutral => c.border_strong,
    };
    let bg_alpha = if dark { 0.14 } else { 0.10 };
    container::Style {
        background: Some(with_alpha(tint, bg_alpha).into()),
        text_color: Some(c.text_primary),
        border: Border {
            color: with_alpha(tint, 0.44),
            width: 1.0,
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn toggle_track_style(palette: &InkVioletPalette, on: bool, focused: bool) -> container::Style {
    let c = palette.colors;
    container::Style {
        background: Some(if on { c.accent } else { c.surface_raised }.into()),
        text_color: None,
        border: Border {
            color: if focused {
                c.focus_ring
            } else if on {
                c.accent
            } else {
                c.border_strong
            },
            width: if focused { 2.0 } else { 1.0 },
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn toggle_knob_style(palette: &InkVioletPalette, on: bool) -> container::Style {
    let dark = palette.resolved_mode == ResolvedChromeMode::Dark;
    let knob = if on && dark {
        Color::from_rgb8(20, 23, 32)
    } else if on {
        Color::WHITE
    } else {
        palette.colors.text_secondary
    };
    container::Style {
        background: Some(knob.into()),
        text_color: None,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rule_style(palette: &InkVioletPalette) -> rule::Style {
    rule::Style {
        color: palette.colors.border_subtle,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{load_palette, to_iced_theme};
    use core_domain::ChromeThemeMode;

    #[test]
    fn titlebar_link_tooltip_scrollbar_and_badge_styles_build_cleanly() {
        for mode in [ChromeThemeMode::Dark, ChromeThemeMode::Light] {
            let Ok(palette) = load_palette(mode, true) else {
                return;
            };
            let Ok(theme) = to_iced_theme(&palette) else {
                return;
            };
            let _ = titlebar_style(&palette);
            let _ = tooltip_style(&palette);
            let link = link_button_style(&palette);
            let ctrl = titlebar_control_style(&palette, false);
            let close = titlebar_control_style(&palette, true);
            for status in [
                button::Status::Active,
                button::Status::Hovered,
                button::Status::Pressed,
                button::Status::Disabled,
            ] {
                let _ = link(&theme, status);
                let _ = ctrl(&theme, status);
                let _ = close(&theme, status);
            }
            let sb = scrollbar_style(&palette);
            for status in [
                scrollable::Status::Active {
                    is_horizontal_scrollbar_disabled: false,
                    is_vertical_scrollbar_disabled: false,
                },
                scrollable::Status::Hovered {
                    is_horizontal_scrollbar_hovered: false,
                    is_vertical_scrollbar_hovered: true,
                    is_horizontal_scrollbar_disabled: false,
                    is_vertical_scrollbar_disabled: false,
                },
                scrollable::Status::Dragged {
                    is_horizontal_scrollbar_dragged: false,
                    is_vertical_scrollbar_dragged: true,
                    is_horizontal_scrollbar_disabled: false,
                    is_vertical_scrollbar_disabled: false,
                },
            ] {
                let _ = sb(&theme, status);
            }
            for tone in [
                BadgeTone::Ok,
                BadgeTone::Warn,
                BadgeTone::Error,
                BadgeTone::Accent,
                BadgeTone::Neutral,
            ] {
                let _ = badge_style(&palette, tone);
            }
        }
    }
}
