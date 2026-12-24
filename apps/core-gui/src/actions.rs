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
use core_domain::{EngineFamily, ErrorCode, ProfileId, RequestId, SessionLifecycle};
use core_updater::UpdateComponent;

use crate::{
    ProfileRow,
    actions_helpers::{
        default_snapshot, find_installed_engine_binary, profile_row, run_worker, unavailable,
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
    fn stop_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError>;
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
}

impl CoreClientActions {
    pub fn new(endpoint: Option<LocalEndpoint>, credential: Option<CredentialRef>) -> Self {
        Self {
            endpoint,
            credential,
            launch_settings: BTreeMap::new(),
            engines: BTreeMap::new(),
            diagnostics_dir: None,
        }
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
                        core_contracts::ProfileRef {
                            profile_id: session.profile_id.clone(),
                        },
                    ))?;
                    let info: ProfileInfo = serde_json::from_value(reply).map_err(|_| invalid())?;
                    entry.insert(profile_row(info.profile_id, info.engine_family))
                }
            };
            row.active_session |= matches!(
                session.lifecycle,
                SessionLifecycle::Admitted | SessionLifecycle::Starting | SessionLifecycle::Running
            );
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
            payload,
        };
        let endpoint = LocalEndpoint::new(endpoint.as_str().into());
        let credential = CredentialRef::new(credential.token().into())?;
        run_worker(move || {
            let raw = call_blocking(&endpoint, &credential, &request).map_err(Box::new)?;
            if let Ok(reply) = serde_json::from_value::<SuccessEnvelope>(raw.clone()) {
                return Ok(reply.result);
            }
            if let Ok(reply) = serde_json::from_value::<ErrorEnvelope>(raw) {
                return Err(Box::new(reply.error));
            }
            Err(Box::new(error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an unexpected response.",
            )))
        })
    }

    fn call_client<F, Fut>(&self, action: F) -> Result<serde_json::Value, CoreError>
    where
        F: FnOnce(CoreClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<SuccessEnvelope, core_contracts::ErrorEnvelope>>
            + Send
            + 'static,
    {
        let (endpoint, credential) = self.connection()?;
        let endpoint = LocalEndpoint::new(endpoint.as_str().into());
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
            Command::new(&bin).spawn().map_err(|_| {
                error(
                    ErrorCode::RecoveryRequired,
                    &format!(
                        "Found {} binary but failed to launch it.",
                        engine_label(engine)
                    ),
                )
            })?;
            return Ok(format!(
                "Launched {} standalone ({}).",
                engine_label(engine),
                bin.display()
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
        let mut active = sessions.into_iter().filter(|s| {
            &s.profile_id == profile_id
                && matches!(
                    s.lifecycle,
                    SessionLifecycle::Admitted
                        | SessionLifecycle::Starting
                        | SessionLifecycle::Running
                )
        });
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

    fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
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
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesPolicySet(UpdatePolicyRequest {
            engine_family,
            automatic_updates: enabled,
        }))?;
        Ok(())
    }

    fn export_diagnostics(&mut self, target_dir: &Path) -> Result<PathBuf, CoreError> {
        let target_dir = self.diagnostics_dir.as_deref().unwrap_or(target_dir);
        let result = self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?;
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
        let value = self.call_client(|mut client| async move { client.inspect_cache().await })?;
        serde_json::from_value(value).map_err(|_| {
            error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an invalid cache inspection report.",
            )
        })
    }

    fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
        let value = self.call_client(|mut client| async move { client.purge_cache(req).await })?;
        serde_json::from_value(value).map_err(|_| {
            error(
                ErrorCode::ProtocolMismatch,
                "The daemon returned an invalid cache cleanup report.",
            )
        })
    }
}
