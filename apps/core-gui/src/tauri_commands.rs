//! Typed Tauri v2 command handlers bridging apps/core-web to Rust core state.

use std::sync::{Arc, Mutex};

use core_domain::{ChromeThemeMode, EngineFamily, ProfileId, WebsiteAppearance};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::{
    CoreClientActions, LauncherApp, LauncherMessage, ProfileRow,
    prefs::{MAX_FONT_SCALE_PCT, MIN_FONT_SCALE_PCT, app_data_dir, save_prefs_to},
    tauri_dto::{AppSnapshotDto, parse_os, parse_view, snapshot_from},
    theme::ResolvedChromeMode,
};

#[derive(Debug)]
pub struct DesktopState {
    pub app: Mutex<LauncherApp>,
    pub actions: Mutex<CoreClientActions>,
    pub prefs_file: Option<std::path::PathBuf>,
    pub audit_mode: bool,
    pub revealed: Arc<std::sync::atomic::AtomicBool>,
    pub daemon: Mutex<Option<crate::managed_daemon::ManagedDaemon>>,
}

impl DesktopState {
    fn persist_if_allowed(&self, app: &LauncherApp) {
        if !self.audit_mode
            && let Some(path) = self.prefs_file.as_ref()
        {
            let _ = save_prefs_to(path, &app.export_preferences());
        }
    }

    pub fn snapshot(&self) -> Result<AppSnapshotDto, String> {
        let app = self
            .app
            .lock()
            .map_err(|_| "UI state lock poisoned.".to_owned())?;
        Ok(snapshot_from(&app))
    }

    pub fn switch_view_cmd(&self, view: &str) -> Result<AppSnapshotDto, String> {
        let parsed = parse_view(view)?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::SelectView(parsed), &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn set_theme_mode_cmd(
        &self,
        mode: &str,
    ) -> Result<(AppSnapshotDto, ResolvedChromeMode), String> {
        let parsed = match mode {
            "system" => ChromeThemeMode::System,
            "dark" => ChromeThemeMode::Dark,
            "light" => ChromeThemeMode::Light,
            _ => return Err(format!("Unknown theme mode: {mode}")),
        };
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        app.sync_theme(parsed).map_err(|e| e.message)?;
        let resolved = app.palette().resolved_mode;
        self.persist_if_allowed(&app);
        Ok((snapshot_from(&app), resolved))
    }

    pub fn set_font_scale_cmd(&self, scale: f32) -> Result<AppSnapshotDto, String> {
        let pct = (scale * 100.0)
            .round()
            .clamp(f32::from(MIN_FONT_SCALE_PCT), f32::from(MAX_FONT_SCALE_PCT))
            as u16;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::SetFontScale(pct), &mut *actions)
            .map_err(|e| e.message)?;
        self.persist_if_allowed(&app);
        Ok(snapshot_from(&app))
    }

    pub fn select_os_family_cmd(&self, os: &str) -> Result<AppSnapshotDto, String> {
        let parsed = parse_os(os)?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::SelectOsFamily(parsed), &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn select_preset_cmd(&self, preset_id: String) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(
            LauncherMessage::SelectDevicePreset(preset_id),
            &mut *actions,
        )
        .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn toggle_orientation_cmd(&self, portrait: bool) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        if app.device_sim().portrait != portrait {
            let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
            app.apply_message_with_actions(LauncherMessage::ToggleDeviceOrientation, &mut *actions)
                .map_err(|e| e.message)?;
        }
        Ok(snapshot_from(&app))
    }

