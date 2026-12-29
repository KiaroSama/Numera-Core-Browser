//! Runtime Console with authentic Chromium/Firefox emblems and built-in OS/device simulation.

use core_domain::EngineFamily;
use core_updater::UpdateComponent;
use iced::{
    Element, Length,
    widget::{Column, container, row, space},
};

use crate::{
    LauncherApp, LauncherMessage,
    actions_helpers::find_installed_engine_binary,
    components::{
        badge_pill, card_frame, card_title, compact_chip, divider, hrow, mono_text, muted_text, sc,
        styled_button, toggle_switch, ui_medium,
    },
    icons::{ENGINE_CHROMIUM_SVG, ENGINE_FIREFOX_SVG, full_color_icon},
    state::{FocusTarget, OsFamilyFilter},
    theme::{BadgeTone, ButtonVariant, InkVioletPalette, raised_style},
};

impl LauncherApp {
    pub(crate) fn runtime_view<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let sim_card = self.device_simulation_card(palette, scale);

        let engine_cards = row![
            self.engine_card(
                palette,
                scale,
                EngineFamily::Chromium,
                UpdateComponent::Chromium,
                ENGINE_CHROMIUM_SVG,
                "Numera Chrome",
                "Launch Numera Chrome",
                "Blink runtime with identity, font, and privacy switches.",
            ),
            self.engine_card(
                palette,
                scale,
                EngineFamily::Firefox,
                UpdateComponent::Firefox,
                ENGINE_FIREFOX_SVG,
                "Numera Firefox",
                "Launch Numera Firefox",
                "Gecko runtime with StaticPrefs and telemetry disabled.",
            ),
        ]
        .spacing(16)
        .width(Length::Fill);

        let status_panel = self.connection_status_panel(palette, scale);

