//! Navigation sidebar rail with refreshed brand logo, clean subtitle, tooltips, and version footer.

use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{Column, container, space, svg, text},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{divider, hrow, mono_text, nav_button, sc, status_dot, ui_medium},
    fonts::{FONT_DISPLAY_MEDIUM, FONT_UI_MEDIUM},
    icons::{
        BRAND_LOGO_SVG, NAV_CACHE_SVG, NAV_DIAGNOSTICS_SVG, NAV_DONATE_SVG, NAV_RUNTIME_SVG,
        NAV_UPDATES_SVG,
    },
    state::{CORE_VERSION, FocusTarget, UiView},
    theme::rail_style,
};

impl LauncherApp {
    pub(crate) fn sidebar_view_with<'a>(
        &'a self,
        palette: &'a crate::theme::InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let active_view = self.active_view();

        let logo = svg(svg::Handle::from_memory(BRAND_LOGO_SVG))
            .width(34)
            .height(34)
            .content_fit(ContentFit::Contain);
        let brand = hrow(
            10.0,
            vec![
                logo.into(),
                Column::new()
                    .spacing(2)
                    .push(
                        text("Numera Core")
                            .font(FONT_DISPLAY_MEDIUM)
                            .size(sc(15.5, scale))
                            .line_height(1.1),
                    )
                    .push(
                        text("Runtime Console")
                            .font(FONT_UI_MEDIUM)
                            .size(sc(11.5, scale))
                            .line_height(1.1)
                            .color(palette.colors.text_secondary),
                    )
                    .into(),
            ],
        );

        let mut nav = Column::new().spacing(4).width(Length::Fill);
        for view in UiView::ALL {
            let (icon, tip) = match view {
                UiView::Runtime => (
                    NAV_RUNTIME_SVG,
                    "Launch Chromium or Firefox with device presets",
                ),
                UiView::Updates => (
                    NAV_UPDATES_SVG,
                    "Check updates and manage installed components",
                ),
                UiView::Cache => (NAV_CACHE_SVG, "Inspect and clean disposable files safely"),
                UiView::Diagnostics => (
                    NAV_DIAGNOSTICS_SVG,
                    "Appearance, font scale, parity status, and export",
                ),
                UiView::Donate => (NAV_DONATE_SVG, "Project links and donation addresses"),
            };
            let focused = match view {
                UiView::Runtime => self.focused_target() == FocusTarget::LaunchProfile,
                UiView::Updates => self.focused_target() == FocusTarget::CheckUpdates,
                UiView::Cache => self.focused_target() == FocusTarget::InspectCache,
                UiView::Diagnostics => self.focused_target() == FocusTarget::ExportDiagnostics,
                UiView::Donate => self.focused_target() == FocusTarget::ToggleDonate,
            };
            nav = nav.push(nav_button(
                palette,
                icon,
                view.label(),
                tip,
                LauncherMessage::SelectView(view),
                view == active_view,
                focused,
                scale,
            ));
        }

        let (dot_color, foot_label) = if self.daemon_connected() {
            (palette.colors.state_ok, "Engine online")
        } else {
            (palette.colors.state_warn, "Standalone")
        };
        let footer = hrow(
            8.0,
            vec![
                status_dot(dot_color, 8.0),
                ui_medium(foot_label)
                    .size(sc(12.0, scale))
                    .color(palette.colors.text_secondary)
                    .into(),
                space().width(Length::Fill).into(),
                mono_text(palette, format!("v{CORE_VERSION}"), sc(11.5, scale)).into(),
            ],
        );

        let rail_content = Column::new()
            .spacing(14)
            .padding([16, 14])
            .align_x(Alignment::Start)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(brand)
            .push(divider(palette))
            .push(mono_text(palette, "WORKSPACE", sc(10.5, scale)))
            .push(nav)
            .push(space().height(Length::Fill))
            .push(divider(palette))
            .push(footer);

        let style = rail_style(palette);
        container(rail_content)
            .width(238)
            .height(Length::Fill)
            .style(move |_| style)
            .into()
    }
}
