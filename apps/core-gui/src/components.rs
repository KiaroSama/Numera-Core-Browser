//! Reusable accessible UI widgets with scaled OFL typography, optical centering, and hover tooltips.

use iced::{
    Alignment, Border, Color, Element, Length, Shadow,
    widget::{Row, button, container, row, rule, space, text, tooltip},
};

use crate::{
    LauncherMessage,
    fonts::{FONT_DISPLAY, FONT_DISPLAY_MEDIUM, FONT_MONO_MEDIUM, FONT_UI, FONT_UI_MEDIUM},
    icons::{EXTERNAL_LINK_SVG, tinted_icon},
    theme::{
        BadgeTone, ButtonVariant, InkVioletPalette, badge_style, button_style, card_style,
        link_button_style, rule_style, toggle_knob_style, toggle_track_style, tooltip_style,
    },
};

/// Scale a logical font or control dimension by the active UI font scale (`0.85..=1.30`).
#[must_use]
pub fn sc(base: f32, scale: f32) -> f32 {
    (base * scale).max(8.0)
}

/// Format a byte count into a compact human-readable binary unit (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MIB {
        format!("{:.1} KiB", value / KIB)
    } else if value < MIB * KIB {
        format!("{:.1} MiB", value / MIB)
    } else {
        format!("{:.2} GiB", value / (MIB * KIB))
    }
}

pub fn ui_text<'a>(content: impl Into<String>) -> iced::widget::Text<'a> {
    text(content.into()).font(FONT_UI).line_height(1.4)
}

pub fn ui_medium<'a>(content: impl Into<String>) -> iced::widget::Text<'a> {
    text(content.into()).font(FONT_UI_MEDIUM).line_height(1.3)
}

pub fn heading_text<'a>(content: impl Into<String>, size: f32) -> iced::widget::Text<'a> {
    text(content.into()).font(FONT_DISPLAY).size(size)
}

pub fn card_title<'a>(content: impl Into<String>, scale: f32) -> iced::widget::Text<'a> {
    text(content.into())
        .font(FONT_DISPLAY_MEDIUM)
        .size(sc(15.0, scale))
}

pub fn mono_text<'a>(
    palette: &InkVioletPalette,
    content: impl Into<String>,
    size: f32,
) -> iced::widget::Text<'a> {
    text(content.into())
        .font(FONT_MONO_MEDIUM)
        .size(size)
        .color(palette.colors.text_secondary)
}

pub fn muted_text<'a>(
    palette: &InkVioletPalette,
    content: impl Into<String>,
    scale: f32,
) -> iced::widget::Text<'a> {
    ui_text(content)
        .size(sc(13.0, scale))
        .color(palette.colors.text_secondary)
}

/// Delayed hover-only tooltip (550 ms) styled to the active palette.
/// Use strictly on icon-only, symbolic, or collapsed controls — never on already-labeled controls.
pub fn with_tooltip<'a>(
    palette: &InkVioletPalette,
    content: impl Into<Element<'a, LauncherMessage>>,
    tip: impl Into<String>,
    position: tooltip::Position,
) -> Element<'a, LauncherMessage> {
    let style = tooltip_style(palette);
    tooltip(
        content,
        container(ui_text(tip).size(12.0))
            .padding([6, 10])
            .style(move |_| style),
        position,
    )
    .delay(std::time::Duration::from_millis(550))
    .gap(6)
    .into()
}

/// Optically centered button with `line_height(1.0)` inside a full-height centered box.
pub fn styled_button<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    message: LauncherMessage,
    variant: ButtonVariant,
    focused: bool,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let centered = container(
        text(label.into())
            .font(FONT_UI_MEDIUM)
            .size(sc(13.0, scale))
            .line_height(1.15)
            .wrapping(iced::widget::text::Wrapping::None)
            .align_y(iced::alignment::Vertical::Center),
    )
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center);
    button(centered)
        .on_press(message)
        .padding([0, 16])
        .height(sc(36.0, scale))
        .style(button_style(palette, variant, focused))
        .into()
}

/// Optically centered pill chip (fixes vertical text offset inside purple active chips).
pub fn compact_chip<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    message: LauncherMessage,
    active: bool,
    focused: bool,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let variant = if active {
        ButtonVariant::PillActive
    } else {
        ButtonVariant::PillIdle
    };
    let centered = container(
        text(label.into())
            .font(FONT_UI_MEDIUM)
            .size(sc(12.5, scale))
            .line_height(1.0)
            .wrapping(iced::widget::text::Wrapping::None)
            .align_y(iced::alignment::Vertical::Center),
    )
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center);
    button(centered)
        .on_press(message)
        .padding([0, 13])
        .height(sc(32.0, scale))
        .style(button_style(palette, variant, focused))
        .into()
}

