//! Reusable accessible UI widgets using bundled Inter / Space Grotesk / JetBrains Mono fonts.

use iced::{
    Alignment, Border, Color, Element, Length, Shadow,
    widget::{Row, button, container, row, rule, space, text},
};

use crate::{
    LauncherMessage,
    fonts::{FONT_DISPLAY, FONT_DISPLAY_MEDIUM, FONT_MONO_MEDIUM, FONT_UI, FONT_UI_MEDIUM},
    icons::tinted_icon,
    theme::{
        BadgeTone, ButtonVariant, InkVioletPalette, badge_style, button_style, card_style,
        rule_style, toggle_knob_style, toggle_track_style,
    },
};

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
    text(content.into()).font(FONT_UI_MEDIUM).line_height(1.35)
}

pub fn heading_text<'a>(content: impl Into<String>, size: f32) -> iced::widget::Text<'a> {
    text(content.into()).font(FONT_DISPLAY).size(size)
}

pub fn card_title<'a>(content: impl Into<String>) -> iced::widget::Text<'a> {
    text(content.into()).font(FONT_DISPLAY_MEDIUM).size(15)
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
) -> iced::widget::Text<'a> {
    ui_text(content)
        .size(13)
        .color(palette.colors.text_secondary)
}

pub fn styled_button<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    message: LauncherMessage,
    variant: ButtonVariant,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    button(
        ui_medium(label)
            .size(13)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .on_press(message)
    .padding([8, 12])
    .height(36)
    .style(button_style(palette, variant, focused))
    .into()
}

pub fn compact_chip<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    message: LauncherMessage,
    active: bool,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let variant = if active {
        ButtonVariant::PillActive
    } else {
        ButtonVariant::PillIdle
    };
    button(
        ui_medium(label)
            .size(12.5)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .on_press(message)
    .padding([6, 12])
    .height(32)
    .style(button_style(palette, variant, focused))
    .into()
}

/// Real accessible pill toggle switch (40x22 track + circular knob + label).
pub fn toggle_switch<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    on: bool,
    message: LauncherMessage,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let track_style = toggle_track_style(palette, on, focused);
    let knob_style = toggle_knob_style(palette, on);
    let knob = container(space())
        .width(16)
        .height(16)
        .style(move |_| knob_style);
    let track = container(row![knob].width(Length::Fill).align_y(Alignment::Center))
        .width(40)
        .height(22)
        .padding(3)
        .align_x(if on { Alignment::End } else { Alignment::Start })
        .align_y(Alignment::Center)
        .style(move |_| track_style);

    let text_primary = palette.colors.text_primary;
    button(
        row![track, ui_medium(label).size(12.5)]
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

/// Compact 34x34 square icon button matching Numera Browser's header theme switcher.
pub fn icon_button<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    message: LauncherMessage,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let fg = palette.colors.text_primary;
    button(
        container(tinted_icon(icon_svg, 16.0, fg))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .padding(0)
    .width(34)
    .height(34)
    .style(button_style(palette, ButtonVariant::Icon, focused))
    .into()
}

pub fn nav_button<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    label: impl Into<String>,
    message: LauncherMessage,
    active: bool,
    focused: bool,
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
        .width(2)
        .height(18)
        .style(move |_| container::Style {
            background: active.then_some(accent_color.into()),
            border: Border {
                radius: 2.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
    let content = row![
        bar,
        tinted_icon(icon_svg, 16.0, icon_color),
        ui_medium(label).size(13).width(Length::Fill),
    ]
    .spacing(9)
    .align_y(Alignment::Center);
    button(content)
        .on_press(message)
        .padding([8, 10])
        .width(Length::Fill)
        .height(38)
        .style(button_style(palette, variant, focused))
        .into()
}

pub fn badge_pill<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    tone: BadgeTone,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(ui_medium(label).size(11.5))
        .padding([3, 9])
        .style(move |_| style)
        .into()
}

pub fn mono_badge<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    tone: BadgeTone,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(
        text(label.into())
            .font(FONT_MONO_MEDIUM)
            .size(11)
            .color(palette.colors.text_primary),
    )
    .padding([3, 9])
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
) -> Element<'a, LauncherMessage> {
    card_frame(
        palette,
        iced::widget::column![
            card_title(title),
            muted_text(palette, body).width(Length::Fill),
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
