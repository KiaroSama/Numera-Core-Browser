//! Native Ink-Violet desktop launcher state, views, and accessibility API.
#![forbid(unsafe_code)]

pub mod actions;
pub mod components;
pub mod profiles;
pub mod state;
pub mod theme;
pub mod updates;
pub mod views;

/// Backwards-compatible re-export module for Support & Donate helpers.
pub mod donate {
    pub use crate::views::donate_view::*;
}

pub use actions::{CoreClientActions, LauncherActions};
pub use components::format_bytes;
pub use profiles::{ProfileRow, verify_website_identity_unchanged};
pub use state::{
    CORE_VERSION, CachePanelState, FocusTarget, InstallComponent, ModularSetupState, UiLocale,
    UiView, appearance_label, cache_category_label, engine_label, format_rtl_isolated,
    theme_mode_label, truncate_commitment,
};
pub use theme::{
    BadgeTone, ButtonVariant, InkVioletPalette, ResolvedChromeMode, contrast_ratio, load_palette,
    parse_hex_color, to_iced_theme,
};
pub use updates::{ComponentUpdateRow, UpdatePanelState};
pub use views::donate_view::{
    copy_button_label, render_support_link, render_wallet_line, wallet_copied_status,
};

use core_contracts::{CacheCategory, CachePurgeRequest, CoreError};
use core_domain::{ChromeTheme, ChromeThemeMode, EngineFamily, ErrorCode, ProfileId, support_info};
use core_updater::UpdateComponent;
use iced::{Subscription, Theme, keyboard};

use crate::state::error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherMessage {
    SetChromeThemeMode(ChromeThemeMode),
    SetHostSystemDark(bool),
    SetLocale(UiLocale),
    SelectView(UiView),
    SelectEngine(EngineFamily),
    SelectProfile(ProfileId),
    LaunchSelectedProfile,
    StopSelectedProfile,
    FocusNext,
    FocusPrevious,
    ActivateFocused,
    CheckComponentUpdate(UpdateComponent),
    ApplyComponentUpdate(UpdateComponent),
    ToggleAutoStable(UpdateComponent),
    ToggleInstallComponent(InstallComponent),
    InspectCache,
    PurgeCache {
        categories: Option<Vec<CacheCategory>>,
        dry_run: bool,
    },
    RefreshFromDaemon,
    ExportDiagnostics,
    ToggleDonate,
    CopyWalletAddress {
        network: String,
        address: String,
    },
}

#[derive(Debug, Clone)]
pub struct LauncherApp {
    chrome_theme: ChromeTheme,
    palette: InkVioletPalette,
    host_dark: bool,
    profiles: Vec<ProfileRow>,
    selected_profile: Option<ProfileId>,
    selected_engine: EngineFamily,
    locale: UiLocale,
    active_view: UiView,
    focus: usize,
    daemon_connected: bool,
    update_panel: UpdatePanelState,
    modular_setup: ModularSetupState,
    cache_panel: CachePanelState,
    show_donate: bool,
    copied_wallet_network: Option<String>,
    last_status: String,
}

impl LauncherApp {
    pub fn new(profiles: Vec<ProfileRow>, host_dark: bool) -> Result<Self, CoreError> {
        let palette = load_palette(ChromeThemeMode::System, host_dark)?;
        let chrome_theme = ChromeTheme {
            token_revision: palette.token_revision.clone(),
            mode: ChromeThemeMode::System,
            profile_color_hex: None,
            profile_avatar_id: None,
        };
        let selected_profile = profiles.first().map(|row| row.profile_id.clone());
        let selected_engine = profiles
            .first()
            .map_or(EngineFamily::Chromium, |row| row.engine_family);
        let last_status = if profiles.is_empty() {
            "No profiles loaded. Connect numera-core-daemon and refresh."
        } else {
            "Select a profile to launch or stop."
        }
        .into();
        Ok(Self {
            chrome_theme,
            palette,
            host_dark,
            profiles,
            selected_profile,
            selected_engine,
            locale: UiLocale::EnglishLtr,
            active_view: UiView::Profiles,
            focus: 0,
            daemon_connected: false,
            update_panel: UpdatePanelState::default_rows(),
            modular_setup: ModularSetupState::default(),
            cache_panel: CachePanelState::default(),
            show_donate: false,
            copied_wallet_network: None,
            last_status,
        })
    }

