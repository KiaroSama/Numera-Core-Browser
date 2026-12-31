//! Desktop runtime launcher state, pure-Rust theme helpers, and Tauri v2 command bridge.
#![forbid(unsafe_code)]

pub mod actions;
mod actions_helpers;
mod app_update;
pub mod external_link;
pub mod format_helpers;
pub mod icons;
pub mod managed_daemon;
pub(crate) mod persona;
pub mod prefs;
pub mod profiles;
pub mod state;
pub mod tauri_commands;
pub mod tauri_dto;
pub mod theme;
pub mod updates;

/// Re-export module for Support & Donate helpers.
pub mod donate {
    pub use crate::format_helpers::{
        copy_button_label, render_support_link, render_wallet_line, wallet_copied_status,
    };
}

pub use actions::{CoreClientActions, LauncherActions};
pub use format_helpers::{
    copy_button_label, format_bytes, render_support_link, render_wallet_line, wallet_copied_status,
};
pub use icons::{WINDOW_ICON_PNG, decode_window_icon_rgba};
pub use prefs::{
    DEFAULT_FONT_SCALE_PCT, FONT_SCALE_PRESETS, MAX_FONT_SCALE_PCT, MIN_FONT_SCALE_PCT,
    UiPreferences,
};
pub use profiles::{ProfileRow, verify_website_identity_unchanged};
pub use state::{
    CORE_VERSION, CachePanelState, DeviceSimState, FocusTarget, InstallComponent,
    ModularSetupState, OsFamilyFilter, UiView, appearance_label, cache_category_label,
    engine_label, theme_mode_label, truncate_commitment,
};
pub use theme::{
    InkVioletPalette, ResolvedChromeMode, RgbColor, contrast_ratio, load_palette, parse_hex_color,
    resolve_chrome_mode, to_tauri_theme,
};
pub use updates::{ComponentUpdateRow, UpdatePanelState};

use core_contracts::{CacheCategory, CoreError};
use core_domain::{ChromeTheme, ChromeThemeMode, EngineFamily, ProfileId};
use core_updater::UpdateComponent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherMessage {
    SetChromeThemeMode(ChromeThemeMode),
    SetHostSystemDark(bool),
    SetFontScale(u16),
    IncreaseFontScale,
    DecreaseFontScale,
    ResetFontScale,
    ToggleSidebar,
    ManagedDaemonReady(Option<(String, String)>),
    OpenExternalUrl(String),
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
    WindowMaximizedChanged(bool),
}

#[derive(Debug, Clone)]
pub struct LauncherApp {
    chrome_theme: ChromeTheme,
    palette: InkVioletPalette,
    host_dark: bool,
    initial_theme_synced: bool,
    font_scale_pct: u16,
    sidebar_collapsed: bool,
    is_maximized: bool,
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
    audit_mode: bool,
    audit_step: u8,
}

impl LauncherApp {
    pub fn new(profiles: Vec<ProfileRow>, host_dark: bool) -> Result<Self, CoreError> {
        let chrome_theme = ChromeTheme {
            token_revision: "1.1.0".into(),
            mode: ChromeThemeMode::System,
            profile_color_hex: None,
            profile_avatar_id: None,
        };
        let resolved = resolve_chrome_mode(chrome_theme.mode, host_dark);
        let palette = load_palette(resolved)?;
        let selected_profile = profiles.first().map(|p| p.profile_id.clone());
        Ok(Self {
            chrome_theme,
            palette,
            host_dark,
            initial_theme_synced: false,
            font_scale_pct: DEFAULT_FONT_SCALE_PCT,
            sidebar_collapsed: false,
            is_maximized: true,
            profiles,
            selected_profile,
            selected_engine: EngineFamily::Chromium,
            device_sim: DeviceSimState::default(),
            chromium_status: "Ready to launch.".into(),
            firefox_status: "Ready to launch.".into(),
            active_view: UiView::Runtime,
            focus: 0,
            daemon_connected: false,
            update_panel: UpdatePanelState::default_rows(),
            modular_setup: ModularSetupState::detect_installed(),
            cache_panel: CachePanelState::default(),
            show_donate: false,
            copied_wallet_network: None,
            last_status:
                "Ready. Choose a device preset and launch Numera Chromium or Numera Firefox.".into(),
            audit_mode: false,
            audit_step: 0,
        })
    }

