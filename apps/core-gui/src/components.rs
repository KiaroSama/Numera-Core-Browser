//! Reusable accessible English-only UI widgets matching the Numera Browser palette.

use iced::{
    Alignment, Color, Element, Length,
    widget::{Row, button, container, row, rule, text},
};

use crate::{
    LauncherMessage,
    icons::tinted_icon,
    theme::{
        BadgeTone, ButtonVariant, InkVioletPalette, badge_style, button_style, card_style,
        color_or, rule_style,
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
    text(content.into())
}

pub fn muted_text<'a>(
    palette: &InkVioletPalette,
    content: impl Into<String>,
) -> iced::widget::Text<'a> {
    let secondary = color_or(&palette.text_secondary, Color::from_rgb8(169, 177, 195));
    ui_text(content).size(13).color(secondary)
}

pub fn styled_button<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    message: LauncherMessage,
    variant: ButtonVariant,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    button(ui_text(label).size(13))
        .on_press(message)
        .padding([9, 15])
        .height(38)
        .style(button_style(palette, variant, focused))
        .into()
}

/// Compact 34x34 square icon button matching Numera Browser's header theme switcher.
pub fn icon_button<'a>(
    palette: &InkVioletPalette,
    icon_svg: &'static [u8],
    message: LauncherMessage,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let fg = color_or(&palette.text_primary, Color::WHITE);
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
        color_or(&palette.accent, Color::WHITE)
    } else {
        color_or(&palette.text_secondary, Color::WHITE)
    };
    let content = row![
        tinted_icon(icon_svg, 16.0, icon_color),
        ui_text(label).size(13).width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    button(content)
        .on_press(message)
        .padding([9, 12])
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
    container(ui_text(label).size(11))
        .padding([4, 9])
        .style(move |_| style)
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

pub fn section_header<'a>(
    palette: &InkVioletPalette,
    title: impl Into<String>,
    subtitle: impl Into<String>,
) -> Element<'a, LauncherMessage> {
    iced::widget::column![
        ui_text(title).size(22),
        muted_text(palette, subtitle).width(Length::Fill),
    ]
    .spacing(4)
    .width(Length::Fill)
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
            ui_text(title).size(16),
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
