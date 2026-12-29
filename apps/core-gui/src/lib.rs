//! Desktop runtime launcher state, views, and accessibility API.
#![forbid(unsafe_code)]

pub mod actions;
mod actions_helpers;
mod app_update;
pub mod components;
pub mod entrance_reveal;
pub mod external_link;
pub mod fonts;
pub mod icons;
pub mod managed_daemon;
pub mod prefs;
pub mod profiles;
pub mod state;
pub mod sweep_shader;
pub mod theme;
pub mod theme_styles;
pub mod theme_sweep;
pub mod updates;
pub mod views;
pub mod window_motion;

/// Re-export module for Support & Donate helpers.
pub mod donate {
    pub use crate::views::donate_view::*;
}

pub use actions::{CoreClientActions, LauncherActions};
pub use components::format_bytes;
pub use entrance_reveal::{ENTRANCE_DURATION, EntranceRevealOverlay, EntranceRevealState};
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
    BadgeTone, ButtonVariant, InkVioletPalette, ResolvedChromeMode, contrast_ratio, load_palette,
    parse_hex_color, to_iced_theme,
};
pub use theme_sweep::{
    CapturedFrame, SWEEP_DURATION, SilverBandOverlay, ThemeSweepState, ease, split_sweep_bounds,
};
pub use updates::{ComponentUpdateRow, UpdatePanelState};
pub use views::donate_view::{
    copy_button_label, render_support_link, render_wallet_line, wallet_copied_status,
};
pub use window_motion::{CLOSE_MOTION_DURATION, OPEN_MOTION_DURATION, WindowMotionState};

use core_contracts::{CacheCategory, CoreError};
use core_domain::{ChromeTheme, ChromeThemeMode, EngineFamily, ProfileId};
use core_updater::UpdateComponent;
use iced::{Subscription, Theme, keyboard, window};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherMessage {
    SetChromeThemeMode(ChromeThemeMode),
    BeginThemeSweep(ChromeThemeMode),
    ThemeSweepReady(ChromeThemeMode, u64, u32, u32, std::sync::Arc<[u8]>),
    SetHostSystemDark(bool),
    ThemeSweepTick(std::time::Instant),
    SetFontScale(u16),
    IncreaseFontScale,
    DecreaseFontScale,
    ResetFontScale,
    ToggleSidebar,
    WindowOpened(window::Id),
    StartupMonitorReady(window::Id, Option<(u32, u32)>),
    EntranceRevealTick(std::time::Instant),
    WindowMotionTick(std::time::Instant),
    ManagedDaemonReady(Option<(String, String)>),
    CloseRequested(window::Id),
    CloseSnapshotReady(window::Id, u32, u32, std::sync::Arc<[u8]>),
    WindowResized(window::Id),
    DragWindow,
    MinimizeWindow,
    ToggleMaximize,
    CloseWindow,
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
    AuditTick,
}

