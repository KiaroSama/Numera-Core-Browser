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
                self.palette = load_palette(mode, self.host_dark)?;
                self.chrome_theme.mode = mode;
            }
            SetHostSystemDark(dark) => {
                self.palette = load_palette(self.chrome_theme.mode, dark)?;
                self.host_dark = dark;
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
                let status = actions.launch_engine(engine)?;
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