        Column::new()
            .spacing(16)
            .width(Length::Fill)
            .push(sim_card)
            .push(engine_cards)
            .push(status_panel)
            .into()
    }

    fn device_simulation_card<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let sim = self.device_sim();
        let catalog = core_identity::builtin_catalog().ok();
        let os_presets = catalog
            .as_ref()
            .map(|c| c.presets_by_os_family(sim.os_family.as_key()))
            .unwrap_or_default();
        let active_preset = os_presets
            .iter()
            .find(|p| p.preset_id.as_str() == sim.preset_id)
            .copied()
            .or_else(|| os_presets.first().copied());

        let os_tabs = hrow(
            6.0,
            OsFamilyFilter::ALL
                .into_iter()
                .map(|os| {
                    compact_chip(
                        palette,
                        os.label(),
                        LauncherMessage::SelectOsFamily(os),
                        sim.os_family == os,
                        false,
                        scale,
                    )
                })
                .collect(),
        );

        let (honesty_label, honesty_tone) = match sim.os_family {
            OsFamilyFilter::Windows | OsFamilyFilter::Linux => ("Native desktop", BadgeTone::Ok),
            OsFamilyFilter::Macos => ("OS persona (desktop engine)", BadgeTone::Accent),
            OsFamilyFilter::Android => ("Android emulated", BadgeTone::Accent),
            OsFamilyFilter::Ios => ("TestingOnly · Non-Safari", BadgeTone::Warn),
        };

        let preset_chips = hrow(
            6.0,
            os_presets
                .iter()
                .map(|preset| {
                    let short = short_preset_label(preset.preset_id.as_str(), &preset.display_name);
                    compact_chip(
                        palette,
                        short,
                        LauncherMessage::SelectDevicePreset(preset.preset_id.to_string()),
                        preset.preset_id.as_str() == sim.preset_id,
                        false,
                        scale,
                    )
                })
                .collect(),
        );

        let (viewport_txt, dpr_txt, platform_txt, touch_txt) = if let Some(preset) = active_preset {
            let (mut vw, mut vh) = (
                preset.geometry.viewport_width,
                preset.geometry.viewport_height,
            );
            if (sim.portrait && vw > vh) || (!sim.portrait && vh > vw) {
                std::mem::swap(&mut vw, &mut vh);
            }
            (
                format!("{vw}x{vh}"),
                format!("{:.2}x", preset.geometry.device_pixel_ratio),
                display_platform_label(sim.os_family, &preset.navigator_platform),
                format!(
                    "{}pt / {}",
                    preset.interaction.max_touch_points,
                    preset.interaction.pointer.as_css_keyword()
                ),
            )
        } else {
            ("--".into(), "--".into(), "--".into(), "--".into())
        };

        let mut controls = vec![preset_chips.into(), space().width(Length::Fill).into()];
        if sim.is_mobile() {
            controls.push(toggle_switch(
                palette,
                if sim.portrait {
                    "Portrait"
                } else {
                    "Landscape"
                },
                sim.portrait,
                LauncherMessage::ToggleDeviceOrientation,
                false,
                scale,
            ));
        }

        let metrics = hrow(
            10.0,
            vec![
                self.metric_cell(palette, scale, "Viewport", &viewport_txt),
                self.metric_cell(palette, scale, "Scale (DPR)", &dpr_txt),
                self.metric_cell(palette, scale, "Platform", &platform_txt),
                self.metric_cell(palette, scale, "Touch / pointer", &touch_txt),
            ],
        );

        let note = match sim.os_family {
            OsFamilyFilter::Ios => {
                "Uses desktop Chromium or Firefox viewport, touch, and font persona. Not Apple Safari or WebKit."
            }
            OsFamilyFilter::Macos => {
                "Applies MacIntel platform, Retina DPR, and macOS font persona on Windows or Linux."
            }
            OsFamilyFilter::Android => {
                "Applies Android viewport, DPR, coarse touch, and mobile Client Hints."
            }
            OsFamilyFilter::Linux => {
                "Applies Linux x86_64 desktop geometry and LF line-ending parity."
            }
            OsFamilyFilter::Windows => {
                "64-bit Windows desktop geometry with CRLF parity (browsers expose navigator.platform as Win32 by web standard)."
            }
        };

        card_frame(
            palette,
            Column::new()
                .spacing(12)
                .width(Length::Fill)
                .push(hrow(
                    10.0,
                    vec![
                        card_title("Device & OS simulation", scale).into(),
                        space().width(Length::Fill).into(),
                        badge_pill(palette, honesty_label, honesty_tone, scale),
                    ],
                ))
                .push(os_tabs)
                .push(hrow(8.0, controls))
                .push(metrics)
                .push(muted_text(palette, note, scale)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn engine_card<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
        engine: EngineFamily,
        component: UpdateComponent,
        icon_svg: &'static [u8],
        title: &'static str,
        launch_label: &'static str,
        subtitle: &'static str,
    ) -> Element<'a, LauncherMessage> {
        let tile_style = raised_style(palette);
        let installed_bin = find_installed_engine_binary(engine).is_some();

        let version = self
            .update_panel()
            .components
            .iter()
            .find(|entry| entry.component == component)
            .map(|entry| entry.installed_version.as_str())
            .filter(|value| !value.is_empty());

        let (pill_text, pill_tone) = match version {
            Some(ver) => (format!("v{ver}"), BadgeTone::Ok),
            None if installed_bin => ("Installed".into(), BadgeTone::Ok),
            None if self.daemon_connected() => ("Managed".into(), BadgeTone::Accent),
            None => ("Not installed".into(), BadgeTone::Neutral),
        };

        let icon_tile = container(full_color_icon(icon_svg, 32.0))
            .width(48)
            .height(48)
            .align_x(iced::Alignment::Center)
            .align_y(iced::Alignment::Center)
            .style(move |_| tile_style);

        let is_focused =
            self.focused_target() == FocusTarget::LaunchProfile && self.selected_engine() == engine;

        let launch_btn = styled_button(
            palette,
            launch_label,
            LauncherMessage::LaunchEngine(engine),
            ButtonVariant::Primary,
            is_focused,
            scale,
        );
        let updates_btn = styled_button(
            palette,
            "Check updates",
            LauncherMessage::CheckComponentUpdate(component),
            ButtonVariant::Secondary,
            false,
            scale,
        );

        let card_body = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(hrow(
                12.0,
                vec![
                    icon_tile.into(),
                    Column::new()
                        .spacing(2)
                        .width(Length::Fill)
                        .push(card_title(title, scale))
                        .push(muted_text(palette, subtitle, scale))
                        .into(),
                    badge_pill(palette, pill_text, pill_tone, scale),
                ],
            ))
            .push(divider(palette))
            .push(hrow(8.0, vec![launch_btn, updates_btn]))
            .push(muted_text(palette, self.engine_status(engine), scale));

        container(card_frame(palette, card_body))
            .width(Length::FillPortion(1))
            .into()
    }

    fn connection_status_panel<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
    ) -> Element<'a, LauncherMessage> {
        let daemon_tone = if self.daemon_connected() {
            BadgeTone::Ok
        } else {
            BadgeTone::Warn
        };
        let daemon_label = if self.daemon_connected() {
            "Connected"
        } else {
            "Standalone"
        };
        let reconnect_btn = styled_button(
            palette,
            "Reconnect",
            LauncherMessage::RefreshFromDaemon,
            ButtonVariant::Secondary,
            false,
            scale,
        );
        let body = Column::new()
            .spacing(12)
            .width(Length::Fill)
            .push(hrow(
                10.0,
                vec![
                    card_title("Connection & runtime status", scale).into(),
                    badge_pill(palette, daemon_label, daemon_tone, scale),
                    space().width(Length::Fill).into(),
                    reconnect_btn,
                ],
            ))
            .push(divider(palette))
            .push(hrow(
                10.0,
                vec![
                    self.metric_cell(palette, scale, "NCB-2 daemon", daemon_label),
                    self.metric_cell(
                        palette,
                        scale,
                        "Active sessions",
                        &self.active_session_count().to_string(),
                    ),
                    self.metric_cell(
                        palette,
                        scale,
                        "CLI / MCP binary",
                        "Numera-Browser-core-cli",
                    ),
                ],
            ));

        card_frame(palette, body)
    }

    fn metric_cell<'a>(
        &'a self,
        palette: &'a InkVioletPalette,
        scale: f32,
        label: &'static str,
        value: &str,
    ) -> Element<'a, LauncherMessage> {
        let style = raised_style(palette);
        container(
            Column::new()
                .spacing(4)
                .push(
                    ui_medium(label)
                        .size(sc(11.5, scale))
                        .color(palette.colors.text_secondary),
                )
                .push(
                    mono_text(palette, value, sc(13.0, scale)).color(palette.colors.text_primary),
                ),
        )
        .width(Length::FillPortion(1))
        .padding([10, 14])
        .style(move |_| style)
        .into()
    }
}