    pub fn launch_engine_cmd(&self, engine: &str) -> Result<AppSnapshotDto, String> {
        let fam = parse_engine(engine)?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::LaunchEngine(fam), &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn create_profile_cmd(&self, name: &str, engine: &str) -> Result<AppSnapshotDto, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 64 {
            return Err("Profile name must be 1 to 64 characters.".to_owned());
        }
        let fam = parse_engine(engine)?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let id = ProfileId::new_v4();
        let row = ProfileRow {
            data_dir: app_data_dir().join("profiles").join(id.as_str()),
            profile_id: id,
            display_name: trimmed.to_owned(),
            engine_family: fam,
            device_preset_id: app.device_sim().preset_id.clone(),
            website_appearance: WebsiteAppearance::FollowProfileDefault,
            identity_seed_commitment: String::new(),
            active_session: false,
        };
        let mut next = app.profiles().to_vec();
        next.push(row);
        app.set_profiles(next);
        Ok(snapshot_from(&app))
    }

    pub fn start_profile_cmd(&self, profile_id: &str) -> Result<AppSnapshotDto, String> {
        let id = ProfileId::parse(profile_id).map_err(|_| "Invalid profile ID.")?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::SelectProfile(id), &mut *actions)
            .map_err(|e| e.message)?;
        app.apply_message_with_actions(LauncherMessage::LaunchSelectedProfile, &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn stop_profile_cmd(&self, profile_id: &str) -> Result<AppSnapshotDto, String> {
        let id = ProfileId::parse(profile_id).map_err(|_| "Invalid profile ID.")?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::SelectProfile(id), &mut *actions)
            .map_err(|e| e.message)?;
        app.apply_message_with_actions(LauncherMessage::StopSelectedProfile, &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn delete_profile_cmd(&self, profile_id: &str) -> Result<AppSnapshotDto, String> {
        let id = ProfileId::parse(profile_id).map_err(|_| "Invalid profile ID.")?;
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let remaining: Vec<_> = app
            .profiles()
            .iter()
            .filter(|p| p.profile_id != id)
            .cloned()
            .collect();
        app.set_profiles(remaining);
        Ok(snapshot_from(&app))
    }

    pub fn set_website_appearance_cmd(
        &self,
        profile_id: &str,
        appearance: &str,
    ) -> Result<AppSnapshotDto, String> {
        let id = ProfileId::parse(profile_id).map_err(|_| "Invalid profile ID.")?;
        let parsed = match appearance {
            "follow_profile_default" => WebsiteAppearance::FollowProfileDefault,
            "light" => WebsiteAppearance::Light,
            "dark" => WebsiteAppearance::Dark,
            _ => return Err(format!("Unknown website appearance: {appearance}")),
        };
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let updated: Vec<_> = app
            .profiles()
            .iter()
            .map(|p| {
                let mut row = p.clone();
                if row.profile_id == id {
                    row.website_appearance = parsed;
                }
                row
            })
            .collect();
        app.set_profiles(updated);
        Ok(snapshot_from(&app))
    }

    pub fn inspect_cache_cmd(&self) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(LauncherMessage::InspectCache, &mut *actions)
            .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn purge_cache_cmd(&self, dry_run: bool) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        app.apply_message_with_actions(
            LauncherMessage::PurgeCache {
                categories: None,
                dry_run,
            },
            &mut *actions,
        )
        .map_err(|e| e.message)?;
        Ok(snapshot_from(&app))
    }

    pub fn refresh_diagnostics_cmd(&self) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        let _ = app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut *actions);
        Ok(snapshot_from(&app))
    }

    pub fn check_updates_cmd(&self) -> Result<AppSnapshotDto, String> {
        let mut app = self.app.lock().map_err(|_| "UI state lock poisoned.")?;
        let mut actions = self.actions.lock().map_err(|_| "Actions lock poisoned.")?;
        for component in [
            core_updater::UpdateComponent::Core,
            core_updater::UpdateComponent::Chromium,
            core_updater::UpdateComponent::Firefox,
        ] {
            let _ = app.apply_message_with_actions(
                LauncherMessage::CheckComponentUpdate(component),
                &mut *actions,
            );
        }
        Ok(snapshot_from(&app))
    }
}

fn parse_engine(engine: &str) -> Result<EngineFamily, String> {
    match engine {
        "chromium" => Ok(EngineFamily::Chromium),
        "firefox" => Ok(EngineFamily::Firefox),
        _ => Err(format!("Unknown engine: {engine}")),
    }
}

