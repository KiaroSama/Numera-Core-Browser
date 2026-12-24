//! Native Orbita-style desktop runtime launcher state, views, and accessibility API.
#![forbid(unsafe_code)]

pub mod actions;
mod actions_helpers;
mod app_update;
pub mod components;
pub mod fonts;
pub mod icons;
pub mod profiles;
pub mod state;
pub mod theme;
pub mod theme_styles;
pub mod theme_sweep;
pub mod updates;
pub mod views;

/// Re-export module for Support & Donate helpers.
pub mod donate {
    pub use crate::views::donate_view::*;
}

pub use actions::{CoreClientActions, LauncherActions};
pub use components::format_bytes;
pub use icons::{WINDOW_ICON_PNG, decode_window_icon_rgba};
pub use profiles::{ProfileRow, verify_website_identity_unchanged};
pub use state::{
    CORE_VERSION, CachePanelState, DeviceSimState, FocusTarget, InstallComponent,
    ModularSetupState, OsFamilyFilter, UiView, appearance_label, cache_category_label,
    engine_label, theme_mode_label, truncate_commitment,
};
pub use theme::{
    BadgeTone, ButtonVariant, InkVioletPalette, ResolvedChromeMode, contrast_ratio, load_palette,
    parse_hex_color, to_iced_theme,
};
pub use theme_sweep::{
    SWEEP_DURATION, ThemeSweepOverlay, ThemeSweepState, ease, split_sweep_bounds,
};
pub use updates::{ComponentUpdateRow, UpdatePanelState};
pub use views::donate_view::{
    copy_button_label, render_support_link, render_wallet_line, wallet_copied_status,
};

