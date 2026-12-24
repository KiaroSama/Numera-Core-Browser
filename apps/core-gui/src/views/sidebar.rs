//! Navigation sidebar rail (236px) with brand mark, custom SVG icons, and daemon state.

use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{Column, container, space, svg},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{badge_pill, divider, hrow, muted_text, nav_button, ui_text},
    icons::{
        BRAND_LOGO_SVG, NAV_CACHE_SVG, NAV_DIAGNOSTICS_SVG, NAV_DONATE_SVG, NAV_RUNTIME_SVG,
        NAV_UPDATES_SVG,
    },
    state::{CORE_VERSION, FocusTarget, UiView},
    theme::{BadgeTone, rail_style},
};

impl LauncherApp {
    pub(crate) fn sidebar_view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let active_view = self.active_view();

        let logo = svg(svg::Handle::from_memory(BRAND_LOGO_SVG))
            .width(28)
            .height(28)
            .content_fit(ContentFit::Contain);
        let brand = hrow(
            10.0,
            vec![
                logo.into(),
                Column::new()
                    .spacing(2)
                    .push(ui_text("Numera Core").size(14))
                    .push(muted_text(palette, format!("Runtime v{CORE_VERSION}")))
                    .into(),
            ],
        );

        let daemon_badge = if self.daemon_connected() {
            badge_pill(palette, "Connected", BadgeTone::Ok)
        } else {
            badge_pill(palette, "Standby", BadgeTone::Warn)
        };
        let status_row = hrow(
            8.0,
            vec![
                muted_text(palette, "NCB-2 daemon").into(),
                space().width(Length::Fill).into(),
                daemon_badge,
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

        let rail_content = Column::new()
            .spacing(14)
            .padding(16)
            .align_x(Alignment::Start)
            .width(Length::Fill)
            .height(Length::Fill)
            .push(brand)
            .push(divider(palette))
            .push(status_row)
            .push(divider(palette))
            .push(muted_text(palette, "WORKSPACE"))
            .push(nav)
            .push(space().height(Length::Fill))
            .push(badge_pill(
                palette,
                "Website theme isolated",
                BadgeTone::Neutral,
            ));

        let style = rail_style(palette);
        container(rail_content)
            .width(236)
            .height(Length::Fill)
            .style(move |_| style)
            .into()
    }
}
