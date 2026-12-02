use std::path::PathBuf;

use core_domain::{EngineFamily, ProfileId, WebsiteAppearance};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    pub profile_id: ProfileId,
    pub display_name: String,
    pub engine_family: EngineFamily,
    pub device_preset_id: String,
    pub data_dir: PathBuf,
    pub website_appearance: WebsiteAppearance,
    pub identity_seed_commitment: String,
    pub active_session: bool,
}

pub fn format_rtl_isolated(persian_label: &str, technical_value: &str) -> String {
    format!("\u{200f}\u{2067}{persian_label} \u{2066}{technical_value}\u{2069}\u{2069}")
}

pub fn verify_website_identity_unchanged(before: &ProfileRow, after: &ProfileRow) -> bool {
    before.profile_id == after.profile_id
        && before.website_appearance == after.website_appearance
        && before.identity_seed_commitment == after.identity_seed_commitment
}

use iced::{
    Border, Color, Element, Length,
    widget::{Column, button, container, scrollable, text},
};

use crate::{FocusTarget, LauncherApp, LauncherMessage, UiLocale, parse_hex_color};
use core_domain::ChromeThemeMode;

impl LauncherApp {
    pub fn view(&self) -> Element<'_, LauncherMessage> {
        use LauncherMessage::*;
        let mode = match self.chrome_theme.mode {
            ChromeThemeMode::Dark => "Dark",
            ChromeThemeMode::Light => "Light",
            ChromeThemeMode::System => "System",
        };
        let engine = match self.selected_engine {
            EngineFamily::Chromium => "Chromium",
            EngineFamily::Firefox => "Firefox",
        };
        let mut page = Column::new()
            .spacing(10)
            .padding(20)
            .push(text("Numera Core Browser").size(28))
            .push(text(format!("{engine} profiles")))
            .push(self.control(
                FocusTarget::EnginePicker,
                self.message_for(FocusTarget::EnginePicker),
            ))
            .push(self.control(FocusTarget::LaunchProfile, LaunchSelectedProfile));
        if self.selected_profile.is_some() {
            page = page.push(self.button("Stop selected profile", StopSelectedProfile, false));
        }
        for profile in self
            .profiles
            .iter()
            .filter(|row| row.engine_family == self.selected_engine)
        {
            let selected = self.selected_profile.as_ref() == Some(&profile.profile_id);
            let state = if profile.active_session {
                "Active"
            } else {
                "No active session"
            };
            let label = format!(
                "{} | {} | {state}",
                if selected { "Selected" } else { "Select" },
                profile.display_name
            );
            page = page
                .push(self.button(label, SelectProfile(profile.profile_id.clone()), false))
                .push(self.profile_text(self.render_profile_path_label(profile)));
        }
        page = page
            .push(text(format!("Launcher theme: {mode}")))
            .push(self.control(
                FocusTarget::SwitchTheme,
                self.message_for(FocusTarget::SwitchTheme),
            ))
            .push(self.button(
                match self.locale {
                    UiLocale::EnglishLtr => "\u{200f}\u{2067}فارسی\u{2069}",
                    UiLocale::PersianRtl => "English",
                },
                SetLocale(match self.locale {
                    UiLocale::EnglishLtr => UiLocale::PersianRtl,
                    UiLocale::PersianRtl => UiLocale::EnglishLtr,
                }),
                false,
            ))
            .push(text("Component updates").size(20))
            .push(self.control(
                FocusTarget::CheckUpdates,
                self.message_for(FocusTarget::CheckUpdates),
            ));
        for row in &self.update_panel.components {
            let installed = if row.installed_version.is_empty() {
                "Not reported"
            } else {
                &row.installed_version
            };
            let available = row
                .available_version
                .as_deref()
                .map_or("Not reported", |value| value);
            let auto = if row.auto_stable_enabled {
                "Turn automatic stable updates off"
            } else {
                "Turn automatic stable updates on"
            };
            page = page
                .push(text(format!(
                    "{} | Installed: {installed} | Available: {available}",
                    row.component
                )))
                .push(self.button(
                    format!("Check {}", row.component),
                    CheckComponentUpdate(row.component),
                    false,
                ))
                .push(self.button(
                    format!("Update {}", row.component),
                    ApplyComponentUpdate(row.component),
                    false,
                ))
                .push(self.button(
                    format!("{}: {auto}", row.component),
                    ToggleAutoStable(row.component),
                    false,
                ));
            if !row.status_message.is_empty() {
                page = page.push(text(row.status_message.as_str()));
            }
        }
        page = page
            .push(self.control(FocusTarget::ExportDiagnostics, ExportDiagnostics))
            .push(self.control(FocusTarget::ToggleDonate, ToggleDonate));
        if self.show_donate() {
            page = page.push(self.donate_section());
        }
        page = page.push(text(self.last_status.as_str()).size(16));
        scrollable(container(page).width(Length::Fill)).into()
    }

    pub(crate) fn profile_text(&self, content: String) -> Element<'_, LauncherMessage> {
        let label = text(content)
            .shaping(iced::widget::text::Shaping::Advanced)
            .width(Length::Fill);
        if self.locale == UiLocale::PersianRtl {
            label
                .font(iced::Font::with_name("Vazirmatn"))
                .align_x(iced::alignment::Horizontal::Right)
                .into()
        } else {
            label.into()
        }
    }

    fn control(
        &self,
        target: FocusTarget,
        message: LauncherMessage,
    ) -> Element<'_, LauncherMessage> {
        self.button(
            target.accessible_label(self.locale),
            message,
            target == self.focused_target(),
        )
    }

    pub(crate) fn button(
        &self,
        label: impl Into<String>,
        message: LauncherMessage,
        focused: bool,
    ) -> Element<'_, LauncherMessage> {
        let ring = parse_hex_color(self.focus_ring_hex()).unwrap_or(Color::WHITE);
        let fg = parse_hex_color(&self.palette.text_primary).unwrap_or(Color::WHITE);
        let bg = parse_hex_color(&self.palette.surface_panel).unwrap_or(Color::BLACK);
        let hover = parse_hex_color(&self.palette.surface_raised).unwrap_or(bg);
        let label = text(label.into()).shaping(iced::widget::text::Shaping::Advanced);
        button(label)
            .on_press(message)
            .padding([10, 14])
            .height(44)
            .style(move |_, status| button::Style {
                background: Some(
                    if status == button::Status::Hovered {
                        hover
                    } else {
                        bg
                    }
                    .into(),
                ),
                text_color: fg,
                border: Border {
                    color: ring,
                    width: if focused { 2.0 } else { 0.0 },
                    radius: 6.0.into(),
                },
                ..button::Style::default()
            })
            .into()
    }
}