    pub fn set_daemon_connected(&mut self, connected: bool) {
        self.daemon_connected = connected;
    }

    pub fn sync_profiles(&mut self, profiles: Vec<ProfileRow>) {
        let selected = profiles
            .iter()
            .find(|row| self.selected_profile.as_ref() == Some(&row.profile_id))
            .or_else(|| profiles.first());
        self.selected_profile = selected.map(|row| row.profile_id.clone());
        if let Some(row) = selected {
            self.selected_engine = row.engine_family;
        }
        self.daemon_connected = true;
        self.last_status = if profiles.is_empty() {
            "Connected. No registered profiles yet.".into()
        } else {
            format!("Loaded {} profiles.", profiles.len())
        };
        self.profiles = profiles;
    }

    pub fn view_with_refresh(&self) -> iced::Element<'_, LauncherMessage> {
        self.view()
    }

    pub fn chrome_theme(&self) -> &ChromeTheme {
        &self.chrome_theme
    }
    pub fn palette(&self) -> &InkVioletPalette {
        &self.palette
    }
    pub fn profiles(&self) -> &[ProfileRow] {
        &self.profiles
    }
    pub fn selected_profile_id(&self) -> Option<&ProfileId> {
        self.selected_profile.as_ref()
    }
    pub fn focus_order(&self) -> &[FocusTarget] {
        &FocusTarget::ALL
    }
    pub fn focused_target(&self) -> FocusTarget {
        FocusTarget::ALL[self.focus]
    }
    pub fn focus_ring_hex(&self) -> &str {
        &self.palette.focus_ring_hex
    }
    pub fn locale(&self) -> UiLocale {
        self.locale
    }
    pub fn active_view(&self) -> UiView {
        self.active_view
    }
    pub fn daemon_connected(&self) -> bool {
        self.daemon_connected
    }
    pub fn selected_engine(&self) -> EngineFamily {
        self.selected_engine
    }
    pub fn update_panel(&self) -> &UpdatePanelState {
        &self.update_panel
    }
    pub fn modular_setup(&self) -> &ModularSetupState {
        &self.modular_setup
    }
    pub fn cache_panel(&self) -> &CachePanelState {
        &self.cache_panel
    }
    pub fn show_donate(&self) -> bool {
        self.show_donate
    }
    pub fn copied_wallet_network(&self) -> Option<&str> {
        self.copied_wallet_network.as_deref()
    }
    pub fn last_status(&self) -> &str {
        &self.last_status
    }

    pub fn apply_message(&mut self, msg: LauncherMessage) -> Result<(), CoreError> {
        self.apply_message_with_actions(msg, &mut CoreClientActions::from_env())
    }

    pub fn apply_message_with_actions(
        &mut self,
        msg: LauncherMessage,
        actions: &mut dyn LauncherActions,
    ) -> Result<(), CoreError> {
        let update = match &msg {
            LauncherMessage::CheckComponentUpdate(component)
            | LauncherMessage::ApplyComponentUpdate(component)
            | LauncherMessage::ToggleAutoStable(component) => Some(*component),
            _ => None,
        };
        let is_cache = matches!(
            &msg,
            LauncherMessage::InspectCache | LauncherMessage::PurgeCache { .. }
        );
        let result = self.handle(msg, actions);
        if let Err(failure) = &result {
            self.last_status.clone_from(&failure.message);
            if let Some(component) = update {
                self.update_panel
                    .set_status(component, failure.message.clone());
            }
            if is_cache {
                self.cache_panel.status_message.clone_from(&failure.message);
            }
        }
        result
    }

    fn handle(
        &mut self,
        msg: LauncherMessage,
        actions: &mut dyn LauncherActions,
    ) -> Result<(), CoreError> {
        use LauncherMessage::*;
        match msg {
            SetChromeThemeMode(mode) => {
                self.palette = load_palette(mode, self.host_dark)?;
                self.chrome_theme.mode = mode;
            }
            SetHostSystemDark(dark) => {
                self.palette = load_palette(self.chrome_theme.mode, dark)?;
                self.host_dark = dark;
            }
            SetLocale(locale) => self.locale = locale,
            SelectView(view) => {
                self.active_view = view;
                self.show_donate = view == UiView::Donate;
            }
            SelectEngine(engine) => {
                self.selected_engine = engine;
                self.selected_profile = self
                    .profiles
                    .iter()
                    .find(|row| row.engine_family == engine)
                    .map(|row| row.profile_id.clone());
            }
            SelectProfile(id) => {
                let profile = self
                    .profiles
                    .iter()
                    .find(|row| row.profile_id == id)
                    .ok_or_else(|| {
                        error(
                            ErrorCode::InvalidConfiguration,
                            "The selected profile is unavailable.",
                        )
                    })?;
                self.selected_engine = profile.engine_family;
                self.selected_profile = Some(id);
            }
            FocusNext => self.focus = (self.focus + 1) % FocusTarget::ALL.len(),
            FocusPrevious => {
                self.focus = (self.focus + FocusTarget::ALL.len() - 1) % FocusTarget::ALL.len()
            }
            ActivateFocused => {
                return self.apply_message_with_actions(self.focused_message(), actions);
            }
            LaunchSelectedProfile | StopSelectedProfile => {
                let id = self.selected_profile.as_ref().ok_or_else(|| {
                    error(
                        ErrorCode::InvalidConfiguration,
                        "Select a registered profile first.",
                    )
                })?;
                self.last_status = if msg == LaunchSelectedProfile {
                    actions.launch_profile(id)?
                } else {
                    actions.stop_profile(id)?
                };
            }
            CheckComponentUpdate(component) | ApplyComponentUpdate(component) => {
                let status = if matches!(msg, CheckComponentUpdate(_)) {
                    actions.check_updates(component)?
                } else {
                    actions.apply_update(component)?
                };
                self.update_panel.set_status(component, status.clone());
                self.last_status = status;
            }
            ToggleAutoStable(component) => {
                let current = self
                    .update_panel
                    .components
                    .iter()
                    .find(|row| row.component == component)
                    .is_some_and(|row| row.auto_stable_enabled);
                actions.set_auto_stable(component, !current)?;
                self.update_panel.toggle_auto_stable(component);
                let status = if current {
                    "Automatic stable updates off."
                } else {
                    "Automatic stable updates on."
                };
                self.update_panel.set_status(component, status);
                self.last_status = status.into();
            }
            ToggleInstallComponent(component) => {
                self.modular_setup.toggle(component);
                let total = format_bytes(self.modular_setup.total_estimated_bytes());
                self.last_status = format!("Updated component setup (~{total} est.).");
            }
            InspectCache => {
                let report = actions.inspect_cache()?;
                let total = format_bytes(report.total_bytes);
                let msg = format!(
                    "Cache scan complete: {total} across {} files ({} locked skipped).",
                    report.file_count, report.skipped_locked_count
                );
                self.cache_panel.report = Some(report);
                self.cache_panel.status_message.clone_from(&msg);
                self.last_status = msg;
                self.active_view = UiView::Cache;
            }
            PurgeCache {
                categories,
                dry_run,
            } => {
                let report = actions.purge_cache(CachePurgeRequest {
                    categories,
                    dry_run,
                })?;
                let reclaimed = format_bytes(report.reclaimed_bytes);
                let verb = if dry_run { "Preview" } else { "Cleaned" };
                let msg = format!(
                    "{verb}: {reclaimed} across {} files ({} locked skipped).",
                    report.deleted_files, report.skipped_locked_count
                );
                self.cache_panel.last_purge = Some(report);
                self.cache_panel.status_message.clone_from(&msg);
                self.last_status = msg;
                self.active_view = UiView::Cache;
            }
            RefreshFromDaemon => match actions.refresh_profiles() {
                Ok(profiles) => self.sync_profiles(profiles),
                Err(failure) => {
                    self.daemon_connected = false;
                    return Err(failure);
                }
            },
            ExportDiagnostics => {
                let target = std::env::current_dir().map_err(|_| {
                    error(
                        ErrorCode::InvalidConfiguration,
                        "No diagnostics export directory is available.",
                    )
                })?;
                let saved = actions.export_diagnostics(&target)?;
                self.last_status = format!("Diagnostics saved to {}", saved.display());
            }
            ToggleDonate => {
                self.show_donate = !self.show_donate;
                self.active_view = if self.show_donate {
                    UiView::Donate
                } else {
                    UiView::Profiles
                };
                self.last_status = match (self.locale, self.show_donate) {
                    (UiLocale::EnglishLtr, true) => "Support & Donate panel opened.",
                    (UiLocale::EnglishLtr, false) => "Support & Donate panel closed.",
                    (UiLocale::PersianRtl, true) => {
                        "\u{200f}\u{2067}بخش حمایت و دونیت باز شد.\u{2069}"
                    }
                    (UiLocale::PersianRtl, false) => {
                        "\u{200f}\u{2067}بخش حمایت و دونیت بسته شد.\u{2069}"
                    }
                }
                .into();
            }
            CopyWalletAddress { network, address } => {
                let wallet = support_info()
                    .wallets
                    .iter()
                    .find(|entry| entry.network == network && entry.address == address)
                    .ok_or_else(|| {
                        error(
                            ErrorCode::InvalidConfiguration,
                            "The requested donation wallet is not in the canonical registry.",
                        )
                    })?;
                self.copied_wallet_network = Some(wallet.network.to_owned());
                self.last_status = wallet_copied_status(self.locale, wallet);
            }
        }
        Ok(())
    }

    fn focused_message(&self) -> LauncherMessage {
        self.message_for(self.focused_target())
    }

    pub(crate) fn message_for(&self, target: FocusTarget) -> LauncherMessage {
        match target {
            FocusTarget::EnginePicker => {
                LauncherMessage::SelectEngine(match self.selected_engine {
                    EngineFamily::Chromium => EngineFamily::Firefox,
                    EngineFamily::Firefox => EngineFamily::Chromium,
                })
            }
            FocusTarget::LaunchProfile => LauncherMessage::LaunchSelectedProfile,
            FocusTarget::SwitchTheme => {
                LauncherMessage::SetChromeThemeMode(match self.chrome_theme.mode {
                    ChromeThemeMode::System => ChromeThemeMode::Dark,
                    ChromeThemeMode::Dark => ChromeThemeMode::Light,
                    ChromeThemeMode::Light => ChromeThemeMode::System,
                })
            }
            FocusTarget::CheckUpdates => {
                LauncherMessage::CheckComponentUpdate(match self.selected_engine {
                    EngineFamily::Chromium => UpdateComponent::Chromium,
                    EngineFamily::Firefox => UpdateComponent::Firefox,
                })
            }
            FocusTarget::InspectCache => LauncherMessage::InspectCache,
            FocusTarget::ExportDiagnostics => LauncherMessage::ExportDiagnostics,
            FocusTarget::ToggleDonate => LauncherMessage::ToggleDonate,
        }
    }

    pub fn render_profile_path_label(&self, profile: &ProfileRow) -> String {
        let path = profile.data_dir.to_string_lossy();
        match self.locale {
            UiLocale::EnglishLtr => format!("Profile path: {path}"),
            UiLocale::PersianRtl => format_rtl_isolated("مسیر پروفایل:", &path),
        }
    }

    pub fn theme(&self) -> Theme {
        to_iced_theme(&self.palette).unwrap_or(Theme::Dark)
    }

    pub fn subscription(&self) -> Subscription<LauncherMessage> {
        Subscription::batch([
            iced::keyboard::listen().filter_map(keypress),
            iced::system::theme_changes().map(host_theme_message),
        ])
    }
}

