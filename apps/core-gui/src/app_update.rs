//! Message dispatch and focus navigation handlers for `LauncherApp`.

use core_contracts::{CachePurgeRequest, CoreError};
use core_domain::{ChromeThemeMode, EngineFamily, ErrorCode, support_info};
use core_updater::UpdateComponent;

use crate::{
    LauncherActions, LauncherApp, LauncherMessage,
    components::format_bytes,
    state::{FocusTarget, UiView, error},
    theme::{ResolvedChromeMode, load_palette},
    views::donate_view::wallet_copied_status,
};

impl LauncherApp {
    pub(crate) fn handle(
        &mut self,
        msg: LauncherMessage,
        actions: &mut dyn LauncherActions,
    ) -> Result<(), CoreError> {
        use LauncherMessage::*;
        match msg {
            SetChromeThemeMode(mode) => {
                let next_palette = load_palette(mode, self.host_dark)?;
                let mode_changed = next_palette.resolved_mode != self.palette.resolved_mode;
                let now = std::time::Instant::now();
                if mode_changed {
                    let from_dark = self.palette.resolved_mode == ResolvedChromeMode::Dark;
                    self.previous_palette = Some(self.palette.clone());
                    self.theme_sweep =
                        Some(crate::theme_sweep::ThemeSweepState::start(from_dark, now));
                    self.sweep_now = now;
                }
                self.palette = next_palette;
                self.chrome_theme.mode = mode;
            }
            BeginThemeSweep(_) => {}
            ThemeSweepReady(mode, id, width, height, rgba) => {
                let next_palette = load_palette(mode, self.host_dark)?;
                let mode_changed = next_palette.resolved_mode != self.palette.resolved_mode;
                let now = std::time::Instant::now();
                if mode_changed {
                    let from_dark = self.palette.resolved_mode == ResolvedChromeMode::Dark;
                    self.previous_palette = Some(self.palette.clone());
                    if width > 0
                        && height > 0
                        && rgba.len() == (width as usize) * (height as usize) * 4
                    {
                        self.sweep_frame = Some(crate::theme_sweep::CapturedFrame {
                            rgba,
                            width,
                            height,
                            id,
                        });
                    } else {
                        self.sweep_frame = None;
                    }
                    self.theme_sweep =
                        Some(crate::theme_sweep::ThemeSweepState::start(from_dark, now));
                    self.sweep_now = now;
                }
                self.palette = next_palette;
                self.chrome_theme.mode = mode;
            }
            SetHostSystemDark(dark) => {
                let next_palette = load_palette(self.chrome_theme.mode, dark)?;
                let mode_changed = next_palette.resolved_mode != self.palette.resolved_mode;
                if self.initial_theme_synced && mode_changed {
                    let now = std::time::Instant::now();
                    let from_dark = self.palette.resolved_mode == ResolvedChromeMode::Dark;
                    self.previous_palette = Some(self.palette.clone());
                    self.theme_sweep =
                        Some(crate::theme_sweep::ThemeSweepState::start(from_dark, now));
                    self.sweep_now = now;
                }
                self.initial_theme_synced = true;
                self.palette = next_palette;
                self.host_dark = dark;
            }
            WindowMotionTick(now) => {
                let _ = self.advance_window_motion(now);
            }
            ManagedDaemonReady(_) | CloseRequested(_) | CloseSnapshotReady(_, _, _, _) => {}
            ThemeSweepTick(now) => {
                self.sweep_now = now;
                if self.theme_sweep.is_some_and(|sweep| sweep.is_complete(now)) {
                    self.theme_sweep = None;
                    self.previous_palette = None;
                    self.sweep_frame = None;
                }
            }
            SetFontScale(pct) => {
                let clamped = pct.clamp(
                    crate::prefs::MIN_FONT_SCALE_PCT,
                    crate::prefs::MAX_FONT_SCALE_PCT,
                );
                self.font_scale_pct = clamped;
                self.last_status = format!("Text size set to {clamped}%.");
            }
            IncreaseFontScale => {
                let next = crate::prefs::FONT_SCALE_PRESETS
                    .into_iter()
                    .find(|&p| p > self.font_scale_pct)
                    .unwrap_or(crate::prefs::MAX_FONT_SCALE_PCT);
                self.font_scale_pct = next;
                self.last_status = format!("Text size set to {next}%.");
            }
            DecreaseFontScale => {
                let next = crate::prefs::FONT_SCALE_PRESETS
                    .into_iter()
                    .rev()
                    .find(|&p| p < self.font_scale_pct)
                    .unwrap_or(crate::prefs::MIN_FONT_SCALE_PCT);
                self.font_scale_pct = next;
                self.last_status = format!("Text size set to {next}%.");
            }
            ResetFontScale => {
                self.font_scale_pct = crate::prefs::DEFAULT_FONT_SCALE_PCT;
                self.last_status = "Text size reset to 100%.".into();
            }
            ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.last_status = if self.sidebar_collapsed {
                    "Sidebar collapsed.".into()
                } else {
                    "Sidebar expanded.".into()
                };
            }
            EntranceRevealTick(now) => {
                self.reveal_now = now;
                if self
                    .entrance_reveal
                    .is_some_and(|reveal| reveal.is_complete(now))
                {
                    self.entrance_reveal = None;
                }
            }
            WindowOpened(_)
            | StartupMonitorReady(_, _)
            | WindowResized(_)
            | DragWindow
            | MinimizeWindow
            | ToggleMaximize
            | CloseWindow
            | AuditTick => {}
            WindowMaximizedChanged(maxed) => {
                self.is_maximized = maxed;
            }
            OpenExternalUrl(url) => {
                crate::external_link::open_external_url(&url)?;
                self.last_status = format!("Opened {url} in your browser.");
            }
            SelectOsFamily(os) => {
                self.device_sim.select_os(os);
                self.last_status = format!("Device profile set to {}.", os.label());
            }
            SelectDevicePreset(preset_id) => {
                self.device_sim.select_preset(preset_id.clone());
                self.last_status = format!("Selected preset {preset_id}.");
            }
            ToggleDeviceOrientation => {
                self.device_sim.toggle_orientation();
                let orient = if self.device_sim.portrait {
                    "Portrait"
                } else {
                    "Landscape"
                };
                self.last_status = format!("Orientation set to {orient}.");
            }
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
            LaunchEngine(engine) => {
                self.selected_engine = engine;
                let preset = self.device_sim.clone();
                let status = actions.launch_engine_with_device(engine, &preset)?;
                self.set_engine_status(engine, status.clone());
                self.last_status = status;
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
                self.last_status = format!(
                    "Updated component setup (~{} est.).",
                    format_bytes(self.modular_setup.total_estimated_bytes())
                );
            }
            InspectCache => {
                let report = actions.inspect_cache()?;
                let msg = format!(
                    "Cache scan complete: {} across {} files ({} locked skipped).",
                    format_bytes(report.total_bytes),
                    report.file_count,
                    report.skipped_locked_count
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
                let verb = if dry_run { "Preview" } else { "Cleaned" };
                let msg = format!(
                    "{verb}: {} across {} files ({} locked skipped).",
                    format_bytes(report.reclaimed_bytes),
                    report.deleted_files,
                    report.skipped_locked_count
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
                    UiView::Runtime
                };
                self.last_status = if self.show_donate {
                    "Support & Donate opened."
                } else {
                    "Support & Donate closed."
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
                self.last_status = wallet_copied_status(wallet);
            }
        }
        Ok(())
    }

    pub(crate) fn focused_message(&self) -> LauncherMessage {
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
            FocusTarget::LaunchProfile => LauncherMessage::LaunchEngine(self.selected_engine),
            FocusTarget::SwitchTheme => {
                LauncherMessage::SetChromeThemeMode(match self.palette.resolved_mode {
                    ResolvedChromeMode::Dark => ChromeThemeMode::Light,
                    ResolvedChromeMode::Light => ChromeThemeMode::Dark,
                })
            }
            FocusTarget::CheckUpdates => {
                LauncherMessage::CheckComponentUpdate(UpdateComponent::Core)
            }
            FocusTarget::InspectCache => LauncherMessage::InspectCache,
            FocusTarget::ExportDiagnostics => LauncherMessage::ExportDiagnostics,
            FocusTarget::ToggleDonate => LauncherMessage::ToggleDonate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileRow;
    use core_contracts::{CacheCategory, CacheInspectionReport, CachePurgeReport};
    use core_domain::{ProfileId, WebsiteAppearance};
    use std::path::{Path, PathBuf};

    #[derive(Debug, Default)]
    struct MockActions {
        fail: bool,
        profiles: Vec<ProfileRow>,
    }

    fn mock_err() -> CoreError {
        error(ErrorCode::RecoveryRequired, "Mock failure.")
    }

    impl LauncherActions for MockActions {
        fn refresh_profiles(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(self.profiles.clone())
            }
        }
        fn launch_profile(&mut self, _id: &ProfileId) -> Result<String, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok("Profile launched.".into())
            }
        }
        fn launch_engine(&mut self, engine: EngineFamily) -> Result<String, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(format!("{engine:?} launched."))
            }
        }
        fn stop_profile(&mut self, _id: &ProfileId) -> Result<String, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok("Profile stopped.".into())
            }
        }
        fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(format!("{component}: up to date."))
            }
        }
        fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(format!("{component}: applied."))
            }
        }
        fn set_auto_stable(
            &mut self,
            _component: UpdateComponent,
            _enabled: bool,
        ) -> Result<(), CoreError> {
            if self.fail { Err(mock_err()) } else { Ok(()) }
        }
        fn export_diagnostics(&mut self, target_dir: &Path) -> Result<PathBuf, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(target_dir.join("diag.json"))
            }
        }
        fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(CacheInspectionReport {
                    total_bytes: 2048,
                    file_count: 3,
                    skipped_locked_count: 1,
                    categories: Vec::new(),
                })
            }
        }
        fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
            if self.fail {
                Err(mock_err())
            } else {
                Ok(CachePurgeReport {
                    dry_run: req.dry_run,
                    reclaimed_bytes: 1024,
                    deleted_files: 2,
                    skipped_locked_count: 0,
                    categories: Vec::new(),
                })
            }
        }
    }

    fn sample_row(engine_family: EngineFamily) -> ProfileRow {
        ProfileRow {
            profile_id: ProfileId::new_v4(),
            display_name: "Demo".into(),
            engine_family,
            device_preset_id: "win11".into(),
            data_dir: PathBuf::new(),
            website_appearance: WebsiteAppearance::FollowProfileDefault,
            identity_seed_commitment: "abc".into(),
            active_session: false,
        }
    }

    #[test]
    fn handle_covers_all_messages_success_and_error_paths() -> Result<(), CoreError> {
        let row_c = sample_row(EngineFamily::Chromium);
        let row_f = sample_row(EngineFamily::Firefox);
        let mut app = LauncherApp::new(Vec::new(), true)?;
        let mut ok_actions = MockActions {
            fail: false,
            profiles: vec![row_c.clone(), row_f],
        };
        let mut fail_actions = MockActions {
            fail: true,
            profiles: Vec::new(),
        };

        assert!(
            app.apply_message_with_actions(LauncherMessage::LaunchSelectedProfile, &mut ok_actions)
                .is_err()
        );
        assert!(
            app.apply_message_with_actions(LauncherMessage::StopSelectedProfile, &mut ok_actions)
                .is_err()
        );
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::SelectProfile(ProfileId::new_v4()),
                &mut ok_actions
            )
            .is_err()
        );

        app.apply_message_with_actions(
            LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Light),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(LauncherMessage::SetHostSystemDark(false), &mut ok_actions)?;
        for view in UiView::ALL {
            app.apply_message_with_actions(LauncherMessage::SelectView(view), &mut ok_actions)?;
            assert_eq!(app.active_view(), view);
        }
        app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut ok_actions)?;
        assert!(app.daemon_connected());

        app.apply_message_with_actions(
            LauncherMessage::SelectEngine(EngineFamily::Firefox),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(
            LauncherMessage::SelectProfile(row_c.profile_id),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(LauncherMessage::LaunchSelectedProfile, &mut ok_actions)?;
        app.apply_message_with_actions(LauncherMessage::StopSelectedProfile, &mut ok_actions)?;
        app.apply_message_with_actions(
            LauncherMessage::LaunchEngine(EngineFamily::Chromium),
            &mut ok_actions,
        )?;
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::LaunchEngine(EngineFamily::Firefox),
                &mut fail_actions
            )
            .is_err()
        );

        app.apply_message_with_actions(
            LauncherMessage::CheckComponentUpdate(UpdateComponent::Chromium),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(
            LauncherMessage::ApplyComponentUpdate(UpdateComponent::Firefox),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(
            LauncherMessage::ToggleAutoStable(UpdateComponent::Chromium),
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(
            LauncherMessage::ToggleAutoStable(UpdateComponent::Chromium),
            &mut ok_actions,
        )?;
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::CheckComponentUpdate(UpdateComponent::Core),
                &mut fail_actions
            )
            .is_err()
        );
        app.apply_message_with_actions(
            LauncherMessage::ToggleInstallComponent(crate::InstallComponent::Firefox),
            &mut ok_actions,
        )?;

        app.apply_message_with_actions(LauncherMessage::InspectCache, &mut ok_actions)?;
        app.apply_message_with_actions(
            LauncherMessage::PurgeCache {
                categories: Some(vec![CacheCategory::TempScratch]),
                dry_run: true,
            },
            &mut ok_actions,
        )?;
        app.apply_message_with_actions(
            LauncherMessage::PurgeCache {
                categories: None,
                dry_run: false,
            },
            &mut ok_actions,
        )?;
        assert!(
            app.apply_message_with_actions(LauncherMessage::InspectCache, &mut fail_actions)
                .is_err()
        );

        app.apply_message_with_actions(LauncherMessage::ExportDiagnostics, &mut ok_actions)?;
        let donate_before = app.show_donate();
        app.apply_message_with_actions(LauncherMessage::ToggleDonate, &mut ok_actions)?;
        assert_eq!(app.show_donate(), !donate_before);
        app.apply_message_with_actions(LauncherMessage::ToggleDonate, &mut ok_actions)?;
        assert_eq!(app.show_donate(), donate_before);
        let wallet = &support_info().wallets[0];
        app.apply_message_with_actions(
            LauncherMessage::CopyWalletAddress {
                network: wallet.network.to_owned(),
                address: wallet.address.to_owned(),
            },
            &mut ok_actions,
        )?;
        assert!(
            app.apply_message_with_actions(
                LauncherMessage::CopyWalletAddress {
                    network: "unknown".into(),
                    address: "0x0".into(),
                },
                &mut ok_actions
            )
            .is_err()
        );

        assert!(
            app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut fail_actions)
                .is_err()
        );
        assert!(!app.daemon_connected());

        app.apply_message_with_actions(LauncherMessage::FocusPrevious, &mut ok_actions)?;
        for _ in 0..FocusTarget::ALL.len() {
            app.apply_message_with_actions(LauncherMessage::FocusNext, &mut ok_actions)?;
            let _ = app.message_for(app.focused_target());
        }
        app.apply_message_with_actions(LauncherMessage::ActivateFocused, &mut ok_actions)?;
        Ok(())
    }
}
