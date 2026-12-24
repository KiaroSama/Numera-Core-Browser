//! Orbita-style Browser Runtime Console for standalone Chromium and Firefox launching.

use core_domain::EngineFamily;
use core_updater::UpdateComponent;
use iced::{
    Color, Element, Length,
    widget::{Column, container, row, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, divider, hrow, muted_text, section_header, styled_button, ui_text,
    },
    icons::{ENGINE_CHROMIUM_SVG, ENGINE_FIREFOX_SVG, tinted_icon},
    state::{CORE_VERSION, FocusTarget},
    theme::{BadgeTone, ButtonVariant, color_or, raised_style},
};

impl LauncherApp {
    pub(crate) fn runtime_view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();

        let header = section_header(
            palette,
            "Browser Runtime",
            "Standalone engine launcher for Chromium and Firefox. Manage profiles in Numera Browser.",
        );

        let engine_cards = row![
            self.engine_card(
                EngineFamily::Chromium,
                UpdateComponent::Chromium,
                ENGINE_CHROMIUM_SVG,
                "Chromium",
                "Launch Chromium",
                "Chromium runtime for standalone browsing or NCB-2 sessions.",
            ),
            self.engine_card(
                EngineFamily::Firefox,
                UpdateComponent::Firefox,
                ENGINE_FIREFOX_SVG,
                "Firefox",
                "Launch Firefox",
                "Firefox runtime with Camoufox-parity surface support.",
            ),
        ]
        .spacing(16)
        .width(Length::Fill);

        let status_panel = self.connection_status_panel();

        Column::new()
            .spacing(18)
            .width(Length::Fill)
            .push(header)
            .push(engine_cards)
            .push(status_panel)
            .push(hrow(
                8.0,
                vec![
                    badge_pill(palette, "Website theme isolated", BadgeTone::Neutral),
                    space().width(Length::Fill).into(),
                    muted_text(palette, format!("Core v{CORE_VERSION} · NCB-2")).into(),
                ],
            ))
            .into()
    }

    fn engine_card(
        &self,
        engine: EngineFamily,
        component: UpdateComponent,
        icon_svg: &'static [u8],
        title: &'static str,
        launch_label: &'static str,
        subtitle: &'static str,
    ) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let accent = color_or(&palette.accent, Color::WHITE);
        let tile_style = raised_style(palette);

        let version = self
            .update_panel()
            .components
            .iter()
            .find(|entry| entry.component == component)
            .map(|entry| entry.installed_version.as_str())
            .filter(|value| !value.is_empty());

        let (pill_text, pill_tone) = match version {
            Some(ver) => (format!("v{ver}"), BadgeTone::Ok),
            None if self.daemon_connected() => ("Connected".into(), BadgeTone::Accent),
            None => ("On demand".into(), BadgeTone::Neutral),
        };

        let icon_tile = container(tinted_icon(icon_svg, 22.0, accent))
            .width(42)
            .height(42)
            .align_x(iced::Alignment::Center)
            .align_y(iced::Alignment::Center)
            .style(move |_| tile_style);

        let is_focused =
            self.focused_target() == FocusTarget::LaunchProfile && self.selected_engine() == engine;

        let card_body = Column::new()
            .spacing(14)
            .width(Length::Fill)
            .push(hrow(
                12.0,
                vec![
                    icon_tile.into(),
                    Column::new()
                        .spacing(2)
                        .width(Length::Fill)
                        .push(ui_text(title).size(17))
                        .push(muted_text(palette, subtitle))
                        .into(),
                    badge_pill(palette, pill_text, pill_tone),
                ],
            ))
            .push(divider(palette))
            .push(hrow(
                10.0,
                vec![
                    styled_button(
                        palette,
                        launch_label,
                        LauncherMessage::LaunchEngine(engine),
                        ButtonVariant::Primary,
                        is_focused,
                    ),
                    styled_button(
                        palette,
                        "Check updates",
                        LauncherMessage::CheckComponentUpdate(component),
                        ButtonVariant::Ghost,
                        false,
                    ),
                ],
            ))
            .push(muted_text(palette, self.engine_status(engine)));

        container(card_frame(palette, card_body))
            .width(Length::FillPortion(1))
            .into()
    }

    fn connection_status_panel(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let daemon_tone = if self.daemon_connected() {
            BadgeTone::Ok
        } else {
            BadgeTone::Warn
        };
        let daemon_label = if self.daemon_connected() {
            "Connected"
        } else {
            "Standby"
        };
        let active_sessions = self.active_session_count();

        let body = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(hrow(
                10.0,
                vec![
                    ui_text("Connection & Core Status").size(16).into(),
                    badge_pill(palette, daemon_label, daemon_tone),
                    space().width(Length::Fill).into(),
                    styled_button(
                        palette,
                        "Reconnect",
                        LauncherMessage::RefreshFromDaemon,
                        ButtonVariant::Secondary,
                        false,
                    ),
                ],
            ))
            .push(divider(palette))
            .push(hrow(
                12.0,
                vec![
                    self.stat_cell("Numera Browser (NCB-2)", daemon_label),
                    self.stat_cell("Active Sessions", &active_sessions.to_string()),
                    self.stat_cell("CLI / MCP Binary", "Numera-Browser-core-cli"),
                ],
            ))
            .push(muted_text(
                palette,
                "Read-only runtime telemetry. Create, edit, and organize profiles inside Numera Browser.",
            ));

        card_frame(palette, body)
    }

    fn stat_cell(&self, label: &'static str, value: &str) -> Element<'_, LauncherMessage> {
        let palette = self.palette();
        let style = raised_style(palette);
        container(
            Column::new()
                .spacing(4)
                .push(muted_text(palette, label))
                .push(ui_text(value).size(14)),
        )
        .width(Length::FillPortion(1))
        .padding([10, 12])
        .style(move |_| style)
        .into()
    }
}
