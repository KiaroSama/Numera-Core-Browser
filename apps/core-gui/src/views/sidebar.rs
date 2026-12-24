//! Navigation sidebar rail (236px) with brand mark, SVG nav icons, and version footer.

use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{Column, container, space, svg},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{divider, hrow, mono_text, muted_text, nav_button, status_dot, ui_medium},
    fonts::FONT_DISPLAY_MEDIUM,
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
    ) -> Element<'a, LauncherMessage> {
        let active_view = self.active_view();

        let logo = svg(svg::Handle::from_memory(BRAND_LOGO_SVG))
            .width(30)
            .height(30)
            .content_fit(ContentFit::Contain);
        let brand = hrow(
            10.0,
            vec![
                logo.into(),
                Column::new()
                    .spacing(1)
                    .push(
                        iced::widget::text("Numera Core")
                            .font(FONT_DISPLAY_MEDIUM)
                            .size(15),
                    )
                    .push(muted_text(palette, "BROWSER RUNTIME"))
                    .into(),
            ],
        );

        let mut nav = Column::new().spacing(4).width(Length::Fill);
        for view in UiView::ALL {
            let icon = match view {
                UiView::Runtime => NAV_RUNTIME_SVG,
                UiView::Updates => NAV_UPDATES_SVG,
                UiView::Cache => NAV_CACHE_SVG,
                UiView::Diagnostics => NAV_DIAGNOSTICS_SVG,
                UiView::Donate => NAV_DONATE_SVG,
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
                LauncherMessage::SelectView(view),
                view == active_view,
                focused,
            ));
        }

        // Exact Numera Browser `.ps-side-foot` pattern: status dot + state label + right-aligned version.
        let (dot_color, foot_label) = if self.daemon_connected() {
            (palette.colors.state_ok, "Engine online")
        } else {
            (palette.colors.state_warn, "Standby")
        };
        let footer = hrow(
            8.0,
            vec![
                status_dot(dot_color, 8.0),
                ui_medium(foot_label)
                    .size(12)
                    .color(palette.colors.text_secondary)
                    .into(),
                space().width(Length::Fill).into(),
                mono_text(palette, format!("v{CORE_VERSION}"), 11.5).into(),
            ],
        );

        let rail_content = Column::new()
            .spacing(14)
            .padding([18, 14])
            .align_x(Alignment::Start)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(brand)
            .push(divider(palette))
            .push(mono_text(palette, "WORKSPACE", 10.5))
            .push(nav)
            .push(space().height(Length::Fill))
            .push(divider(palette))
            .push(footer);

        let style = rail_style(palette);
        container(rail_content)
            .width(236)
            .height(Length::Fill)
            .style(move |_| style)
            .into()
    }
}