use core_contracts::{CacheCategory, CoreError};
use core_domain::{ChromeTheme, ChromeThemeMode, EngineFamily, ProfileId};
use core_updater::UpdateComponent;
use iced::{Subscription, Theme, keyboard};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherMessage {
    SetChromeThemeMode(ChromeThemeMode),
    SetHostSystemDark(bool),
    ThemeSweepTick(std::time::Instant),
    SelectView(UiView),
    SelectEngine(EngineFamily),
    SelectOsFamily(OsFamilyFilter),
    SelectDevicePreset(String),
    ToggleDeviceOrientation,
    LaunchEngine(EngineFamily),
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
    previous_palette: Option<InkVioletPalette>,
    theme_sweep: Option<ThemeSweepState>,
    sweep_now: std::time::Instant,
    host_dark: bool,
    profiles: Vec<ProfileRow>,
    selected_profile: Option<ProfileId>,
    selected_engine: EngineFamily,
    device_sim: DeviceSimState,
    chromium_status: String,
    firefox_status: String,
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
        Ok(Self {
            chrome_theme,
            palette,
            previous_palette: None,
            theme_sweep: None,
            sweep_now: std::time::Instant::now(),
            host_dark,
            profiles,
            selected_profile,
            selected_engine,
            device_sim: DeviceSimState::default(),
            chromium_status: "Ready to launch.".into(),
            firefox_status: "Ready to launch.".into(),
            active_view: UiView::Runtime,
            focus: 0,
            daemon_connected: false,
            update_panel: UpdatePanelState::default_rows(),
            modular_setup: ModularSetupState::default(),
            cache_panel: CachePanelState::default(),
            show_donate: false,
            copied_wallet_network: None,
            last_status: "Standby. Choose a device preset and launch Chromium or Firefox.".into(),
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
        let active = profiles.iter().filter(|row| row.active_session).count();
        self.last_status = format!("Connected to Numera Browser ({active} active sessions).");
        self.profiles = profiles;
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
    pub fn active_session_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|row| row.active_session)
            .count()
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
    pub fn active_view(&self) -> UiView {
        self.active_view
    }
    pub fn daemon_connected(&self) -> bool {
        self.daemon_connected
    }
    pub fn selected_engine(&self) -> EngineFamily {
        self.selected_engine
    }
    pub fn device_sim(&self) -> &DeviceSimState {
        &self.device_sim
    }
    pub fn active_sweep(&self) -> Option<ThemeSweepState> {
        self.theme_sweep
    }
    pub fn previous_palette(&self) -> Option<&InkVioletPalette> {
        self.previous_palette.as_ref()
    }
    pub fn engine_status(&self, engine: EngineFamily) -> &str {
        match engine {
            EngineFamily::Chromium => &self.chromium_status,
            EngineFamily::Firefox => &self.firefox_status,
        }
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

    fn set_engine_status(&mut self, engine: EngineFamily, message: String) {
        match engine {
            EngineFamily::Chromium => self.chromium_status = message,
            EngineFamily::Firefox => self.firefox_status = message,
        }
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
        let launched_engine = match &msg {
            LauncherMessage::LaunchEngine(engine) => Some(*engine),
            _ => None,
        };
        let is_cache = matches!(
            &msg,
            LauncherMessage::InspectCache | LauncherMessage::PurgeCache { .. }
        );
        let result = self.handle(msg, actions);
        if let Err(failure) = &result {
            self.last_status.clone_from(&failure.message);
            if let Some(engine) = launched_engine {
                self.set_engine_status(engine, failure.message.clone());
            }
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

    pub fn theme(&self) -> Theme {
        to_iced_theme(&self.palette).unwrap_or(Theme::Dark)
    }

    pub fn subscription(&self) -> Subscription<LauncherMessage> {
        let mut subs = vec![
            iced::keyboard::listen().filter_map(keypress),
            iced::system::theme_changes().map(host_theme_message),
        ];
        if self.theme_sweep.is_some() {
            subs.push(iced::window::frames().map(LauncherMessage::ThemeSweepTick));
        }
        Subscription::batch(subs)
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
    use iced::keyboard::{Key, Modifiers, key::Named};

    fn named_key(key: Named, modifiers: Modifiers, repeat: bool) -> keyboard::Event {
        keyboard::Event::KeyPressed {
            key: Key::Named(key),
            modified_key: Key::Named(key),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat,
        }
    }

    #[test]
    fn host_theme_and_keyboard_helpers_map_expected_messages() {
        assert_eq!(
            host_theme_message(iced::theme::Mode::Dark),
            LauncherMessage::SetHostSystemDark(true)
        );
        assert_eq!(
            host_theme_message(iced::theme::Mode::None),
            LauncherMessage::SetHostSystemDark(true)
        );
        assert_eq!(
            host_theme_message(iced::theme::Mode::Light),
            LauncherMessage::SetHostSystemDark(false)
        );

        assert_eq!(
            keypress(named_key(Named::F5, Modifiers::empty(), false)),
            Some(LauncherMessage::RefreshFromDaemon)
        );
        assert_eq!(
            keypress(named_key(Named::Tab, Modifiers::empty(), false)),
            Some(LauncherMessage::FocusNext)
        );
        assert_eq!(
            keypress(named_key(Named::Tab, Modifiers::SHIFT, false)),
            Some(LauncherMessage::FocusPrevious)
        );
        assert_eq!(
            keypress(named_key(Named::Enter, Modifiers::empty(), false)),
            Some(LauncherMessage::ActivateFocused)
        );
        assert_eq!(
            keypress(named_key(Named::Space, Modifiers::empty(), false)),
            Some(LauncherMessage::ActivateFocused)
        );
        assert_eq!(
            keypress(named_key(Named::Tab, Modifiers::empty(), true)),
            None
        );
        assert_eq!(
            keypress(named_key(Named::Escape, Modifiers::empty(), false)),
            None
        );
    }

    #[test]
    fn app_accessors_and_theme_return_consistent_state() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        assert!(!app.daemon_connected());
        app.set_daemon_connected(true);
        assert!(app.daemon_connected());
        assert_eq!(app.active_session_count(), 0);
        assert_eq!(app.focus_order().len(), FocusTarget::ALL.len());
        assert!(app.focus_ring_hex().starts_with('#'));
        assert!(!app.engine_status(EngineFamily::Chromium).is_empty());
        assert!(!app.engine_status(EngineFamily::Firefox).is_empty());
        assert!(app.copied_wallet_network().is_none());
        assert!(!app.last_status().is_empty());
        let _ = app.theme();
        let _ = app.subscription();
        let _ = app.apply_message(LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Dark));
        for view in UiView::ALL {
            let _ = app.apply_message(LauncherMessage::SelectView(view));
            let _ = app.view();
        }
        let _ = app.apply_message(LauncherMessage::SelectView(UiView::Runtime));
        let _ = app.apply_message(LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Light));
        assert!(app.active_sweep().is_some());
        assert!(app.previous_palette().is_some());
        let _ = app.view();
        let _ = app.subscription();
        let done_at =
            std::time::Instant::now() + SWEEP_DURATION + std::time::Duration::from_millis(5);
        let _ = app.apply_message(LauncherMessage::ThemeSweepTick(done_at));
        assert!(app.active_sweep().is_none());
        assert!(app.previous_palette().is_none());
        for os in OsFamilyFilter::ALL {
            let _ = app.apply_message(LauncherMessage::SelectOsFamily(os));
            let _ = app.view();
        }
        let _ = app.apply_message(LauncherMessage::SelectOsFamily(OsFamilyFilter::Macos));
        assert_eq!(app.device_sim().preset_id, "desktop-macos-1440p");
        let _ = app.apply_message(LauncherMessage::SelectOsFamily(OsFamilyFilter::Ios));
        assert!(app.device_sim().is_mobile() && app.device_sim().portrait);
        let _ = app.apply_message(LauncherMessage::ToggleDeviceOrientation);
        assert!(!app.device_sim().portrait);
        let _ = app.apply_message(LauncherMessage::SelectDevicePreset(
            "android-pixel-9".into(),
        ));
        assert!(app.device_sim().portrait);
        for view in UiView::ALL {
            let _ = app.apply_message(LauncherMessage::SelectView(view));
            let _ = app.view();
        }
        Ok(())
    }
}
