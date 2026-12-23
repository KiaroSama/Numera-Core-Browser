//! Navigation sidebar rail with brand mark, daemon status, views, and engine pills.

use core_domain::EngineFamily;
use iced::{
    Alignment, ContentFit, Element, Length,
    widget::{Column, container, space, svg},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, dir_align, dir_row, divider, muted_text, nav_button, styled_button, tech_badge,
        ui_text,
    },
    state::{CORE_VERSION, FocusTarget, UiView, translate},
    theme::{BadgeTone, ButtonVariant, rail_style},
};

const LOGO_SVG: &[u8] = include_bytes!("../../../../assets/branding/logo.svg");

impl LauncherApp {
    pub(crate) fn sidebar_view(&self) -> Element<'_, LauncherMessage> {
        let locale = self.locale();
        let palette = self.palette();
        let align = dir_align(locale);
        let active_view = self.active_view();

        let logo = svg(svg::Handle::from_memory(LOGO_SVG))
            .width(28)
            .height(28)
            .content_fit(ContentFit::Contain);
        let brand = dir_row(
            locale,
            10.0,
            vec![
                logo.into(),
                Column::new()
                    .spacing(2)
                    .align_x(align)
                    .push(ui_text(locale, "Numera Core Browser").size(14))
                    .push(tech_badge(
                        palette,
                        format!("v{CORE_VERSION}"),
                        BadgeTone::Accent,
                    ))
                    .into(),
            ],
        );

        let daemon_badge = if self.daemon_connected() {
            badge_pill(
                palette,
                locale,
                translate(locale, "Connected", "\u{200f}\u{2067}متصل\u{2069}"),
                BadgeTone::Ok,
            )
        } else {
            badge_pill(
                palette,
                locale,
                translate(locale, "Offline", "\u{200f}\u{2067}آفلاین\u{2069}"),
                BadgeTone::Warn,
            )
        };
        let status_row = dir_row(
            locale,
            8.0,
            vec![
                muted_text(
                    palette,
                    locale,
                    translate(locale, "Daemon", "\u{200f}\u{2067}سرویس\u{2069}"),
                )
                .into(),
                daemon_badge,
                space().width(Length::Fill).into(),
            ],
        );
        let refresh_btn = styled_button(
            palette,
            locale,
            translate(
                locale,
                "Reconnect / Refresh",
                "\u{200f}\u{2067}اتصال مجدد و تازه‌سازی\u{2069}",
            ),
            LauncherMessage::RefreshFromDaemon,
            ButtonVariant::Secondary,
            false,
        );

        let mut nav = Column::new().spacing(6).width(Length::Fill);
        for view in UiView::ALL {
            let is_active = view == active_view;
            let focused = match view {
                UiView::Updates => self.focused_target() == FocusTarget::CheckUpdates,
                UiView::Cache => self.focused_target() == FocusTarget::InspectCache,
                UiView::Diagnostics => self.focused_target() == FocusTarget::ExportDiagnostics,
                UiView::Donate => self.focused_target() == FocusTarget::ToggleDonate,
                UiView::Profiles => false,
            };
            nav = nav.push(nav_button(
                palette,
                locale,
                view.label(locale),
                LauncherMessage::SelectView(view),
                is_active,
                focused,
            ));
        }

        let engine_heading = muted_text(
            palette,
            locale,
            translate(
                locale,
                "Engine filter",
                "\u{200f}\u{2067}فیلتر موتور\u{2069}",
            ),
        );
        let engine_pills = dir_row(
            locale,
            8.0,
            vec![
                styled_button(
                    palette,
                    locale,
                    "Chromium",
                    LauncherMessage::SelectEngine(EngineFamily::Chromium),
                    if self.selected_engine() == EngineFamily::Chromium {
                        ButtonVariant::PillActive
                    } else {
                        ButtonVariant::PillIdle
                    },
                    self.focused_target() == FocusTarget::EnginePicker
                        && self.selected_engine() == EngineFamily::Chromium,
                ),
                styled_button(
                    palette,
                    locale,
                    "Firefox",
                    LauncherMessage::SelectEngine(EngineFamily::Firefox),
                    if self.selected_engine() == EngineFamily::Firefox {
                        ButtonVariant::PillActive
                    } else {
                        ButtonVariant::PillIdle
                    },
                    self.focused_target() == FocusTarget::EnginePicker
                        && self.selected_engine() == EngineFamily::Firefox,
                ),
            ],
        );

        let rail_content = Column::new()
            .spacing(12)
            .padding(14)
            .align_x(Alignment::Start)
            .width(Length::Fill)
            .push(brand)
            .push(divider(palette))
            .push(status_row)
            .push(refresh_btn)
            .push(divider(palette))
            .push(nav)
            .push(divider(palette))
            .push(engine_heading)
            .push(engine_pills)
            .push(space().height(Length::Fill))
            .push(badge_pill(
                palette,
                locale,
                translate(
                    locale,
                    "Website theme isolated",
                    "\u{200f}\u{2067}پوستهٔ سایت‌ها ایزوله است\u{2069}",
                ),
                BadgeTone::Neutral,
            ));

        let style = rail_style(palette);
        container(rail_content)
            .width(248)
            .height(Length::Fill)
            .style(move |_| style)
            .into()
    }
}
