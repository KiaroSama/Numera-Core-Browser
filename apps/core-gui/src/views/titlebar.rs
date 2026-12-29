//! GoLogin 48 px custom frameless titlebar: left sidebar toggle, centered breadcrumb, right quick controls & flush Win buttons.

use iced::{
    Alignment, Background, Border, Color, Element, Length,
    widget::{button, container, mouse_area, row, space, text, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{sc, with_tooltip},
    fonts::{FONT_MONO_MEDIUM, FONT_UI, FONT_UI_MEDIUM},
    icons::{
        MOON_ICON_SVG, PANEL_LEFT_SVG, REFRESH_ICON_SVG, SUN_ICON_SVG, WIN_CLOSE_SVG,
        WIN_MAXIMIZE_SVG, WIN_RESTORE_SVG, tinted_icon,
    },
    theme::{InkVioletPalette, ResolvedChromeMode, titlebar_control_style, titlebar_style},
};

/// Matches GoLogin `--electron-title-bar-height: 48px`.
pub const TITLEBAR_HEIGHT: f32 = 48.0;

impl LauncherApp {
    pub(crate) fn titlebar_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let active_label = self.active_view().label();

        let toggle_btn = titlebar_tool_btn(
            palette,
            PANEL_LEFT_SVG,
            16.0,
            if self.sidebar_collapsed() {
                "Expand sidebar (Ctrl+B)"
            } else {
                "Collapse sidebar (Ctrl+B)"
            },
            LauncherMessage::ToggleSidebar,
        );

        let left = container(
            row![toggle_btn, space().width(Length::Fill)]
                .padding([0, 14])
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .width(Length::FillPortion(1))
        .height(Length::Fill);

        let breadcrumb = row![
            text("Numera Core Browser")
                .font(FONT_UI)
                .size(sc(13.5, scale.min(1.08)))
                .line_height(1.0)
                .color(palette.colors.text_secondary),
            text("›")
                .font(FONT_UI)
                .size(sc(14.0, scale.min(1.08)))
                .line_height(1.0)
                .color(palette.colors.text_secondary),
            text(active_label)
                .font(FONT_UI_MEDIUM)
                .size(sc(13.5, scale.min(1.08)))
                .line_height(1.0)
                .color(palette.colors.text_primary),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let center = container(breadcrumb)
            .width(Length::FillPortion(2))
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center);

        let (theme_icon, theme_tip) = match palette.resolved_mode {
            ResolvedChromeMode::Dark => (SUN_ICON_SVG, "Switch to light theme"),
            ResolvedChromeMode::Light => (MOON_ICON_SVG, "Switch to dark theme"),
        };
        let pct = self.font_scale_pct();
        let font_dec = titlebar_text_btn(
            palette,
            "A-",
            28.0,
            "Smaller text (Ctrl+-)",
            LauncherMessage::DecreaseFontScale,
        );
        let font_reset = titlebar_text_btn(
            palette,
            format!("{pct}%"),
            44.0,
            "Reset text size (Ctrl+0)",
            LauncherMessage::ResetFontScale,
        );
        let font_inc = titlebar_text_btn(
            palette,
            "A+",
            28.0,
            "Larger text (Ctrl+=)",
            LauncherMessage::IncreaseFontScale,
        );
        let refresh_btn = titlebar_tool_btn(
            palette,
            REFRESH_ICON_SVG,
            15.0,
            "Refresh status (F5)",
            LauncherMessage::RefreshFromDaemon,
        );
        let theme_btn = titlebar_tool_btn(
            palette,
            theme_icon,
            15.5,
            theme_tip,
            LauncherMessage::SetChromeThemeMode(match palette.resolved_mode {
                ResolvedChromeMode::Dark => core_domain::ChromeThemeMode::Light,
                ResolvedChromeMode::Light => core_domain::ChromeThemeMode::Dark,
            }),
        );

        let min_fg = win_ctrl_fg(palette, false);
        let min_glyph: Element<'_, LauncherMessage> = container(space())
            .width(10.0)
            .height(1.5)
            .style(move |_| container::Style {
                background: Some(Background::Color(min_fg)),
                border: Border {
                    radius: 0.75.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into();
        let min_btn = win_ctrl_btn(
            palette,
            min_glyph,
            "Minimize",
            false,
            LauncherMessage::MinimizeWindow,
        );
        let max_icon = if self.is_maximized() {
            WIN_RESTORE_SVG
        } else {
            WIN_MAXIMIZE_SVG
        };
        let max_tip = if self.is_maximized() {
            "Restore down"
        } else {
            "Maximize"
        };
        let max_btn = win_ctrl_btn(
            palette,
            tinted_icon(max_icon, 13.0, win_ctrl_fg(palette, false)).into(),
            max_tip,
            false,
            LauncherMessage::ToggleMaximize,
        );
        let close_btn = win_ctrl_btn(
            palette,
            tinted_icon(WIN_CLOSE_SVG, 13.0, win_ctrl_fg(palette, true)).into(),
            "Close",
            true,
            LauncherMessage::CloseWindow,
        );

        let right_tools = row![
            space().width(Length::Fill),
            font_dec,
            font_reset,
            font_inc,
            refresh_btn,
            theme_btn,
        ]
        .spacing(2)
        .padding([0, 6])
        .height(Length::Fill)
        .align_y(Alignment::Center);

        let drag_strip = mouse_area(
            row![
                left,
                center,
                container(right_tools)
                    .width(Length::FillPortion(1))
                    .height(Length::Fill)
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Center),
        )
        .on_press(LauncherMessage::DragWindow)
        .on_double_click(LauncherMessage::ToggleMaximize);

        let bar_style = titlebar_style(palette);
        container(
            row![drag_strip, min_btn, max_btn, close_btn]
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(TITLEBAR_HEIGHT)
        .style(move |_| bar_style)
        .into()
    }
}

fn titlebar_tool_btn<'a>(
    palette: &'a InkVioletPalette,
    icon_svg: &'static [u8],
    icon_size: f32,
    tip: &'static str,
    message: LauncherMessage,
) -> Element<'a, LauncherMessage> {
    let fg = palette.colors.text_secondary;
    let btn = button(
        container(tinted_icon(icon_svg, icon_size, fg))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .width(30)
    .height(30)
    .padding(0)
    .style(titlebar_control_style(palette, false));
    with_tooltip(palette, btn, tip, tooltip::Position::Bottom)
}

fn titlebar_text_btn<'a>(
    palette: &'a InkVioletPalette,
    label: impl Into<String>,
    width: f32,
    tip: &'static str,
    message: LauncherMessage,
) -> Element<'a, LauncherMessage> {
    let btn = button(
        container(
            text(label.into())
                .font(FONT_MONO_MEDIUM)
                .size(11.0)
                .line_height(1.0)
                .align_y(iced::alignment::Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center),
    )
    .on_press(message)
    .width(width)
    .height(28)
    .padding(0)
    .style(titlebar_control_style(palette, false));
    with_tooltip(palette, btn, tip, tooltip::Position::Bottom)
}

fn win_ctrl_fg(palette: &InkVioletPalette, is_close: bool) -> Color {
    if is_close {
        palette.colors.text_primary
    } else {
        crate::theme::with_alpha(palette.colors.text_primary, 0.88)
    }
}

fn win_ctrl_btn<'a>(
    palette: &'a InkVioletPalette,
    glyph: Element<'a, LauncherMessage>,
    tip: &'static str,
    is_close: bool,
    message: LauncherMessage,
) -> Element<'a, LauncherMessage> {
    let btn = button(
        container(glyph)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .width(46)
    .height(TITLEBAR_HEIGHT)
    .padding(0)
    .style(titlebar_control_style(palette, is_close));
    with_tooltip(palette, btn, tip, tooltip::Position::Bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_builds_in_dark_and_light_modes() -> Result<(), core_contracts::CoreError> {
        let app = LauncherApp::new(vec![], true)?;
        for mode in [
            core_domain::ChromeThemeMode::Dark,
            core_domain::ChromeThemeMode::Light,
        ] {
            let palette = crate::theme::load_palette(mode, false)?;
            let _ = app.titlebar_view(&palette, 1.0);
            assert_eq!(win_ctrl_fg(&palette, true), palette.colors.text_primary);
            assert!((win_ctrl_fg(&palette, false).a - 0.88).abs() < 1e-4);
        }
        Ok(())
    }
}
