//! Diagnostics view with build/identity parity summary, theme mode selector, and redacted export.

use core_domain::ChromeThemeMode;
use iced::{Element, Length, widget::Column};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, hrow, muted_text, section_header, styled_button, ui_text,
    },
    state::{
        CORE_VERSION, FocusTarget, appearance_label, engine_label, theme_mode_label,
        truncate_commitment,
    },
    theme::{BadgeTone, ButtonVariant},
};

impl LauncherApp {
    pub(crate) fn diagnostics_view(&self) -> Element<'_, LauncherMessage> {
        let palette = self.palette();

        let header = section_header(
            palette,
            "Diagnostics",
            "Inspect build and identity parity, export redacted diagnostics, and choose launcher theme mode.",
        );

        let active_profile = self
            .selected_profile_id()
            .and_then(|id| self.profiles().iter().find(|row| &row.profile_id == id));
        let preset = active_profile
            .map(|row| row.device_preset_id.as_str())
            .filter(|value| !value.is_empty())
            .unwrap_or("none");
        let commitment = active_profile.map_or_else(
            || "none".to_owned(),
            |row| truncate_commitment(&row.identity_seed_commitment),
        );
        let appearance = active_profile.map_or("Site: Profile default", |row| {
            appearance_label(row.website_appearance)
        });

        let build_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(ui_text("Build & Identity Parity").size(16))
                .push(hrow(
                    8.0,
                    vec![
                        badge_pill(palette, format!("v{CORE_VERSION}"), BadgeTone::Accent),
                        badge_pill(palette, "Multi-call: Numera-Browser-core-cli", BadgeTone::Ok),
                        badge_pill(
                            palette,
                            format!("Engine: {}", engine_label(self.selected_engine())),
                            BadgeTone::Neutral,
                        ),
                        badge_pill(palette, format!("Preset: {preset}"), BadgeTone::Neutral),
                        badge_pill(palette, format!("Identity: {commitment}"), BadgeTone::Neutral),
                        badge_pill(palette, appearance, BadgeTone::Ok),
                    ],
                ))
                .push(muted_text(
                    palette,
                    "Camoufox parity surfaces: WebRTC leak guard, canvas/WebGL/audio coherence, font allowlist, locale/timezone alignment, and isolated website appearance.",
                ))
                .push(muted_text(
                    palette,
                    "Only a truncated commitment prefix is shown here. Raw identity seeds never leave the daemon.",
                )),
        );

        let theme_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(ui_text("Appearance").size(16))
                .push(hrow(
                    8.0,
                    [
                        ChromeThemeMode::System,
                        ChromeThemeMode::Dark,
                        ChromeThemeMode::Light,
                    ]
                    .into_iter()
                    .map(|mode| {
                        styled_button(
                            palette,
                            theme_mode_label(mode),
                            LauncherMessage::SetChromeThemeMode(mode),
                            if self.chrome_theme().mode == mode {
                                ButtonVariant::PillActive
                            } else {
                                ButtonVariant::PillIdle
                            },
                            false,
                        )
                    })
                    .collect(),
                ))
                .push(muted_text(
                    palette,
                    "Changes launcher chrome only. Website prefers-color-scheme stays isolated.",
                )),
        );

        let export_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(ui_text("Export Redacted Diagnostics").size(16))
                .push(muted_text(
                    palette,
                    "Writes a sanitized JSON report to your local diagnostics folder with owner-only permissions on Unix.",
                ))
                .push(styled_button(
                    palette,
                    "Export Redacted Diagnostics",
                    LauncherMessage::ExportDiagnostics,
                    ButtonVariant::Primary,
                    self.focused_target() == FocusTarget::ExportDiagnostics,
                )),
        );

        let shortcuts = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .width(Length::Fill)
                .push(ui_text("Keyboard Shortcuts").size(16))
                .push(muted_text(palette, "Tab / Shift+Tab: move focus ring"))
                .push(muted_text(
                    palette,
                    "Enter / Space: activate focused control",
                ))
                .push(muted_text(
                    palette,
                    "F5: reconnect and refresh daemon status",
                )),
        );

        Column::new()
            .spacing(14)
            .width(Length::Fill)
            .push(header)
            .push(build_card)
            .push(theme_card)
            .push(export_card)
            .push(shortcuts)
            .into()
    }
}
