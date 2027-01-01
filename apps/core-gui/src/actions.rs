//! Daemon IPC action trait and blocking-thread client implementation for core-gui.

use std::{
    collections::BTreeMap,
    fmt,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use core_client::{CoreClient, CredentialRef, LocalEndpoint, call_blocking};
use core_contracts::{
    CacheInspectionReport, CachePurgeReport, CachePurgeRequest, CoreError, EmptyRequest,
    ErrorEnvelope, LaunchPlan, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR,
    OperationPayload, RequestEnvelope, SessionFilter, SessionLaunchRequest, SessionStopRequest,
    SessionView, SuccessEnvelope, UpdatePolicyRequest, UpdateSelection,
};
use core_domain::{EngineFamily, ErrorCode, ProfileId, RequestId};
use core_updater::UpdateComponent;

use crate::{
    ProfileRow,
    actions_helpers::{
        default_snapshot, find_installed_engine_binary, is_active_session,
        profile_activity_from_response, profile_row, run_worker, unavailable,
    },
    state::{engine_label, error},
};

pub trait LauncherActions: fmt::Debug {
    fn refresh_profiles(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
        Ok(Vec::new())
    }
    fn launch_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError>;
    fn launch_engine(&mut self, engine: EngineFamily) -> Result<String, CoreError> {
        Err(unavailable(&format!(
            "{} engine is not installed locally yet. Open Engines & Updates to download it, or connect Numera Browser.",
            engine_label(engine)
        )))
    }
    fn launch_engine_with_device(
        &mut self,
        engine: EngineFamily,
        _device: &crate::state::DeviceSimState,
    ) -> Result<String, CoreError> {
        self.launch_engine(engine)
    }
    fn stop_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError>;
    fn profile_session_active(&mut self, _profile_id: &ProfileId) -> Result<bool, CoreError> {
        Err(unavailable("Profile session status is unavailable."))
    }
    fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError>;
    fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError>;
    fn set_auto_stable(
        &mut self,
        component: UpdateComponent,
        enabled: bool,
    ) -> Result<(), CoreError>;
    fn export_diagnostics(&mut self, target_dir: &Path) -> Result<PathBuf, CoreError>;
    fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError>;
    fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError>;
}

#[derive(Debug, Default)]
pub struct CoreClientActions {
    endpoint: Option<LocalEndpoint>,
    credential: Option<CredentialRef>,
    launch_settings: BTreeMap<ProfileId, LaunchSnapshot>,
    engines: BTreeMap<ProfileId, EngineFamily>,
    diagnostics_dir: Option<PathBuf>,
    local_fallback: bool,
}

impl CoreClientActions {
    pub fn new(endpoint: Option<LocalEndpoint>, credential: Option<CredentialRef>) -> Self {
        Self {
            endpoint,
            credential,
            launch_settings: BTreeMap::new(),
            engines: BTreeMap::new(),
            diagnostics_dir: None,
            local_fallback: false,
        }
    }

    pub fn with_local_fallback(mut self, enabled: bool) -> Self {
        self.local_fallback = enabled;
        self
    }

    fn local_state_dir(&self) -> PathBuf {
        crate::prefs::app_data_dir().join("updater-state")
    }

    pub fn from_env() -> Self {
        Self::from_cli_or_env(None, None)
    }

    pub fn from_cli_or_env(endpoint: Option<String>, token: Option<String>) -> Self {
        let credential = token
            .or_else(|| std::env::var("NUMERA_CORE_AUTH_TOKEN").ok())
            .and_then(|value| CredentialRef::new(value).ok());
        let endpoint = endpoint
            .filter(|value| !value.trim().is_empty())
            .map(LocalEndpoint::new)
            .unwrap_or_else(LocalEndpoint::from_env_or_default);
        Self::new(Some(endpoint), credential)
    }

    pub fn is_connected(&self) -> bool {
        self.endpoint.is_some() && self.credential.is_some()
    }

    pub fn attach_managed_daemon(&mut self, endpoint: LocalEndpoint, token: String) {
        self.endpoint = Some(endpoint);
        self.credential = CredentialRef::new(token).ok();
    }

    pub fn set_diagnostics_dir(&mut self, path: PathBuf) {
        self.diagnostics_dir = Some(path);
    }

    pub fn set_launch_snapshot(&mut self, snapshot: LaunchSnapshot) {
        self.launch_settings
            .insert(snapshot.profile_id.clone(), snapshot);
    }

    pub fn sync_profiles_from_daemon(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
        let diagnostics = self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?;
        let sessions = self.call(OperationPayload::SessionList(SessionFilter {
            profile_id: None,
        }))?;
        let invalid = || {
            error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an invalid profile or session list.",
            )
        };
        #[derive(serde::Deserialize)]
        struct ProfileInfo {
            profile_id: ProfileId,
            engine_family: EngineFamily,
        }
        let profiles: Vec<ProfileInfo> =
            serde_json::from_value(diagnostics.get("profiles").ok_or_else(invalid)?.clone())
                .map_err(|_| invalid())?;
        let sessions: Vec<SessionView> = serde_json::from_value(sessions).map_err(|_| invalid())?;
        let mut rows = BTreeMap::new();
        for profile in profiles {
            rows.insert(
                profile.profile_id.clone(),
                profile_row(profile.profile_id, profile.engine_family),
            );
        }
        for session in sessions {
            let row = match rows.entry(session.profile_id.clone()) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let reply = self.call(OperationPayload::ProfileInspect(
                        core_contracts::ProfileRequest {
                            profile_id: session.profile_id.clone(),
                        },
                    ))?;
                    let info: ProfileInfo = serde_json::from_value(reply).map_err(|_| invalid())?;
                    entry.insert(profile_row(info.profile_id, info.engine_family))
                }
            };
            row.active_session |= is_active_session(session.lifecycle);
        }
        self.engines = rows
            .values()
            .map(|row| (row.profile_id.clone(), row.engine_family))
            .collect();
        Ok(rows.into_values().collect())
    }

    fn connection(&self) -> Result<(&LocalEndpoint, &CredentialRef), CoreError> {
        match (self.endpoint.as_ref(), self.credential.as_ref()) {
            (Some(endpoint), Some(credential)) => Ok((endpoint, credential)),
            _ => Err(unavailable(
                "Connect Numera Browser daemon (set endpoint and token) first.",
            )),
        }
    }

    fn call(&self, payload: OperationPayload) -> Result<serde_json::Value, CoreError> {
        let (endpoint, credential) = self.connection()?;
        let request = RequestEnvelope {
            namespace: NCB_NAMESPACE.into(),
            wire_major: NCB_WIRE_MAJOR,
            schema_revision: NCB_SCHEMA_REVISION,
            request_id: RequestId::new_v4(),
            deadline_ms: 10_000,
            operation: payload.operation(),
            payload,
            extensions: None,
        };
        let endpoint = endpoint.clone();
        let credential = CredentialRef::new(credential.token().into())?;
        // Blocking IPC must run outside the GUI's Tokio runtime.
        run_worker(move || {
            call_blocking(endpoint, credential, &request)
                .map(|reply| reply.result)
                .map_err(|failure| Box::new(failure.error))
        })
    }

    fn call_client<F, Fut>(&self, action: F) -> Result<serde_json::Value, CoreError>
    where
        F: FnOnce(CoreClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<SuccessEnvelope, ErrorEnvelope>>,
    {
        let (endpoint, credential) = self.connection()?;
        let endpoint = endpoint.clone();
        let credential = CredentialRef::new(credential.token().into())?;
        run_worker(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Box::new(unavailable("Local daemon runtime unavailable.")))?;
            runtime.block_on(async move {
                let client = CoreClient::connect(endpoint, credential)
                    .await
                    .map_err(Box::new)?;
                action(client)
                    .await
                    .map(|reply| reply.result)
                    .map_err(|failure| Box::new(failure.error))
            })
        })
    }

    fn engine_family(&self, component: UpdateComponent) -> Result<EngineFamily, CoreError> {
        self.connection()?;
        match component {
            UpdateComponent::Chromium => Ok(EngineFamily::Chromium),
            UpdateComponent::Firefox => Ok(EngineFamily::Firefox),
            UpdateComponent::Core => Err(unavailable(
                "Core updates run through the standalone updater or GitHub Releases.",
            )),
        }
    }
}

