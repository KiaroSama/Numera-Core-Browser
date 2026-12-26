//! Diagnostics view with appearance, live font-size presets, parity status, and redacted export.

use core_domain::ChromeThemeMode;
use iced::{
    Element, Length,
    widget::{Column, tooltip},
};

use crate::{
    LauncherApp, LauncherMessage,
    components::{
        badge_pill, card_frame, card_title, compact_chip, hrow, mono_badge, muted_text,
        styled_button, with_tooltip,
    },
    prefs::FONT_SCALE_PRESETS,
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
        scale: f32,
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
                .push(card_title("Build & Parity Status", scale))
                .push(hrow(
                    8.0,
                    vec![
                        mono_badge(palette, format!("v{CORE_VERSION}"), BadgeTone::Accent, scale),
                        badge_pill(palette, "CLI + MCP (35 tools)", BadgeTone::Ok, scale),
                        badge_pill(
                            palette,
                            format!("Engine: {}", engine_label(self.selected_engine())),
                            BadgeTone::Neutral,
                            scale,
                        ),
                        mono_badge(palette, preset, BadgeTone::Neutral, scale),
                        mono_badge(
                            palette,
                            format!("Seed: {commitment}"),
                            BadgeTone::Neutral,
                            scale,
                        ),
                        badge_pill(palette, appearance, BadgeTone::Ok, scale),
                    ],
                ))
                .push(muted_text(
                    palette,
                    "18 validated parity surfaces cover Client Hints, WebGL2, audio, codecs, battery, network, matchMedia, orientation, WebRTC IP, ClientRects, fonts, emoji fallback, line-break style, headless frame, WebAuthn, Bluetooth, storage quota, and telemetry opt-out.",
                    scale,
                ))
                .push(muted_text(
                    palette,
                    "Only a truncated commitment prefix appears here. Raw identity seeds stay inside the daemon.",
                    scale,
                )),
        );

        let theme_row = hrow(
            8.0,
            [
                ChromeThemeMode::System,
                ChromeThemeMode::Dark,
                ChromeThemeMode::Light,
            ]
            .into_iter()
            .map(|mode| {
                let chip = compact_chip(
                    palette,
                    theme_mode_label(mode),
                    LauncherMessage::SetChromeThemeMode(mode),
                    self.chrome_theme().mode == mode,
                    false,
                    scale,
                );
                with_tooltip(
                    palette,
                    chip,
                    format!("Use {} theme for the launcher", theme_mode_label(mode)),
                    tooltip::Position::Top,
                )
            })
            .collect(),
        );

        let font_row = hrow(
            8.0,
            FONT_SCALE_PRESETS
                .into_iter()
                .map(|pct| {
                    let lbl = match pct {
                        85 => "Small (85%)",
                        100 => "Default (100%)",
                        115 => "Large (115%)",
                        _ => "Extra large (130%)",
                    };
                    let chip = compact_chip(
                        palette,
                        lbl,
                        LauncherMessage::SetFontScale(pct),
                        self.font_scale_pct() == pct,
                        false,
                        scale,
                    );
                    with_tooltip(
                        palette,
                        chip,
                        format!("Set interface text size to {pct}%"),
                        tooltip::Position::Top,
                    )
                })
                .collect(),
        );

        let theme_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(card_title("Appearance & Text Size", scale))
                .push(theme_row)
                .push(font_row)
                .push(muted_text(
                    palette,
                    "Changes launcher chrome only. Dark-to-light sweeps right to left; light-to-dark sweeps left to right. Saved automatically.",
                    scale,
                )),
        );

        let export_detail = if cfg!(windows) {
            "Writes a sanitized JSON report to your local diagnostics folder."
        } else {
            "Writes a sanitized JSON report to your local diagnostics folder with owner-only permissions."
        };
        let export_btn = with_tooltip(
            palette,
            styled_button(
                palette,
                "Export report",
                LauncherMessage::ExportDiagnostics,
                ButtonVariant::Primary,
                self.focused_target() == FocusTarget::ExportDiagnostics,
                scale,
            ),
            "Save a redacted JSON diagnostics file",
            tooltip::Position::Top,
        );
        let export_card = card_frame(
            palette,
            Column::new()
                .spacing(10)
                .width(Length::Fill)
                .push(card_title("Export Diagnostics", scale))
                .push(muted_text(palette, export_detail, scale))
                .push(export_btn),
        );

        let shortcuts = card_frame(
            palette,
            Column::new()
                .spacing(6)
                .width(Length::Fill)
                .push(card_title("Keyboard Shortcuts", scale))
                .push(muted_text(
                    palette,
                    "Tab / Shift+Tab: move focus ring",
                    scale,
                ))
                .push(muted_text(
                    palette,
                    "Enter / Space: activate focused control",
                    scale,
                ))
                .push(muted_text(
                    palette,
                    "F5: reconnect and refresh daemon status",
                    scale,
                ))
                .push(muted_text(
                    palette,
                    "Ctrl+= / Ctrl+- / Ctrl+0: adjust text size",
                    scale,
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