#[derive(Debug, Clone)]
pub struct LauncherApp {
    chrome_theme: ChromeTheme,
    palette: InkVioletPalette,
    previous_palette: Option<InkVioletPalette>,
    theme_sweep: Option<ThemeSweepState>,
    sweep_frame: Option<CapturedFrame>,
    sweep_seq: u64,
    sweep_now: std::time::Instant,
    host_dark: bool,
    initial_theme_synced: bool,
    font_scale_pct: u16,
    sidebar_collapsed: bool,
    entrance_reveal: Option<EntranceRevealState>,
    reveal_now: std::time::Instant,
    window_motion: Option<WindowMotionState>,
    motion_now: std::time::Instant,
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
    audit_step: u64,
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
            sweep_frame: None,
            sweep_seq: 0,
            sweep_now: std::time::Instant::now(),
            host_dark,
            initial_theme_synced: false,
            font_scale_pct: DEFAULT_FONT_SCALE_PCT,
            sidebar_collapsed: false,
            entrance_reveal: None,
            reveal_now: std::time::Instant::now(),
            window_motion: None,
            motion_now: std::time::Instant::now(),
            is_maximized: true,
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
            modular_setup: ModularSetupState::detect_installed(),
            cache_panel: CachePanelState::default(),
            show_donate: false,
            copied_wallet_network: None,
            last_status:
                "Standby. Choose a device preset and launch Numera Chrome or Numera Firefox.".into(),
            audit_mode: false,
            audit_step: 0,
        })
    }

    pub fn apply_preferences(&mut self, prefs: &UiPreferences) {
        self.font_scale_pct = prefs.clamped_scale_pct();
        self.sidebar_collapsed = prefs.sidebar_collapsed;
        if let Ok(palette) = load_palette(prefs.theme_mode, self.host_dark) {
            self.palette = palette;
            self.chrome_theme.mode = prefs.theme_mode;
        }
        for row in &mut self.update_panel.components {
            if let Some(&enabled) = prefs.auto_stable.get(&row.component.to_string()) {
                row.auto_stable_enabled = enabled;
            }
        }
    }

    pub fn export_preferences(&self) -> UiPreferences {
        let mut auto_stable = std::collections::BTreeMap::new();
        for row in &self.update_panel.components {
            auto_stable.insert(row.component.to_string(), row.auto_stable_enabled);
        }
        UiPreferences {
            theme_mode: self.chrome_theme.mode,
            font_scale_pct: self.font_scale_pct,
            sidebar_collapsed: self.sidebar_collapsed,
            auto_stable,
        }
    }

    pub fn enable_audit_mode(&mut self) {
        self.audit_mode = true;
    }

    pub fn set_daemon_connected(&mut self, connected: bool) {
        self.daemon_connected = connected;
        if connected {
            self.last_status = "Engine online. Local NCB-2 daemon connected.".into();
        }
    }

    pub fn set_maximized(&mut self, maximized: bool) {
        self.is_maximized = maximized;
    }

    pub fn is_maximized(&self) -> bool {
        self.is_maximized
    }

    pub fn host_prefers_dark(&self) -> bool {
        self.host_dark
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
        self.modular_setup = ModularSetupState::detect_installed();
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
    pub fn font_scale_pct(&self) -> u16 {
        self.font_scale_pct
    }
    pub fn font_scale(&self) -> f32 {
        f32::from(self.font_scale_pct) / 100.0
    }
    pub fn sidebar_collapsed(&self) -> bool {
        self.sidebar_collapsed
    }
    pub fn start_entrance_reveal(&mut self) {
        let now = std::time::Instant::now();
        self.reveal_now = now;
        self.entrance_reveal = Some(EntranceRevealState::start(now));
        self.motion_now = now;
        self.window_motion = Some(WindowMotionState::start_open(now));
    }
    pub fn active_entrance_reveal(&self) -> Option<&EntranceRevealState> {
        self.entrance_reveal.as_ref()
    }
    pub fn reveal_now(&self) -> std::time::Instant {
        self.reveal_now
    }
    pub fn start_close_motion(&mut self, window_id: window::Id, frame: Option<CapturedFrame>) {
        let now = std::time::Instant::now();
        self.motion_now = now;
        self.window_motion = Some(WindowMotionState::start_close(now, window_id, frame));
    }
    pub fn active_window_motion(&self) -> Option<&WindowMotionState> {
        self.window_motion.as_ref()
    }
    pub fn motion_now(&self) -> std::time::Instant {
        self.motion_now
    }
    pub fn is_closing(&self) -> bool {
        self.window_motion
            .as_ref()
            .is_some_and(WindowMotionState::is_closing)
    }
    pub fn needs_transparent_canvas(&self) -> bool {
        self.is_closing()
    }
    pub fn advance_window_motion(&mut self, now: std::time::Instant) -> Option<window::Id> {
        self.motion_now = now;
        let finished_closing_id = self.window_motion.as_ref().and_then(|motion| {
            if motion.is_complete(now) {
                motion.closing_window_id()
            } else {
                None
            }
        });
        if self
            .window_motion
            .as_ref()
            .is_some_and(|motion| motion.is_complete(now))
        {
            self.window_motion = None;
            self.entrance_reveal = None;
        }
        finished_closing_id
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
    pub fn sweep_frame(&self) -> Option<&CapturedFrame> {
        self.sweep_frame.as_ref()
    }
    pub fn next_sweep_id(&mut self) -> u64 {
        self.sweep_seq = self.sweep_seq.wrapping_add(1).max(1);
        self.sweep_seq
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
    pub fn audit_step(&self) -> u64 {
        self.audit_step
    }
    pub fn next_audit_step(&mut self) -> u64 {
        self.audit_step = self.audit_step.wrapping_add(1);
        self.audit_step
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
            window::open_events().map(LauncherMessage::WindowOpened),
            window::close_requests().map(LauncherMessage::CloseRequested),
            window::resize_events().map(|(id, _)| LauncherMessage::WindowResized(id)),
        ];
        if self.window_motion.is_some() {
            subs.push(window::frames().map(LauncherMessage::WindowMotionTick));
        } else if self.theme_sweep.is_some() {
            subs.push(window::frames().map(LauncherMessage::ThemeSweepTick));
        } else if self.entrance_reveal.is_some() {
            subs.push(window::frames().map(LauncherMessage::EntranceRevealTick));
        }
        if self.audit_mode {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(4))
                    .map(|_| LauncherMessage::AuditTick),
            );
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
        key,
        modifiers,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    if (modifiers.command() || modifiers.control())
        && let keyboard::Key::Character(ch) = &key
    {
        match ch.as_str() {
            "=" | "+" => return Some(LauncherMessage::IncreaseFontScale),
            "-" | "_" => return Some(LauncherMessage::DecreaseFontScale),
            "0" => return Some(LauncherMessage::ResetFontScale),
            "b" | "B" => return Some(LauncherMessage::ToggleSidebar),
            "1" => return Some(LauncherMessage::SelectView(UiView::Runtime)),
            "2" => return Some(LauncherMessage::SelectView(UiView::Updates)),
            "3" => return Some(LauncherMessage::SelectView(UiView::Cache)),
            "4" => return Some(LauncherMessage::SelectView(UiView::Diagnostics)),
            "5" => return Some(LauncherMessage::SelectView(UiView::Donate)),
            _ => {}
        }
    }
    let keyboard::Key::Named(named) = key else {
        return None;
    };
    match named {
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
            host_theme_message(iced::theme::Mode::Light),
            LauncherMessage::SetHostSystemDark(false)
        );
        assert_eq!(
            keypress(named_key(Named::F5, Modifiers::empty(), false)),
            Some(LauncherMessage::RefreshFromDaemon)
        );
        assert_eq!(
            keypress(named_key(Named::Tab, Modifiers::SHIFT, false)),
            Some(LauncherMessage::FocusPrevious)
        );
    }

    #[test]
    fn app_views_font_scale_and_sweep_work() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        let _ = app.apply_message(LauncherMessage::SetFontScale(115));
        assert_eq!(app.font_scale_pct(), 115);
        let _ = app.apply_message(LauncherMessage::IncreaseFontScale);
        assert_eq!(app.font_scale_pct(), 130);
        let _ = app.apply_message(LauncherMessage::DecreaseFontScale);
        assert_eq!(app.font_scale_pct(), 115);
        let _ = app.apply_message(LauncherMessage::ResetFontScale);
        assert_eq!(app.font_scale_pct(), 100);
        assert!(!app.sidebar_collapsed());
        let _ = app.apply_message(LauncherMessage::ToggleSidebar);
        assert!(app.sidebar_collapsed());
        let _ = app.view();
        let _ = app.apply_message(LauncherMessage::ToggleSidebar);
        assert!(!app.sidebar_collapsed());
        app.start_entrance_reveal();
        assert!(app.active_entrance_reveal().is_some());
        let _ = app.view();
        let _ = app.subscription();
        let reveal_done =
            std::time::Instant::now() + ENTRANCE_DURATION + std::time::Duration::from_millis(5);
        let _ = app.apply_message(LauncherMessage::EntranceRevealTick(reveal_done));
        assert!(app.active_entrance_reveal().is_none());
        let _ = app.apply_message(LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Dark));
        for view in UiView::ALL {
            let _ = app.apply_message(LauncherMessage::SelectView(view));
            let _ = app.view();
        }
        let _ = app.apply_message(LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Light));
        assert!(app.active_sweep().is_some());
        let id = window::Id::unique();
        assert!(!app.needs_transparent_canvas());
        app.start_close_motion(id, None);
        assert!(app.needs_transparent_canvas());
        let _ = app.view();
        let _ = app.subscription();
        let done =
            std::time::Instant::now() + CLOSE_MOTION_DURATION + std::time::Duration::from_millis(5);
        assert_eq!(app.advance_window_motion(done), Some(id));
        assert!(!app.is_closing());

        let mut sys_app = LauncherApp::new(Vec::new(), true)?;
        let _ = sys_app.apply_message(LauncherMessage::SetHostSystemDark(false));
        assert!(sys_app.active_sweep().is_none());
        let _ = sys_app.apply_message(LauncherMessage::SetHostSystemDark(true));
        assert!(sys_app.active_sweep().is_some());
        for view in UiView::ALL {
            let _ = sys_app.apply_message(LauncherMessage::SelectView(view));
            let _ = sys_app.view();
        }
        assert_eq!(engine_label(EngineFamily::Chromium), "Numera Chrome");
        assert_eq!(engine_label(EngineFamily::Firefox), "Numera Firefox");
        let _ = app.view();
        let done = std::time::Instant::now() + SWEEP_DURATION + std::time::Duration::from_millis(5);
        let _ = app.apply_message(LauncherMessage::ThemeSweepTick(done));
        assert!(app.active_sweep().is_none());

        let mut prefs = app.export_preferences();
        prefs.font_scale_pct = 85;
        prefs.theme_mode = ChromeThemeMode::Light;
        app.apply_preferences(&prefs);
        assert_eq!(app.font_scale_pct(), 85);
        assert_eq!(app.chrome_theme().mode, ChromeThemeMode::Light);
        assert!(app.host_prefers_dark());
        app.set_daemon_connected(true);
        assert!(app.daemon_connected());
        app.set_maximized(false);
        assert!(!app.is_maximized());
        app.enable_audit_mode();
        assert_eq!(app.next_audit_step(), 1);
        assert!(app.next_sweep_id() >= 1);
        let _ = app.subscription();
        let _ = app.apply_message(LauncherMessage::WindowMaximizedChanged(true));
        assert!(app.is_maximized());

        let _ = app.apply_message(LauncherMessage::ThemeSweepReady(
            ChromeThemeMode::Dark,
            2,
            1,
            1,
            std::sync::Arc::from([10u8, 20, 30, 255].as_slice()),
        ));
        assert!(app.sweep_frame().is_some());
        let _ = app.view();
        let _ = app.subscription();
        let _ = app.apply_message(LauncherMessage::ThemeSweepReady(
            ChromeThemeMode::Light,
            3,
            0,
            0,
            std::sync::Arc::from([].as_slice()),
        ));
        assert!(app.sweep_frame().is_none());

        let ctrl = Modifiers::CTRL;
        for (ch, expected) in [
            ("=", LauncherMessage::IncreaseFontScale),
            ("-", LauncherMessage::DecreaseFontScale),
            ("0", LauncherMessage::ResetFontScale),
            ("b", LauncherMessage::ToggleSidebar),
            ("1", LauncherMessage::SelectView(UiView::Runtime)),
            ("2", LauncherMessage::SelectView(UiView::Updates)),
            ("3", LauncherMessage::SelectView(UiView::Cache)),
            ("4", LauncherMessage::SelectView(UiView::Diagnostics)),
            ("5", LauncherMessage::SelectView(UiView::Donate)),
        ] {
            let ev = keyboard::Event::KeyPressed {
                key: Key::Character(ch.into()),
                modified_key: Key::Character(ch.into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: ctrl,
                text: None,
                repeat: false,
            };
            assert_eq!(keypress(ev), Some(expected));
        }
        assert_eq!(
            keypress(named_key(Named::Enter, Modifiers::empty(), false)),
            Some(LauncherMessage::ActivateFocused)
        );
        assert_eq!(
            keypress(named_key(Named::Enter, Modifiers::empty(), true)),
            None
        );
        Ok(())
    }
}