/// Accessible pill toggle switch (40x22 track + circular knob: ON = RIGHT, OFF = LEFT).
pub fn toggle_switch<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    on: bool,
    message: LauncherMessage,
    focused: bool,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let track_style = toggle_track_style(palette, on, focused);
    let knob_style = toggle_knob_style(palette, on);
    let knob = container(space())
        .width(16)
        .height(16)
        .style(move |_| knob_style);
    // Explicit spacer ensures the thumb sits flush RIGHT when ON and flush LEFT when OFF.
    let track_row = if on {
        row![space().width(Length::Fill), knob]
    } else {
        row![knob, space().width(Length::Fill)]
    }
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(Alignment::Center);
    let track = container(track_row)
        .width(40)
        .height(22)
        .padding(3)
        .align_y(Alignment::Center)
        .style(move |_| track_style);

    let text_primary = palette.colors.text_primary;
    button(
        row![
            track,
            ui_medium(label).size(sc(12.5, scale)).line_height(1.0)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .on_press(message)
    .padding([4, 6])
    .style(move |_, _| button::Style {
        background: None,
        text_color: text_primary,
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    })
    .into()
}

/// Larger 40x40 square icon button with 21 px crisp vector icon and hover tooltip.
pub fn icon_button<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    tip: &'static str,
    message: LauncherMessage,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let fg = palette.colors.text_primary;
    let btn = button(
        container(tinted_icon(icon_svg, 21.0, fg))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .padding(0)
    .width(40)
    .height(40)
    .style(button_style(palette, ButtonVariant::Icon, focused));
    with_tooltip(palette, btn, tip, tooltip::Position::Bottom)
}

/// Interactive clickable link opening an allowlisted URL in the default browser.
pub fn link_button<'a>(
    palette: &InkVioletPalette,
    label: &'static str,
    url: &'static str,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let accent = palette.colors.accent;
    let content = row![
        text(label)
            .font(FONT_UI_MEDIUM)
            .size(sc(12.5, scale))
            .line_height(1.0),
        text(url)
            .font(FONT_MONO_MEDIUM)
            .size(sc(11.5, scale))
            .line_height(1.0)
            .color(palette.colors.text_secondary),
        tinted_icon(EXTERNAL_LINK_SVG, sc(13.0, scale), accent),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    button(content)
        .on_press(LauncherMessage::OpenExternalUrl(url.to_owned()))
        .padding([6, 8])
        .style(link_button_style(palette))
        .into()
}

#[allow(clippy::too_many_arguments)]
pub fn nav_button<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    label: impl Into<String>,
    tip: &'static str,
    message: LauncherMessage,
    active: bool,
    focused: bool,
    collapsed: bool,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let variant = if active {
        ButtonVariant::NavActive
    } else {
        ButtonVariant::NavIdle
    };
    let icon_color = if active {
        palette.colors.accent
    } else {
        palette.colors.text_secondary
    };
    let accent_color = palette.colors.accent;
    let bar = container(space())
        .width(3)
        .height(18)
        .style(move |_| container::Style {
            background: active.then_some(accent_color.into()),
            border: Border {
                radius: 2.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
    let inner: Element<'a, LauncherMessage> = if collapsed {
        container(tinted_icon(icon_svg, 18.0, icon_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
    } else {
        container(
            row![
                bar,
                tinted_icon(icon_svg, sc(17.0, scale), icon_color),
                text(label.into())
                    .font(FONT_UI_MEDIUM)
                    .size(sc(13.5, scale))
                    .line_height(1.0)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .align_y(iced::alignment::Vertical::Center)
                    .width(Length::Fill),
            ]
            .spacing(10)
            .height(Length::Fill)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .into()
    };
    let btn = button(inner)
        .on_press(message)
        .padding(if collapsed { [0, 0] } else { [0, 10] })
        .width(Length::Fill)
        .height(sc(38.0, scale))
        .style(button_style(palette, variant, focused));
    // Only show hover tooltip when sidebar is collapsed to icon-only rail.
    if collapsed {
        with_tooltip(palette, btn, tip, tooltip::Position::Right)
    } else {
        btn.into()
    }
}

pub fn badge_pill<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    tone: BadgeTone,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(
        text(label.into())
            .font(FONT_UI_MEDIUM)
            .size(sc(11.5, scale))
            .line_height(1.15)
            .wrapping(iced::widget::text::Wrapping::None)
            .align_y(iced::alignment::Vertical::Center),
    )
    .height(sc(24.0, scale))
    .padding([0, 10])
    .align_y(Alignment::Center)
    .style(move |_| style)
    .into()
}

pub fn icon_badge_pill<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    icon_color: Color,
    label: impl Into<String>,
    tone: BadgeTone,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(
        row![
            tinted_icon(icon_svg, sc(13.0, scale), icon_color),
            text(label.into())
                .font(FONT_UI_MEDIUM)
                .size(sc(11.5, scale))
                .line_height(1.15)
                .wrapping(iced::widget::text::Wrapping::None)
                .align_y(iced::alignment::Vertical::Center),
        ]
        .spacing(6)
        .height(Length::Fill)
        .align_y(Alignment::Center),
    )
    .height(sc(24.0, scale))
    .padding([0, 10])
    .align_y(Alignment::Center)
    .style(move |_| style)
    .into()
}

pub fn mono_badge<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    tone: BadgeTone,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(
        text(label.into())
            .font(FONT_MONO_MEDIUM)
            .size(sc(11.0, scale))
            .line_height(1.15)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(palette.colors.text_primary)
            .align_y(iced::alignment::Vertical::Center),
    )
    .height(sc(24.0, scale))
    .padding([0, 10])
    .align_y(Alignment::Center)
    .style(move |_| style)
    .into()
}

pub fn status_dot<'a>(color: Color, size: f32) -> Element<'a, LauncherMessage> {
    container(space())
        .width(size)
        .height(size)
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: Border {
                radius: 999.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

pub fn card_frame<'a>(
    palette: &InkVioletPalette,
    content: impl Into<Element<'a, LauncherMessage>>,
) -> Element<'a, LauncherMessage> {
    let style = card_style(palette);
    container(content)
        .width(Length::Fill)
        .padding(18)
        .style(move |_| style)
        .into()
}

pub fn empty_state_card<'a>(
    palette: &InkVioletPalette,
    title: impl Into<String>,
    body: impl Into<String>,
    scale: f32,
) -> Element<'a, LauncherMessage> {
    card_frame(
        palette,
        iced::widget::column![
            card_title(title, scale),
            muted_text(palette, body, scale).width(Length::Fill),
        ]
        .spacing(6)
        .width(Length::Fill),
    )
}

