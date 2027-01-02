//! Handle `LauncherMessage` transitions cleanly without any GUI framework coupling.

use core_contracts::{CachePurgeRequest, CoreError};
use core_domain::{ChromeThemeMode, EngineFamily, ErrorCode};

use crate::{
    FocusTarget, LauncherActions, LauncherApp, LauncherMessage, UiView,
    format_helpers::{format_bytes, wallet_copied_status},
    prefs::{DEFAULT_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT, MIN_FONT_SCALE_PCT},
    state::error,
    theme::{ResolvedChromeMode, load_palette, resolve_chrome_mode},
};

impl LauncherApp {
    pub(crate) fn check_all_updates(
        &mut self,
        actions: &mut dyn LauncherActions,
    ) -> Result<(), String> {
        let mut failed = Vec::new();
        for component in core_updater::UpdateComponent::ALL {
            if self
                .apply_message_with_actions(LauncherMessage::CheckComponentUpdate(component), actions)
                .is_err()
            {
                failed.push(component.as_str());
            }
        }
        if failed.is_empty() {
            return Ok(());
        }
        let message = format!("Update check failed for: {}.", failed.join(", "));
        self.last_status = message.clone();
        Err(message)
    }

    pub fn apply_message_with_actions(
        &mut self,
        msg: LauncherMessage,
        actions: &mut dyn LauncherActions,
    ) -> Result<(), CoreError> {
        use LauncherMessage::{
            ActivateFocused, ApplyComponentUpdate, CheckComponentUpdate, CopyWalletAddress,
            DecreaseFontScale, ExportDiagnostics, FocusNext, FocusPrevious, IncreaseFontScale,
            InspectCache, LaunchEngine, LaunchSelectedProfile, ManagedDaemonReady, OpenExternalUrl,
            PurgeCache, RefreshFromDaemon, ResetFontScale, SelectDevicePreset, SelectEngine,
            SelectOsFamily, SelectProfile, SelectView, SetChromeThemeMode, SetFontScale,
            SetHostSystemDark, StopSelectedProfile, ToggleAutoStable, ToggleDeviceOrientation,
            ToggleDonate, ToggleInstallComponent, ToggleSidebar, WindowMaximizedChanged,
        };
        match msg {
            SetChromeThemeMode(mode) => {
                self.sync_theme(mode)?;
                self.last_status = format!("Theme set to {}.", crate::theme_mode_label(mode));
            }
            SetHostSystemDark(is_dark) => {
                self.host_dark = is_dark;
                if self.chrome_theme.mode == ChromeThemeMode::System {
                    let resolved = resolve_chrome_mode(self.chrome_theme.mode, is_dark);
                    self.palette = load_palette(resolved)?;
                }
            }
            SetFontScale(pct) => {
                self.font_scale_pct = pct.clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT);
                self.last_status = format!("Text size set to {}%.", self.font_scale_pct);
            }
            IncreaseFontScale => {
                self.font_scale_pct = self
                    .font_scale_pct
                    .saturating_add(5)
                    .clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT);
            }
            DecreaseFontScale => {
                self.font_scale_pct = self
                    .font_scale_pct
                    .saturating_sub(5)
                    .clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT);
            }
            ResetFontScale => {
                self.font_scale_pct = DEFAULT_FONT_SCALE_PCT;
            }
            ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
            }
            WindowMaximizedChanged(maximized) => {
                self.is_maximized = maximized;
            }
            ManagedDaemonReady(_) => {
                self.daemon_connected = true;
            }
            OpenExternalUrl(url) => {
                crate::external_link::open_external_url(&url)?;
            }
            SelectView(view) => {
                self.active_view = view;
                self.show_donate = view == UiView::Donate;
            }
            SelectEngine(engine) => {
                self.selected_engine = engine;
            }
            SelectOsFamily(os) => {
                self.device_sim.select_os(os);
            }
            SelectDevicePreset(preset_id) => {
                self.device_sim.select_preset(preset_id);
            }
            ToggleDeviceOrientation => {
                self.device_sim.toggle_orientation();
            }
            LaunchEngine(engine) => {
                self.selected_engine = engine;
                let msg = match actions.launch_engine_with_device(engine, &self.device_sim) {
                    Ok(m) => m,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                match engine {
                    EngineFamily::Chromium => self.chromium_status = msg.clone(),
                    EngineFamily::Firefox => self.firefox_status = msg.clone(),
                }
                self.last_status = msg;
            }
            SelectProfile(id) => {
                self.selected_profile = Some(id);
            }
            LaunchSelectedProfile => {
                if let Some(id) = self.selected_profile.clone() {
                    let msg = match actions.launch_profile(&id) {
                        Ok(m) => m,
                        Err(err) => {
                            self.last_status = err.message.clone();
                            return Err(err);
                        }
                    };
                    self.last_status = if msg.is_empty() {
                        format!("Launched profile {id}.")
                    } else {
                        msg
                    };
                }
            }
            StopSelectedProfile => {
                if let Some(id) = self.selected_profile.clone() {
                    let msg = match actions.stop_profile(&id) {
                        Ok(m) => m,
                        Err(err) => {
                            self.last_status = err.message.clone();
                            return Err(err);
                        }
                    };
                    self.last_status = if msg.is_empty() {
                        format!("Stopped profile {id}.")
                    } else {
                        msg
                    };
                }
            }
            FocusNext => {
                self.focus = (self.focus + 1) % FocusTarget::ALL.len();
            }
            FocusPrevious => {
                let len = FocusTarget::ALL.len();
                self.focus = (self.focus + len - 1) % len;
            }
            ActivateFocused => {
                if self.focus_target() == FocusTarget::SwitchTheme {
                    let next = match self.palette.resolved_mode {
                        ResolvedChromeMode::Dark => ChromeThemeMode::Light,
                        ResolvedChromeMode::Light => ChromeThemeMode::Dark,
                    };
                    self.sync_theme(next)?;
                }
            }
            CheckComponentUpdate(component) => {
                let status = match actions.check_updates(component) {
                    Ok(s) => s,
                    Err(err) => {
                        self.update_panel
                            .set_status(component, "Update check failed.");
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.update_panel.set_status(component, status.clone());
                self.last_status = status;
            }
            ApplyComponentUpdate(component) => {
                let status = match actions.apply_update(component) {
                    Ok(s) => s,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.update_panel.set_status(component, status.clone());
                self.last_status = status;
            }
            ToggleAutoStable(component) => {
                let next_enabled = self
                    .update_panel
                    .components
                    .iter()
                    .find(|row| row.component == component)
                    .is_none_or(|row| !row.auto_stable_enabled);
                if let Err(err) = actions.set_auto_stable(component, next_enabled) {
                    self.last_status = err.message.clone();
                    return Err(err);
                }
                self.update_panel.toggle_auto_stable(component);
            }
            ToggleInstallComponent(component) => {
                self.modular_setup.toggle(component);
            }
            InspectCache => {
                let report = match actions.inspect_cache() {
                    Ok(r) => r,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.last_status = format!(
                    "Found {} across {} files.",
                    format_bytes(report.total_bytes),
                    report.file_count
                );
                self.cache_panel.report = Some(report);
            }
            PurgeCache {
                categories,
                dry_run,
            } => {
                let req = CachePurgeRequest {
                    categories,
                    dry_run,
                };
                let report = match actions.purge_cache(req) {
                    Ok(r) => r,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.last_status = if dry_run {
                    format!(
                        "Preview: {} reclaimable.",
                        format_bytes(report.reclaimed_bytes)
                    )
                } else {
                    format!(
                        "Removed {} of cached files.",
                        format_bytes(report.reclaimed_bytes)
                    )
                };
                self.cache_panel.last_purge = Some(report);
                if !dry_run {
                    self.cache_panel.report = actions.inspect_cache().ok();
                }
            }
            RefreshFromDaemon => {
                let profiles = match actions.refresh_profiles() {
                    Ok(p) => p,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.set_profiles(profiles);
                self.daemon_connected = true;
                self.last_status = "Synchronized with daemon.".into();
            }
            ExportDiagnostics => {
                let target_dir = std::env::current_dir().map_err(|_| {
                    error(
                        ErrorCode::UnsupportedCapability,
                        "Current directory is unavailable.",
                    )
                })?;
                let path = match actions.export_diagnostics(&target_dir) {
                    Ok(p) => p,
                    Err(err) => {
                        self.last_status = err.message.clone();
                        return Err(err);
                    }
                };
                self.last_status = format!("Exported diagnostics to {}.", path.display());
            }
            ToggleDonate => {
                self.show_donate = !self.show_donate;
                if self.show_donate {
                    self.active_view = UiView::Donate;
                } else if self.active_view == UiView::Donate {
                    self.active_view = UiView::Runtime;
                }
            }
            CopyWalletAddress { network, address } => {
                let Some(wallet) = core_domain::support_info()
                    .wallets
                    .iter()
                    .find(|w| w.network == network && w.address == address)
                else {
                    let err = error(
                        ErrorCode::InvalidConfiguration,
                        "Unknown donation wallet address.",
                    );
                    self.last_status = err.message.clone();
                    return Err(err);
                };
                self.copied_wallet_network = Some(network);
                self.last_status = wallet_copied_status(wallet);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CoreClientActions, InstallComponent, OsFamilyFilter};
    use core_domain::ProfileId;
    use core_updater::UpdateComponent;

    #[test]
    fn ui_and_device_transitions_cover_all_branches() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        let mut actions = CoreClientActions::new(None, None).with_local_fallback(true);

        app.apply_message_with_actions(LauncherMessage::SetFontScale(110), &mut actions)?;
        assert_eq!(app.font_scale_pct(), 110);
        app.apply_message_with_actions(LauncherMessage::IncreaseFontScale, &mut actions)?;
        assert_eq!(app.font_scale_pct(), 115);
        app.apply_message_with_actions(LauncherMessage::DecreaseFontScale, &mut actions)?;
        assert_eq!(app.font_scale_pct(), 110);
        app.apply_message_with_actions(LauncherMessage::ResetFontScale, &mut actions)?;
        assert_eq!(app.font_scale_pct(), DEFAULT_FONT_SCALE_PCT);

        app.apply_message_with_actions(LauncherMessage::ToggleSidebar, &mut actions)?;
        assert!(app.sidebar_collapsed());
        app.apply_message_with_actions(
            LauncherMessage::WindowMaximizedChanged(false),
            &mut actions,
        )?;
        assert!(!app.is_maximized());
        app.apply_message_with_actions(LauncherMessage::ManagedDaemonReady(None), &mut actions)?;
        assert!(app.daemon_connected());
        app.apply_message_with_actions(
            LauncherMessage::SelectEngine(EngineFamily::Firefox),
            &mut actions,
        )?;
        assert_eq!(app.selected_engine(), EngineFamily::Firefox);
        app.apply_message_with_actions(
            LauncherMessage::SelectOsFamily(OsFamilyFilter::Ios),
            &mut actions,
        )?;
        assert!(app.device_sim().is_mobile());
        app.apply_message_with_actions(
            LauncherMessage::SelectDevicePreset("iphone-15-sim".into()),
            &mut actions,
        )?;
        app.apply_message_with_actions(LauncherMessage::ToggleDeviceOrientation, &mut actions)?;
        assert!(!app.device_sim().portrait);
        app.apply_message_with_actions(
            LauncherMessage::ToggleInstallComponent(InstallComponent::Firefox),
            &mut actions,
        )?;
        let _ = app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut actions);
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::OpenExternalUrl("https://evil.example/x".into()),
                &mut actions,
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn batch_update_checks_keep_failures_and_attempt_every_component() -> Result<(), CoreError> {
        use core_contracts::{CacheInspectionReport, CachePurgeReport};
        use std::path::{Path, PathBuf};

        #[derive(Debug)]
        struct Checks {
            fail: Vec<UpdateComponent>,
            attempted: Vec<UpdateComponent>,
        }

        impl LauncherActions for Checks {
            fn launch_profile(&mut self, _: &ProfileId) -> Result<String, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn stop_profile(&mut self, _: &ProfileId) -> Result<String, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
                self.attempted.push(component);
                if self.fail.contains(&component) {
                    Err(error(ErrorCode::UpdateBlocked, "Synthetic failure."))
                } else {
                    Ok(format!("{component} checked"))
                }
            }
            fn apply_update(&mut self, _: UpdateComponent) -> Result<String, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn set_auto_stable(&mut self, _: UpdateComponent, _: bool) -> Result<(), CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn export_diagnostics(&mut self, _: &Path) -> Result<PathBuf, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
            fn purge_cache(&mut self, _: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
                Err(error(ErrorCode::UnsupportedCapability, "Not used."))
            }
        }

        for fail in [
            vec![],
            vec![UpdateComponent::Core],
            vec![UpdateComponent::Chromium],
            vec![UpdateComponent::Firefox],
            UpdateComponent::ALL.to_vec(),
        ] {
            let mut app = LauncherApp::new(Vec::new(), true)?;
            let mut actions = Checks {
                fail,
                attempted: Vec::new(),
            };
            for component in UpdateComponent::ALL {
                app.update_panel.set_status(component, "stale");
            }
            let result = app.check_all_updates(&mut actions);
            assert_eq!(actions.attempted, UpdateComponent::ALL);
            if actions.fail.is_empty() {
                assert!(result.is_ok());
            } else {
                let expected = format!(
                    "Update check failed for: {}.",
                    actions
                        .fail
                        .iter()
                        .map(|c| c.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                assert_eq!(result, Err(expected.clone()));
                assert_eq!(app.last_status(), expected);
            }
            for row in &app.update_panel().components {
                if actions.fail.contains(&row.component) {
                    assert_eq!(row.status_message, "Update check failed.");
                } else {
                    assert_eq!(row.status_message, format!("{} checked", row.component));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn offline_action_errors_update_last_status() -> Result<(), CoreError> {
        let mut app = LauncherApp::new(Vec::new(), true)?;
        let mut offline = CoreClientActions::new(None, None);
        let id = ProfileId::new_v4();
        app.apply_message_with_actions(LauncherMessage::SelectProfile(id), &mut offline)?;
        for msg in [
            LauncherMessage::LaunchEngine(EngineFamily::Chromium),
            LauncherMessage::LaunchSelectedProfile,
            LauncherMessage::StopSelectedProfile,
            LauncherMessage::ApplyComponentUpdate(UpdateComponent::Core),
            LauncherMessage::ToggleAutoStable(UpdateComponent::Core),
            LauncherMessage::InspectCache,
            LauncherMessage::PurgeCache {
                categories: None,
                dry_run: true,
            },
            LauncherMessage::ExportDiagnostics,
        ] {
            let err = app.apply_message_with_actions(msg, &mut offline);
            assert!(err.is_err());
            assert!(!app.last_status().is_empty());
        }
        Ok(())
    }
}