impl LauncherActions for CoreClientActions {
    fn refresh_profiles(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
        self.sync_profiles_from_daemon()
    }

    fn launch_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError> {
        self.connection()?;
        let snapshot = match self.launch_settings.get(profile_id) {
            Some(snapshot) => snapshot.clone(),
            None => default_snapshot(
                profile_id,
                *self
                    .engines
                    .get(profile_id)
                    .ok_or_else(|| unavailable("Reconnect to refresh runtime state first."))?,
            )?,
        };
        let plan: LaunchPlan =
            serde_json::from_value(self.call(OperationPayload::LaunchPlan(snapshot.clone()))?)
                .map_err(|_| {
                    error(
                        ErrorCode::ProtocolMismatch,
                        "The daemon returned an invalid launch plan.",
                    )
                })?;
        self.call(OperationPayload::SessionLaunch(SessionLaunchRequest {
            snapshot,
            plan_digest: plan.plan_digest,
        }))?;
        Ok("Launch request accepted by the daemon.".into())
    }

    fn launch_engine(&mut self, engine: EngineFamily) -> Result<String, CoreError> {
        self.launch_engine_with_device(engine, &crate::state::DeviceSimState::default())
    }

    fn launch_engine_with_device(
        &mut self,
        engine: EngineFamily,
        device: &crate::state::DeviceSimState,
    ) -> Result<String, CoreError> {
        if self.is_connected()
            && let Some(profile_id) = self
                .engines
                .iter()
                .find(|(_, f)| **f == engine)
                .map(|(id, _)| id.clone())
        {
            return self.launch_profile(&profile_id);
        }
        if let Some(bin) = find_installed_engine_binary(engine) {
            let safe_names: &[&str] = match engine {
                EngineFamily::Chromium => &[
                    "chrome.exe",
                    "chrome",
                    "numera-chromium.exe",
                    "numera-chromium",
                ],
                EngineFamily::Firefox => &[
                    "firefox.exe",
                    "firefox",
                    "numera-firefox.exe",
                    "numera-firefox",
                ],
            };
            let is_safe_bin = bin.is_absolute()
                && bin.is_file()
                && !bin
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                && bin
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| safe_names.iter().any(|a| n.eq_ignore_ascii_case(a)));
            if !is_safe_bin {
                return Err(error(
                    ErrorCode::InvalidConfiguration,
                    "Resolved browser binary path failed safety validation.",
                ));
            }
            let mut cmd = Command::new(&bin);
            crate::actions_helpers::apply_device_preset_args(&mut cmd, engine, device);
            cmd.spawn().map_err(|_| {
                error(
                    ErrorCode::RecoveryRequired,
                    &format!(
                        "Found {} binary but failed to launch it.",
                        engine_label(engine)
                    ),
                )
            })?;
            return Ok(format!(
                "Launched {} ({}, {}).",
                engine_label(engine),
                device.preset_id,
                if device.portrait {
                    "portrait"
                } else {
                    "landscape"
                }
            ));
        }
        Err(unavailable(&format!(
            "{} engine is not installed locally yet. Open Engines & Updates to download it, or connect Numera Browser.",
            engine_label(engine)
        )))
    }

    fn stop_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError> {
        let sessions: Vec<SessionView> =
            serde_json::from_value(self.call(OperationPayload::SessionList(SessionFilter {
                profile_id: Some(profile_id.clone()),
            }))?)
            .map_err(|_| {
                error(
                    ErrorCode::ProtocolMismatch,
                    "The daemon returned an invalid session list.",
                )
            })?;
        let mut active = sessions
            .into_iter()
            .filter(|s| &s.profile_id == profile_id && is_active_session(s.lifecycle));
        let session = active
            .next()
            .ok_or_else(|| unavailable("No active session was found for the selected profile."))?;
        if active.next().is_some() {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "More than one active session is bound to that profile.",
            ));
        }
        self.call(OperationPayload::SessionStop(SessionStopRequest {
            session_id: session.session_id,
            stop_policy: "graceful".into(),
        }))?;
        Ok("Stop request accepted by the daemon.".into())
    }

    fn profile_session_active(&mut self, profile_id: &ProfileId) -> Result<bool, CoreError> {
        let response = self.call(OperationPayload::SessionList(SessionFilter {
            profile_id: Some(profile_id.clone()),
        }))?;
        profile_activity_from_response(profile_id, response)
    }

    fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        if !self.is_connected() && self.local_fallback {
            let installed = match component {
                UpdateComponent::Core => format!("v{}", crate::state::CORE_VERSION),
                UpdateComponent::Chromium => {
                    if find_installed_engine_binary(EngineFamily::Chromium).is_some() {
                        "installed locally".into()
                    } else {
                        "not installed".into()
                    }
                }
                UpdateComponent::Firefox => {
                    if find_installed_engine_binary(EngineFamily::Firefox).is_some() {
                        "installed locally".into()
                    } else {
                        "not installed".into()
                    }
                }
            };
            return Ok(format!(
                "{component}: {installed}. Signed updates are published on GitHub Releases."
            ));
        }
        self.connection()?;
        if component == UpdateComponent::Core {
            let diagnostics = self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?;
            let version = diagnostics
                .get("version")
                .and_then(serde_json::Value::as_str);
            let reachable = version.map_or_else(
                || "daemon reachable".into(),
                |value| format!("daemon reachable (v{value})"),
            );
            return Ok(format!(
                "Core: {reachable}. Check GitHub Releases or the standalone updater for Core packages."
            ));
        }
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesCheck(UpdateSelection {
            engine_family,
            package_digest: None,
        }))?;
        Ok(format!("{component}: update check completed."))
    }

    fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        if !self.is_connected() && self.local_fallback {
            return Ok(format!(
                "{component}: no staged update available offline. Open Releases to download newer signed packages."
            ));
        }
        if component == UpdateComponent::Core && self.local_fallback {
            return Ok("Core updates run from GitHub Releases or the signed installer.".into());
        }
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesApply(UpdateSelection {
            engine_family,
            package_digest: None,
        }))?;
        Ok(format!("{component}: update request accepted."))
    }

    fn set_auto_stable(
        &mut self,
        component: UpdateComponent,
        enabled: bool,
    ) -> Result<(), CoreError> {
        if (!self.is_connected() || component == UpdateComponent::Core) && self.local_fallback {
            let path = crate::prefs::prefs_path();
            let mut prefs = crate::prefs::load_prefs_from(&path);
            prefs.auto_stable.insert(component.to_string(), enabled);
            let _ = crate::prefs::save_prefs_to(&path, &prefs);
            return Ok(());
        }
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesPolicySet(UpdatePolicyRequest {
            engine_family,
            automatic_updates: enabled,
        }))?;
        Ok(())
    }

    fn export_diagnostics(&mut self, target_dir: &Path) -> Result<PathBuf, CoreError> {
        let target_dir = self.diagnostics_dir.as_deref().unwrap_or(target_dir);
        let result = if self.is_connected() {
            self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?
        } else if self.local_fallback {
            serde_json::json!({
                "mode": "standalone",
                "version": crate::state::CORE_VERSION,
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "chromium_installed": find_installed_engine_binary(EngineFamily::Chromium).is_some(),
                "firefox_installed": find_installed_engine_binary(EngineFamily::Firefox).is_some(),
                "cli_sibling_present": crate::managed_daemon::find_sibling_cli().is_some(),
            })
        } else {
            self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?
        };
        let bytes = serde_json::to_vec_pretty(&result).map_err(|_| {
            error(
                ErrorCode::InvalidConfiguration,
                "Cannot encode daemon diagnostics.",
            )
        })?;
        std::fs::create_dir_all(target_dir).map_err(|_| {
            error(
                ErrorCode::RecoveryRequired,
                "Cannot create the diagnostics export directory.",
            )
        })?;
        let path = target_dir.join(format!(
            "numera-core-diagnostics-{}.json",
            RequestId::new_v4()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path).map_err(|_| {
            error(
                ErrorCode::InvalidConfiguration,
                "Cannot create the diagnostics export.",
            )
        })?;
        if file
            .write_all(&bytes)
            .and_then(|()| file.sync_all())
            .is_err()
        {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error(
                ErrorCode::RecoveryRequired,
                "Cannot save the diagnostics export.",
            ));
        }
        Ok(path)
    }

    fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
        if !self.is_connected() && self.local_fallback {
            let mgr = core_updater::UpdaterService::new(self.local_state_dir())?;
            return core_updater::inspect_cache(mgr.state_dir(), mgr.active_store(), mgr.leases());
        }
        let value = self.call_client(|mut client| async move { client.inspect_cache().await })?;
        serde_json::from_value(value).map_err(|_| {
            error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an invalid cache inspection report.",
            )
        })
    }

    fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
        if !self.is_connected() && self.local_fallback {
            let mgr = core_updater::UpdaterService::new(self.local_state_dir())?;
            return core_updater::purge_cache(
                mgr.state_dir(),
                mgr.active_store(),
                mgr.leases(),
                &req,
            );
        }
        let value = self.call_client(|mut client| async move { client.purge_cache(req).await })?;
        serde_json::from_value(value).map_err(|_| {
            error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an invalid cache cleanup report.",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_actions_fail_closed_without_endpoint_or_token() -> Result<(), CoreError> {
        let mut actions = CoreClientActions::new(None, None);
        assert!(!actions.is_connected());

        let id = ProfileId::new_v4();
        let snap = default_snapshot(&id, EngineFamily::Chromium)?;
        actions.set_launch_snapshot(snap);
        actions.set_diagnostics_dir(std::env::temp_dir());

        assert!(actions.refresh_profiles().is_err());
        assert!(actions.launch_profile(&id).is_err());
        assert!(actions.stop_profile(&id).is_err());
        assert!(actions.check_updates(UpdateComponent::Core).is_err());
        assert!(actions.check_updates(UpdateComponent::Chromium).is_err());
        assert!(actions.apply_update(UpdateComponent::Firefox).is_err());
        assert!(
            actions
                .set_auto_stable(UpdateComponent::Core, false)
                .is_err()
        );
        assert!(actions.export_diagnostics(Path::new(".")).is_err());
        assert!(actions.inspect_cache().is_err());
        assert!(
            actions
                .purge_cache(CachePurgeRequest {
                    categories: None,
                    dry_run: true,
                })
                .is_err()
        );
        let with_endpoint =
            CoreClientActions::from_cli_or_env(Some("127.0.0.1:0".into()), Some("T".repeat(40)));
        assert!(with_endpoint.is_connected());
        assert_eq!(
            with_endpoint.engine_family(UpdateComponent::Chromium)?,
            EngineFamily::Chromium
        );
        assert_eq!(
            with_endpoint.engine_family(UpdateComponent::Firefox)?,
            EngineFamily::Firefox
        );
        assert_eq!(
            with_endpoint
                .engine_family(UpdateComponent::Core)
                .err()
                .map(|err| err.code),
            Some(ErrorCode::UnsupportedCapability)
        );
        Ok(())
    }

    #[test]
    fn default_trait_launch_engine_reports_unavailable() -> Result<(), CoreError> {
        #[derive(Debug)]
        struct Minimal;
        impl LauncherActions for Minimal {
            fn launch_profile(&mut self, _id: &ProfileId) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn stop_profile(&mut self, _id: &ProfileId) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn check_updates(&mut self, _c: UpdateComponent) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn apply_update(&mut self, _c: UpdateComponent) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn set_auto_stable(&mut self, _c: UpdateComponent, _e: bool) -> Result<(), CoreError> {
                Ok(())
            }
            fn export_diagnostics(&mut self, _d: &Path) -> Result<PathBuf, CoreError> {
                Ok(PathBuf::new())
            }
            fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
                Err(unavailable("no"))
            }
            fn purge_cache(
                &mut self,
                _r: CachePurgeRequest,
            ) -> Result<CachePurgeReport, CoreError> {
                Err(unavailable("no"))
            }
        }
        let mut minimal = Minimal;
        assert!(minimal.refresh_profiles()?.is_empty());
        assert_eq!(
            minimal
                .launch_engine(EngineFamily::Chromium)
                .err()
                .map(|err| err.code),
            Some(ErrorCode::UnsupportedCapability)
        );
        Ok(())
    }

    #[test]
    fn local_fallback_actions_handle_cache_updates_and_diagnostics() -> Result<(), CoreError> {
        let mut actions = CoreClientActions::new(None, None).with_local_fallback(true);
        let temp_dir = tempfile::tempdir().map_err(|_| unavailable("temp dir failed"))?;
        let tmp = temp_dir.path().to_path_buf();

        let diag = actions.export_diagnostics(&tmp)?;
        assert!(diag.is_file());
        assert!(!actions.check_updates(UpdateComponent::Core)?.is_empty());
        assert!(!actions.check_updates(UpdateComponent::Chromium)?.is_empty());
        assert!(!actions.check_updates(UpdateComponent::Firefox)?.is_empty());
        let _ = actions.set_auto_stable(UpdateComponent::Firefox, false);
        let report = actions.inspect_cache()?;
        assert_eq!(report.file_count, 0);
        let purge = actions.purge_cache(CachePurgeRequest {
            categories: None,
            dry_run: true,
        })?;
        assert!(purge.dry_run);
        let _ = actions.apply_update(UpdateComponent::Core);
        let _ = actions.refresh_profiles();
        let pid = ProfileId::new_v4();
        let _ = actions.launch_profile(&pid);
        let _ = actions.stop_profile(&pid);
        let purge_real = actions.purge_cache(CachePurgeRequest {
            categories: Some(vec![core_contracts::CacheCategory::TempScratch]),
            dry_run: false,
        })?;
        assert!(!purge_real.dry_run);
        actions.set_diagnostics_dir(tmp);
        assert!(!actions.is_connected());
        let env_actions = CoreClientActions::from_env();
        let _ = env_actions.is_connected();
        actions.attach_managed_daemon(LocalEndpoint::new("127.0.0.1:0"), "x".repeat(40));
        assert!(actions.is_connected());
        let _ = actions.launch_engine(EngineFamily::Chromium);
        let _ = actions.launch_engine_with_device(
            EngineFamily::Firefox,
            &crate::state::DeviceSimState::default(),
        );
        Ok(())
    }
}
