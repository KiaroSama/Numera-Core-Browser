//! Custom frameless 38 px Ink-Violet titlebar (zero Windows DWM theme desync).

use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{button, container, mouse_area, row, space, svg, text, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{sc, with_tooltip},
    fonts::FONT_DISPLAY_MEDIUM,
    icons::{
        BRAND_LOGO_SVG, WIN_CLOSE_SVG, WIN_MAXIMIZE_SVG, WIN_MINIMIZE_SVG, WIN_RESTORE_SVG,
        tinted_icon,
    },
    theme::{InkVioletPalette, titlebar_control_style, titlebar_style},
};

pub const TITLEBAR_HEIGHT: f32 = 38.0;

impl LauncherApp {
    pub(crate) fn titlebar_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let logo = svg(svg::Handle::from_memory(BRAND_LOGO_SVG))
            .width(19)
            .height(19)
            .content_fit(ContentFit::Contain);

        let title = text("Numera Core Browser")
            .font(FONT_DISPLAY_MEDIUM)
            .size(sc(12.5, scale.min(1.1)))
            .line_height(1.0)
            .color(palette.colors.text_primary);

        let drag_region = mouse_area(
            container(
                row![logo, title, space().width(Length::Fill)]
                    .spacing(9)
                    .padding([0, 12])
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .on_press(LauncherMessage::DragWindow)
        .on_double_click(LauncherMessage::ToggleMaximize);

        let min_btn = win_ctrl_btn(
            palette,
            WIN_MINIMIZE_SVG,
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
            max_icon,
            max_tip,
            false,
            LauncherMessage::ToggleMaximize,
        );
        let close_btn = win_ctrl_btn(
            palette,
            WIN_CLOSE_SVG,
            "Close",
            true,
            LauncherMessage::CloseWindow,
        );

        let bar_style = titlebar_style(palette);
        container(
            row![drag_region, min_btn, max_btn, close_btn]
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

fn win_ctrl_btn<'a>(
    palette: &'a InkVioletPalette,
    icon_svg: &'static [u8],
    tip: &'static str,
    is_close: bool,
    message: LauncherMessage,
) -> Element<'a, LauncherMessage> {
    let fg = if is_close {
        palette.colors.text_primary
    } else {
        palette.colors.text_secondary
    };
    let btn = button(
        container(tinted_icon(icon_svg, 14.0, fg))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .width(44)
    .height(TITLEBAR_HEIGHT)
    .padding(0)
    .style(titlebar_control_style(palette, is_close));
    with_tooltip(palette, btn, tip, tooltip::Position::Bottom)
}