#[tauri::command]
pub fn get_app_state(state: State<'_, DesktopState>) -> Result<AppSnapshotDto, String> {
    state.snapshot()
}

#[tauri::command]
pub fn switch_view(state: State<'_, DesktopState>, view: String) -> Result<AppSnapshotDto, String> {
    state.switch_view_cmd(&view)
}

#[tauri::command]
pub fn set_theme_mode(
    window: WebviewWindow,
    state: State<'_, DesktopState>,
    mode: String,
) -> Result<AppSnapshotDto, String> {
    let (dto, resolved) = state.set_theme_mode_cmd(&mode)?;
    let (tauri_theme, bg) = match resolved {
        ResolvedChromeMode::Dark => (tauri::Theme::Dark, tauri::window::Color(22, 23, 34, 255)),
        ResolvedChromeMode::Light => (
            tauri::Theme::Light,
            tauri::window::Color(244, 245, 249, 255),
        ),
    };
    let _ = window.set_theme(Some(tauri_theme));
    let _ = window.set_background_color(Some(bg));
    Ok(dto)
}

#[tauri::command]
pub fn set_font_scale(
    state: State<'_, DesktopState>,
    scale: f32,
) -> Result<AppSnapshotDto, String> {
    state.set_font_scale_cmd(scale)
}

#[tauri::command]
pub fn select_os_family(
    state: State<'_, DesktopState>,
    os: String,
) -> Result<AppSnapshotDto, String> {
    state.select_os_family_cmd(&os)
}

#[tauri::command]
pub fn select_preset(
    state: State<'_, DesktopState>,
    preset_id: String,
) -> Result<AppSnapshotDto, String> {
    state.select_preset_cmd(preset_id)
}

#[tauri::command]
pub fn toggle_orientation(
    state: State<'_, DesktopState>,
    portrait: bool,
) -> Result<AppSnapshotDto, String> {
    state.toggle_orientation_cmd(portrait)
}

#[tauri::command]
pub fn launch_engine(
    state: State<'_, DesktopState>,
    engine: String,
) -> Result<AppSnapshotDto, String> {
    state.launch_engine_cmd(&engine)
}

#[tauri::command]
pub fn create_profile(
    state: State<'_, DesktopState>,
    name: String,
    engine: String,
) -> Result<AppSnapshotDto, String> {
    state.create_profile_cmd(&name, &engine)
}

#[tauri::command]
pub fn start_profile(
    state: State<'_, DesktopState>,
    profile_id: String,
) -> Result<AppSnapshotDto, String> {
    state.start_profile_cmd(&profile_id)
}

#[tauri::command]
pub fn stop_profile(
    state: State<'_, DesktopState>,
    profile_id: String,
) -> Result<AppSnapshotDto, String> {
    state.stop_profile_cmd(&profile_id)
}

#[tauri::command]
pub fn delete_profile(
    state: State<'_, DesktopState>,
    profile_id: String,
) -> Result<AppSnapshotDto, String> {
    state.delete_profile_cmd(&profile_id)
}

#[tauri::command]
pub fn set_website_appearance(
    state: State<'_, DesktopState>,
    profile_id: String,
    appearance: String,
) -> Result<AppSnapshotDto, String> {
    state.set_website_appearance_cmd(&profile_id, &appearance)
}

#[tauri::command]
pub fn inspect_cache(state: State<'_, DesktopState>) -> Result<AppSnapshotDto, String> {
    state.inspect_cache_cmd()
}

#[tauri::command]
pub fn purge_cache(
    state: State<'_, DesktopState>,
    dry_run: bool,
) -> Result<AppSnapshotDto, String> {
    state.purge_cache_cmd(dry_run)
}

#[tauri::command]
pub fn refresh_diagnostics(state: State<'_, DesktopState>) -> Result<AppSnapshotDto, String> {
    state.refresh_diagnostics_cmd()
}