    pub fn chrome_theme(&self) -> &ChromeTheme {
        &self.chrome_theme
    }
    pub fn palette(&self) -> &InkVioletPalette {
        &self.palette
    }
    pub fn host_prefers_dark(&self) -> bool {
        self.host_dark
    }
    pub fn font_scale_pct(&self) -> u16 {
        self.font_scale_pct
    }
    pub fn sidebar_collapsed(&self) -> bool {
        self.sidebar_collapsed
    }
    pub fn is_maximized(&self) -> bool {
        self.is_maximized
    }
    pub fn profiles(&self) -> &[ProfileRow] {
        &self.profiles
    }
    pub fn selected_profile(&self) -> Option<&ProfileId> {
        self.selected_profile.as_ref()
    }
    pub fn selected_engine(&self) -> EngineFamily {
        self.selected_engine
    }
    pub fn device_sim(&self) -> &DeviceSimState {
        &self.device_sim
    }
    pub fn chromium_status(&self) -> &str {
        &self.chromium_status
    }
    pub fn firefox_status(&self) -> &str {
        &self.firefox_status
    }
    pub fn active_view(&self) -> UiView {
        self.active_view
    }
    pub fn focus_order(&self) -> &[FocusTarget] {
        &FocusTarget::ALL
    }
    pub fn focus_target(&self) -> FocusTarget {
        FocusTarget::ALL
            .get(self.focus % FocusTarget::ALL.len())
            .copied()
            .unwrap_or(FocusTarget::EnginePicker)
    }
    pub fn focused_target(&self) -> FocusTarget {
        self.focus_target()
    }
    pub fn focus_ring_hex(&self) -> &str {
        &self.palette.focus_ring_hex
    }
    pub fn view(&self) -> UiView {
        self.active_view
    }
    pub fn daemon_connected(&self) -> bool {
        self.daemon_connected
    }
    pub fn set_daemon_connected(&mut self, connected: bool) {
        self.daemon_connected = connected;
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
    pub fn audit_mode(&self) -> bool {
        self.audit_mode
    }
    pub fn enable_audit_mode(&mut self) {
        self.audit_mode = true;
    }
    pub fn next_audit_step(&mut self) -> u8 {
        let step = self.audit_step;
        self.audit_step = self.audit_step.saturating_add(1);
        step
    }
    pub fn set_maximized(&mut self, maximized: bool) {
        self.is_maximized = maximized;
    }
    pub fn set_profiles(&mut self, profiles: Vec<ProfileRow>) {
        self.selected_profile = self
            .selected_profile
            .take()
            .filter(|id| profiles.iter().any(|p| &p.profile_id == id))
            .or_else(|| profiles.first().map(|p| p.profile_id.clone()));
        self.profiles = profiles;
    }
    pub fn export_preferences(&self) -> UiPreferences {
        let auto_stable = self
            .update_panel
            .components
            .iter()
            .map(|row| (row.component.as_str().to_owned(), row.auto_stable_enabled))
            .collect();
        UiPreferences {
            theme_mode: self.chrome_theme.mode,
            font_scale_pct: self.font_scale_pct,
            sidebar_collapsed: self.sidebar_collapsed,
            auto_stable,
        }
    }
    pub fn apply_preferences(&mut self, prefs: &UiPreferences) {
        self.font_scale_pct = prefs
            .font_scale_pct
            .clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT);
        self.sidebar_collapsed = prefs.sidebar_collapsed;
        for row in &mut self.update_panel.components {
            if let Some(&enabled) = prefs.auto_stable.get(row.component.as_str()) {
                row.auto_stable_enabled = enabled;
            }
        }
        self.chrome_theme.mode = prefs.theme_mode;
        let resolved = resolve_chrome_mode(self.chrome_theme.mode, self.host_dark);
        if let Ok(next) = load_palette(resolved) {
            self.palette = next;
        }
    }
    pub fn sync_theme(&mut self, mode: ChromeThemeMode) -> Result<(), CoreError> {
        self.chrome_theme.mode = mode;
        let resolved = resolve_chrome_mode(mode, self.host_dark);
        self.palette = load_palette(resolved)?;
        self.initial_theme_synced = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_app_initializes_and_switches_themes() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        assert_eq!(app.chrome_theme().mode, ChromeThemeMode::System);
        assert_eq!(app.palette().resolved_mode, ResolvedChromeMode::Dark);
        assert!(app.is_maximized());

        app.sync_theme(ChromeThemeMode::Light)?;
        assert_eq!(app.palette().resolved_mode, ResolvedChromeMode::Light);
        assert_eq!(engine_label(EngineFamily::Chromium), "Numera Chromium");
        assert_eq!(engine_label(EngineFamily::Firefox), "Numera Firefox");

        let mut prefs = app.export_preferences();
        prefs.font_scale_pct = 115;
        prefs.sidebar_collapsed = true;
        prefs.auto_stable.insert("firefox".into(), false);
        app.apply_preferences(&prefs);
        assert_eq!(app.font_scale_pct(), 115);
        assert!(app.sidebar_collapsed());
        assert!(app.host_prefers_dark());
        assert_eq!(app.selected_profile(), None);
        assert_eq!(app.selected_engine(), EngineFamily::Chromium);
        assert!(!app.chromium_status().is_empty());
        assert!(!app.firefox_status().is_empty());
        assert_eq!(app.focus_order().len(), FocusTarget::ALL.len());
        assert_eq!(app.focused_target(), FocusTarget::EnginePicker);
        assert!(!app.focus_ring_hex().is_empty());
        assert_eq!(app.view(), UiView::Runtime);
        app.set_daemon_connected(true);
        assert!(app.daemon_connected());
        assert!(app.modular_setup().gui);
        app.enable_audit_mode();
        assert!(app.audit_mode());
        assert_eq!(app.next_audit_step(), 0);
        app.set_maximized(false);
        assert!(!app.is_maximized());
        app.set_profiles(Vec::new());
        Ok(())
    }
}