pub fn host_theme_message(mode: iced::theme::Mode) -> LauncherMessage {
    LauncherMessage::SetHostSystemDark(matches!(
        mode,
        iced::theme::Mode::Dark | iced::theme::Mode::None
    ))
}

fn keypress(event: keyboard::Event) -> Option<LauncherMessage> {
    use keyboard::key::Named;
    let keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(key),
        modifiers,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    match key {
        Named::F5 => Some(LauncherMessage::RefreshFromDaemon),
        Named::Tab if modifiers.shift() => Some(LauncherMessage::FocusPrevious),
        Named::Tab => Some(LauncherMessage::FocusNext),
        Named::Enter | Named::Space => Some(LauncherMessage::ActivateFocused),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_app_handles_navigation_focus_and_error_paths() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        assert!(!app.daemon_connected());
        assert!(app.selected_profile_id().is_none());
        assert!(app.profiles().is_empty());
        assert!(!app.focus_order().is_empty());
        assert!(!app.focus_ring_hex().is_empty());
        assert_eq!(app.locale(), UiLocale::EnglishLtr);
        assert_eq!(app.active_view(), UiView::Profiles);
        assert_eq!(app.selected_engine(), EngineFamily::Chromium);
        assert!(app.modular_setup().total_estimated_bytes() > 0);
        assert_eq!(app.cache_panel().report, None);
        let _ = app.update_panel();
        let _ = app.theme();
        let _ = app.subscription();

        let mut actions = CoreClientActions::new(None, None);
        app.apply_message_with_actions(LauncherMessage::SetHostSystemDark(false), &mut actions)?;
        app.apply_message_with_actions(
            LauncherMessage::SelectEngine(EngineFamily::Firefox),
            &mut actions,
        )?;
        assert_eq!(app.selected_engine(), EngineFamily::Firefox);
        app.apply_message_with_actions(LauncherMessage::FocusNext, &mut actions)?;
        let next = app.focused_target();
        app.apply_message_with_actions(LauncherMessage::FocusPrevious, &mut actions)?;
        assert_ne!(app.focused_target(), next);
        app.apply_message_with_actions(
            LauncherMessage::ToggleInstallComponent(InstallComponent::Firefox),
            &mut actions,
        )?;
        app.apply_message_with_actions(LauncherMessage::SelectView(UiView::Cache), &mut actions)?;
        assert!(
            app.apply_message_with_actions(LauncherMessage::InspectCache, &mut actions)
                .is_err()
        );
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::PurgeCache {
                    categories: None,
                    dry_run: true,
                },
                &mut actions,
            )
            .is_err()
        );
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::CheckComponentUpdate(UpdateComponent::Chromium),
                &mut actions,
            )
            .is_err()
        );
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::ApplyComponentUpdate(UpdateComponent::Chromium),
                &mut actions,
            )
            .is_err()
        );
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::ToggleAutoStable(UpdateComponent::Firefox),
                &mut actions,
            )
            .is_err()
        );
        assert!(
            app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut actions)
                .is_err()
        );
        assert!(
            app.apply_message_with_actions(LauncherMessage::ExportDiagnostics, &mut actions)
                .is_err()
        );
        let pid = ProfileId::new_v4();
        assert!(
            app.apply_message_with_actions(LauncherMessage::SelectProfile(pid), &mut actions)
                .is_err()
        );
        Ok(())
    }
}
