//! GoLogin-aligned collapsible navigation sidebar (246 px expanded <-> 60 px icon-only rail).

use iced::{
    Alignment, Element, Length,
    widget::{Column, container, space, text},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{divider, hrow, mono_text, nav_button, sc, status_dot, ui_medium},
    fonts::{FONT_DISPLAY, FONT_UI_MEDIUM},
    icons::{
        BRAND_LOGO_SVG, NAV_CACHE_SVG, NAV_DIAGNOSTICS_SVG, NAV_DONATE_SVG, NAV_RUNTIME_SVG,
        NAV_UPDATES_SVG, full_color_icon,
    },
    state::{CORE_VERSION, FocusTarget, UiView},
    theme::rail_style,
};

pub const SIDEBAR_WIDTH_EXPANDED: f32 = 246.0;
pub const SIDEBAR_WIDTH_COLLAPSED: f32 = 60.0;

impl LauncherApp {
    pub(crate) fn sidebar_view_with<'a>(
        &'a self,
        palette: &'a crate::theme::InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let active_view = self.active_view();
        let collapsed = self.sidebar_collapsed();

        let logo = full_color_icon(BRAND_LOGO_SVG, if collapsed { 28.0 } else { 30.0 });

        let brand: Element<'a, LauncherMessage> = if collapsed {
            container(logo)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into()
        } else {
            hrow(
                10.0,
                vec![
                    logo.into(),
                    Column::new()
                        .spacing(2)
                        .push(
                            text("Numera Core")
                                .font(FONT_DISPLAY)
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
            )
            .into()
        };

        let mut nav = Column::new().spacing(4).width(Length::Fill);
        for view in UiView::ALL {
            let (icon, tip) = match view {
                UiView::Runtime => (NAV_RUNTIME_SVG, "Runtime"),
                UiView::Updates => (NAV_UPDATES_SVG, "Engines & Updates"),
                UiView::Cache => (NAV_CACHE_SVG, "Storage & Cache"),
                UiView::Diagnostics => (NAV_DIAGNOSTICS_SVG, "Diagnostics"),
                UiView::Donate => (NAV_DONATE_SVG, "Support & Donate"),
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
                collapsed,
                scale,
            ));
        }

        let (dot_color, foot_label) = if self.daemon_connected() {
            (palette.colors.state_ok, "Engine online")
        } else {
            (palette.colors.state_warn, "Standalone")
        };
        let footer: Element<'a, LauncherMessage> = if collapsed {
            container(status_dot(dot_color, 9.0))
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into()
        } else {
            hrow(
                8.0,
                vec![
                    status_dot(dot_color, 8.0),
                    ui_medium(foot_label)
                        .size(sc(12.0, scale))
                        .color(palette.colors.text_secondary)
                        .into(),
                    space().width(Length::Fill).into(),
                    mono_text(palette, format!("v{CORE_VERSION}"), sc(11.0, scale)).into(),
                ],
            )
            .into()
        };

        let mut rail_content = Column::new()
            .spacing(12)
            .padding(if collapsed { [10, 8] } else { [8, 12] })
            .align_x(if collapsed {
                Alignment::Center
            } else {
                Alignment::Start
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .push(brand)
            .push(divider(palette));
        if !collapsed {
            rail_content = rail_content.push(mono_text(palette, "WORKSPACE", sc(10.5, scale)));
        }
        rail_content = rail_content
            .push(nav)
            .push(space().height(Length::Fill))
            .push(divider(palette))
            .push(footer);

        let style = rail_style(palette);
        let width = if collapsed {
            SIDEBAR_WIDTH_COLLAPSED
        } else {
            SIDEBAR_WIDTH_EXPANDED
        };
        container(rail_content)
            .width(width)
            .height(Length::Fill)
            .style(move |_| style)
            .into()
    }
}