fn short_preset_label(preset_id: &str, fallback: &str) -> String {
    match preset_id {
        "desktop-windows-1080p" => "Windows 1080p".into(),
        "desktop-linux-1080p" => "Linux 1080p".into(),
        "desktop-macos-1440p" => "macOS Retina 1440p".into(),
        "desktop-macos-1080p" => "macOS 1080p".into(),
        "android-pixel-9" => "Pixel 9".into(),
        "android-galaxy-s24" => "Galaxy S24".into(),
        "iphone-16-pro-sim" => "iPhone 16 Pro".into(),
        "iphone-15-sim" => "iPhone 15".into(),
        _ => fallback.into(),
    }
}

/// Format the UI `Platform` cell clearly without changing JS `navigator.platform`.
pub fn display_platform_label(os: OsFamilyFilter, js_platform: &str) -> String {
    match os {
        OsFamilyFilter::Windows => format!("Windows x64 (JS: {js_platform})"),
        OsFamilyFilter::Linux => format!("Linux x64 (JS: {js_platform})"),
        OsFamilyFilter::Macos => format!("macOS (JS: {js_platform})"),
        OsFamilyFilter::Android => format!("Android (JS: {js_platform})"),
        OsFamilyFilter::Ios => format!("iOS (JS: {js_platform})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_label_clarifies_windows_x64_and_js_win32() {
        assert_eq!(
            display_platform_label(OsFamilyFilter::Windows, "Win32"),
            "Windows x64 (JS: Win32)"
        );
        assert_eq!(
            display_platform_label(OsFamilyFilter::Linux, "Linux x86_64"),
            "Linux x64 (JS: Linux x86_64)"
        );
        assert_eq!(
            display_platform_label(OsFamilyFilter::Macos, "MacIntel"),
            "macOS (JS: MacIntel)"
        );
    }
}