pub fn divider<'a>(palette: &InkVioletPalette) -> Element<'a, LauncherMessage> {
    let style = rule_style(palette);
    rule::horizontal(1).style(move |_| style).into()
}

pub fn hrow<'a>(
    spacing: f32,
    items: Vec<Element<'a, LauncherMessage>>,
) -> Row<'a, LauncherMessage> {
    row(items).spacing(spacing).align_y(Alignment::Center)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::load_palette;
    use core_domain::ChromeThemeMode;

    #[test]
    fn toggle_switch_and_nav_button_construct_both_states() {
        let Ok(palette) = load_palette(ChromeThemeMode::Dark, true) else {
            return;
        };
        let _ = toggle_switch(
            &palette,
            "On",
            true,
            LauncherMessage::ToggleSidebar,
            false,
            1.0,
        );
        let _ = toggle_switch(
            &palette,
            "Off",
            false,
            LauncherMessage::ToggleSidebar,
            true,
            1.0,
        );
        let _ = nav_button(
            &palette,
            crate::icons::NAV_RUNTIME_SVG,
            "Runtime",
            "Runtime",
            LauncherMessage::ToggleSidebar,
            true,
            false,
            false,
            1.0,
        );
        let _ = nav_button(
            &palette,
            crate::icons::NAV_RUNTIME_SVG,
            "Runtime",
            "Runtime",
            LauncherMessage::ToggleSidebar,
            false,
            true,
            true,
            1.0,
        );
        let _ = link_button(&palette, "Docs", "https://github.com/KiaroSama", 1.0);
        let _ = badge_pill(&palette, "Ready", BadgeTone::Ok, 1.0);
        let _ = mono_badge(&palette, "v0.8.1", BadgeTone::Accent, 1.0);
        let _ = icon_badge_pill(
            &palette,
            crate::icons::SHIELD_ICON_SVG,
            palette.colors.state_ok,
            "TUF v1.0.37",
            BadgeTone::Ok,
            1.0,
        );
    }
}