#[tauri::command]
pub fn check_updates(state: State<'_, DesktopState>) -> Result<AppSnapshotDto, String> {
    state.check_updates_cmd()
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    crate::external_link::open_external_url(&url).map_err(|e| e.message)
}

pub fn reveal_main_window(handle: &AppHandle) {
    let Some(state) = handle.try_state::<DesktopState>() else {
        return;
    };
    if state
        .revealed
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return;
    }
    let app = handle.clone();
    let _ = handle.run_on_main_thread(move || {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.maximize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    });
}

#[tauri::command]
pub fn reveal_window(app: AppHandle) {
    reveal_main_window(&app);
}

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
pub fn window_toggle_maximize(window: WebviewWindow) -> bool {
    let max = window.is_maximized().unwrap_or(false);
    if max {
        let _ = window.unmaximize();
        false
    } else {
        let _ = window.maximize();
        true
    }
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) {
    let _ = window.close();
}

/// Build the Tauri IPC handler inside this module so `__cmd__*` macros resolve locally.
pub fn build_invoke_handler()
-> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_app_state,
        switch_view,
        set_theme_mode,
        set_font_scale,
        select_os_family,
        select_preset,
        toggle_orientation,
        launch_engine,
        create_profile,
        start_profile,
        stop_profile,
        delete_profile,
        set_website_appearance,
        inspect_cache,
        purge_cache,
        refresh_diagnostics,
        check_updates,
        open_external_url,
        reveal_window,
        window_minimize,
        window_toggle_maximize,
        window_close,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn test_state(prefs_file: Option<std::path::PathBuf>) -> Result<DesktopState, String> {
        let app = LauncherApp::new(Vec::new(), true).map_err(|e| e.message)?;
        let actions = CoreClientActions::new(None, None).with_local_fallback(true);
        Ok(DesktopState {
            app: Mutex::new(app),
            actions: Mutex::new(actions),
            prefs_file,
            audit_mode: false,
            revealed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            daemon: Mutex::new(None),
        })
    }

    #[test]
    fn view_theme_font_and_device_commands_work() -> TestResult {
        let dir = tempfile::tempdir()?;
        let prefs = dir.path().join("ui-prefs.json");
        let state = test_state(Some(prefs.clone()))?;

        let snap = state.snapshot()?;
        assert_eq!(snap.view, "runtime");

        let snap = state.switch_view_cmd("updates")?;
        assert_eq!(snap.view, "updates");
        assert!(state.switch_view_cmd("invalid").is_err());

        let (snap, resolved) = state.set_theme_mode_cmd("light")?;
        assert_eq!(snap.theme_mode, "light");
        assert_eq!(resolved, ResolvedChromeMode::Light);
        let (snap, resolved) = state.set_theme_mode_cmd("dark")?;
        assert_eq!(snap.theme_mode, "dark");
        assert_eq!(resolved, ResolvedChromeMode::Dark);
        let (snap, _) = state.set_theme_mode_cmd("system")?;
        assert_eq!(snap.theme_mode, "system");
        assert!(state.set_theme_mode_cmd("sepia").is_err());

        let snap = state.set_font_scale_cmd(1.2)?;
        assert!((snap.font_scale - 1.2).abs() < 0.01);
        let saved = crate::prefs::load_prefs_from(&prefs);
        assert_eq!(saved.font_scale_pct, 120);

        let snap = state.select_os_family_cmd("ios")?;
        assert_eq!(snap.selected_os, "ios");
        assert!(snap.portrait);
        assert!(state.select_os_family_cmd("beos").is_err());

        let snap = state.select_preset_cmd("iphone-15-sim".into())?;
        assert_eq!(snap.selected_preset_id, "iphone-15-sim");
        let snap = state.toggle_orientation_cmd(false)?;
        assert!(!snap.portrait);
        let snap = state.toggle_orientation_cmd(false)?;
        assert!(!snap.portrait);
        Ok(())
    }

    #[test]
    fn profile_lifecycle_and_validation_commands_work() -> TestResult {
        let state = test_state(None)?;
        assert!(state.create_profile_cmd("   ", "chromium").is_err());
        assert!(
            state
                .create_profile_cmd(&"a".repeat(65), "chromium")
                .is_err()
        );
        assert!(state.create_profile_cmd("QA", "webkit").is_err());

        let snap = state.create_profile_cmd("QA Profile", "firefox")?;
        assert_eq!(snap.profiles.len(), 1);
        let id = snap.profiles[0].profile_id.clone();

        let snap = state.set_website_appearance_cmd(&id, "dark")?;
        assert_eq!(snap.profiles[0].website_appearance, "dark");
        let snap = state.set_website_appearance_cmd(&id, "light")?;
        assert_eq!(snap.profiles[0].website_appearance, "light");
        let snap = state.set_website_appearance_cmd(&id, "follow_profile_default")?;
        assert_eq!(
            snap.profiles[0].website_appearance,
            "follow_profile_default"
        );
        assert!(state.set_website_appearance_cmd(&id, "neon").is_err());
        assert!(state.set_website_appearance_cmd("bad-id", "dark").is_err());

        assert!(state.start_profile_cmd("bad-id").is_err());
        assert!(state.stop_profile_cmd("bad-id").is_err());
        assert!(state.start_profile_cmd(&id).is_err());
        assert!(state.stop_profile_cmd(&id).is_err());
        assert!(state.launch_engine_cmd("unknown").is_err());

        assert!(state.delete_profile_cmd("bad-id").is_err());
        let snap = state.delete_profile_cmd(&id)?;
        assert!(snap.profiles.is_empty());
        Ok(())
    }

    #[test]
    fn cache_inspection_failure_is_returned_without_replacing_previous_report() -> TestResult {
        use core_contracts::{CacheCategory, CacheCategorySummary, CacheInspectionReport};

        let state = test_state(None)?;
        // No endpoint, token, daemon or local fallback: failure precedes cache I/O.
        *state.actions.lock().map_err(|_| "Actions lock poisoned.")? =
            CoreClientActions::new(None, None);
        let expected = "Connect Numera Browser daemon (set endpoint and token) first.";
        assert_eq!(state.inspect_cache_cmd().unwrap_err(), expected);
        assert!(
            state
                .app
                .lock()
                .map_err(|_| "UI state lock poisoned.")?
                .cache_panel()
                .report
                .is_none()
        );

        let previous = CacheInspectionReport {
            total_bytes: 1024,
            file_count: 1,
            skipped_locked_count: 1,
            categories: vec![CacheCategorySummary {
                category: CacheCategory::TempScratch,
                bytes: 1024,
                file_count: 1,
                skipped_locked_count: 1,
            }],
        };
        state
            .app
            .lock()
            .map_err(|_| "UI state lock poisoned.")?
            .cache_panel
            .report = Some(previous.clone());
        assert_eq!(state.inspect_cache_cmd().unwrap_err(), expected);
        assert_eq!(
            state
                .app
                .lock()
                .map_err(|_| "UI state lock poisoned.")?
                .cache_panel()
                .report
                .as_ref(),
            Some(&previous)
        );
        let snapshot = state.snapshot()?;
        assert_eq!(snapshot.cache.total_bytes, previous.total_bytes);
        assert_eq!(snapshot.cache.file_count, previous.file_count);
        assert_eq!(snapshot.status_message, expected);
        Ok(())
    }

    #[test]
    fn cache_diagnostics_updates_and_url_allowlist_work() -> TestResult {
        let state = test_state(None)?;
        assert!(state.inspect_cache_cmd().is_ok());
        assert!(state.purge_cache_cmd(true).is_ok());
        assert!(state.refresh_diagnostics_cmd().is_ok());
        assert!(state.check_updates_cmd().is_ok());
        assert!(open_external_url("https://evil.example/phish".into()).is_err());
        let _ = build_invoke_handler();
        Ok(())
    }
}
