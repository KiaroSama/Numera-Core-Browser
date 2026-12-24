//! Diagnostics view with build/identity parity summary, theme mode selector, and redacted export.

use core_domain::ChromeThemeMode;
use iced::{Element, Length, widget::Column};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, card_title, compact_chip, hrow, mono_badge, muted_text,
        styled_button,
    },
    state::{
        CORE_VERSION, FocusTarget, appearance_label, engine_label, theme_mode_label,
        truncate_commitment,
    },
    theme::{BadgeTone, ButtonVariant, InkVioletPalette},
};

impl LauncherApp {
    pub(crate) fn diagnostics_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
    ) -> Element<'a, LauncherMessage> {
        let active_profile = self
            .selected_profile_id()
            .and_then(|id| self.profiles().iter().find(|row| &row.profile_id == id));
        let preset = active_profile
            .map(|row| row.device_preset_id.as_str())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.device_sim().preset_id.as_str());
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
                .push(card_title("Build & Parity Status"))
                .push(hrow(
                    8.0,
                    vec![
                        mono_badge(palette, format!("v{CORE_VERSION}"), BadgeTone::Accent),
                        badge_pill(palette, "Multi-call CLI + MCP (35 tools)", BadgeTone::Ok),
                        badge_pill(
                            palette,
                            format!("Engine: {}", engine_label(self.selected_engine())),
                            BadgeTone::Neutral,
                        ),
                        mono_badge(palette, preset, BadgeTone::Neutral),
                        mono_badge(palette, format!("Seed: {commitment}"), BadgeTone::Neutral),
                        badge_pill(palette, appearance, BadgeTone::Ok),
                    ],
                ))
                .push(muted_text(
                    palette,
                    "18 validated parity surfaces cover Client Hints, WebGL2, audio, codecs, battery, network, matchMedia, orientation, WebRTC IP, ClientRects, fonts, emoji fallback, line-break style, headless frame, WebAuthn, Bluetooth, storage quota, and telemetry opt-out.",
                ))
                .push(muted_text(
                    palette,
                    "Only a truncated commitment prefix appears here. Raw identity seeds stay inside the daemon.",
                )),
        );

        let theme_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(card_title("Appearance"))
                .push(hrow(
                    8.0,
                    [
                        ChromeThemeMode::System,
                        ChromeThemeMode::Dark,
                        ChromeThemeMode::Light,
                    ]
                    .into_iter()
                    .map(|mode| {
                        compact_chip(
                            palette,
                            theme_mode_label(mode),
                            LauncherMessage::SetChromeThemeMode(mode),
                            self.chrome_theme().mode == mode,
                            false,
                        )
                    })
                    .collect(),
                ))
                .push(muted_text(
                    palette,
                    "Changes launcher chrome only. Dark-to-light sweeps right to left; light-to-dark sweeps left to right.",
                )),
        );

        let export_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(card_title("Export Diagnostics"))
                .push(muted_text(
                    palette,
                    "Writes a sanitized JSON report to your local diagnostics folder with owner-only permissions on Unix.",
                ))
                .push(styled_button(
                    palette,
                    "Export redacted report",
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
                .push(card_title("Keyboard Shortcuts"))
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
            .push(build_card)
            .push(theme_card)
            .push(export_card)
            .push(shortcuts)
            .into()
    }
}
