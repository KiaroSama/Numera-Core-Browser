//! Reusable accessible Ink-Violet UI widgets and formatting helpers.

use iced::{
    Alignment, Color, Element, Font, Length,
    alignment::Horizontal,
    widget::{Row, button, container, row, rule, text},
};

use crate::{
    LauncherMessage,
    state::UiLocale,
    theme::{
        BadgeTone, ButtonVariant, InkVioletPalette, badge_style, button_style, card_style,
        color_or, rule_style,
    },
};

pub const PERSIAN_FONT: Font = Font::with_name("Vazirmatn");

/// Format a byte count into a compact human-readable binary unit (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MIB {
        format!("{:.1} KiB", value / KIB)
    } else if value < GIB {
        format!("{:.1} MiB", value / MIB)
    } else {
        format!("{:.2} GiB", value / GIB)
    }
}

pub fn ui_text<'a>(locale: UiLocale, content: impl Into<String>) -> iced::widget::Text<'a> {
    let widget = text(content.into()).shaping(iced::widget::text::Shaping::Advanced);
    if locale == UiLocale::PersianRtl {
        widget.font(PERSIAN_FONT).align_x(Horizontal::Right)
    } else {
        widget
    }
}

pub fn ui_text_fill<'a>(locale: UiLocale, content: impl Into<String>) -> iced::widget::Text<'a> {
    ui_text(locale, content).width(Length::Fill)
}

pub fn muted_text<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
    content: impl Into<String>,
) -> iced::widget::Text<'a> {
    let secondary = color_or(&palette.text_secondary, Color::from_rgb8(162, 167, 188));
    ui_text(locale, content).size(13).color(secondary)
}

pub fn tech_text<'a>(content: impl Into<String>) -> iced::widget::Text<'a> {
    text(content.into())
        .shaping(iced::widget::text::Shaping::Advanced)
        .size(13)
}

pub fn styled_button<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
    label: impl Into<String>,
    message: LauncherMessage,
    variant: ButtonVariant,
    focused: bool,
) -> Element<'a, LauncherMessage> {
    let label_widget = ui_text(locale, label).size(14);
    button(label_widget)
        .on_press(message)
        .padding([10, 16])
        .height(44)
        .style(button_style(palette, variant, focused))
        .into()
}

pub fn nav_button<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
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
    let text_widget = ui_text_fill(locale, label).size(14);
    button(text_widget)
        .on_press(message)
        .padding([10, 14])
        .width(Length::Fill)
        .height(44)
        .style(button_style(palette, variant, focused))
        .into()
}

pub fn badge_pill<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
    label: impl Into<String>,
    tone: BadgeTone,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(ui_text(locale, label).size(12))
        .padding([4, 10])
        .style(move |_| style)
        .into()
}

pub fn tech_badge<'a>(
    palette: &InkVioletPalette,
    label: impl Into<String>,
    tone: BadgeTone,
) -> Element<'a, LauncherMessage> {
    let style = badge_style(palette, tone);
    container(tech_text(label).size(12))
        .padding([4, 10])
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
        .padding(16)
        .style(move |_| style)
        .into()
}

pub fn section_header<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
    title: impl Into<String>,
    subtitle: impl Into<String>,
) -> Element<'a, LauncherMessage> {
    let align = if locale == UiLocale::PersianRtl {
        Alignment::End
    } else {
        Alignment::Start
    };
    iced::widget::column![
        ui_text_fill(locale, title).size(22),
        muted_text(palette, locale, subtitle).width(Length::Fill),
    ]
    .spacing(4)
    .align_x(align)
    .width(Length::Fill)
    .into()
}

pub fn empty_state_card<'a>(
    palette: &InkVioletPalette,
    locale: UiLocale,
    title: impl Into<String>,
    body: impl Into<String>,
    action: Option<Element<'a, LauncherMessage>>,
) -> Element<'a, LauncherMessage> {
    let align = if locale == UiLocale::PersianRtl {
        Alignment::End
    } else {
        Alignment::Start
    };
    let mut col = iced::widget::column![
        ui_text_fill(locale, title).size(18),
        muted_text(palette, locale, body).width(Length::Fill),
    ]
    .spacing(8)
    .align_x(align)
    .width(Length::Fill);
    if let Some(btn) = action {
        col = col.push(btn);
    }
    card_frame(palette, col)
}

pub fn divider<'a>(palette: &InkVioletPalette) -> Element<'a, LauncherMessage> {
    let style = rule_style(palette);
    rule::horizontal(1).style(move |_| style).into()
}

/// Lay out horizontal children left-to-right in English and mirrored right-to-left in Persian.
pub fn dir_row<'a>(
    locale: UiLocale,
    spacing: f32,
    items: Vec<Element<'a, LauncherMessage>>,
) -> Row<'a, LauncherMessage> {
    let ordered: Vec<Element<'a, LauncherMessage>> = if locale == UiLocale::PersianRtl {
        items.into_iter().rev().collect()
    } else {
        items
    };
    row(ordered).spacing(spacing).align_y(Alignment::Center)
}

pub fn dir_align(locale: UiLocale) -> Alignment {
    if locale == UiLocale::PersianRtl {
        Alignment::End
    } else {
        Alignment::Start
    }
}
