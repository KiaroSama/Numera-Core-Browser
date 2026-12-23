//! Daemon IPC action trait and blocking-thread client implementation for core-gui.

use std::{
    collections::BTreeMap,
    fmt,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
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

use crate::{ProfileRow, state::error};

pub trait LauncherActions: fmt::Debug {
    fn refresh_profiles(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
        Ok(Vec::new())
    }
    fn launch_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError>;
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
        let profiles = diagnostics.get("profiles").ok_or_else(invalid)?;
        let profiles: Vec<ProfileInfo> =
            serde_json::from_value(profiles.clone()).map_err(|_| invalid())?;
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
                    let profile: ProfileInfo =
                        serde_json::from_value(reply).map_err(|_| invalid())?;
                    if profile.profile_id != session.profile_id {
                        return Err(invalid());
                    }
                    entry.insert(profile_row(profile.profile_id, profile.engine_family))
                }
            };
            row.active_session |= matches!(
                session.lifecycle,
                SessionLifecycle::Admitted
                    | SessionLifecycle::Starting
                    | SessionLifecycle::Running
                    | SessionLifecycle::Stopping
                    | SessionLifecycle::RecoveryRequired
            );
        }
        self.engines = rows
            .values()
            .map(|row| (row.profile_id.clone(), row.engine_family))
            .collect();
        Ok(rows.into_values().collect())
    }

    fn connection(&self) -> Result<(&LocalEndpoint, &CredentialRef), CoreError> {
        self.endpoint.as_ref().zip(self.credential.as_ref()).ok_or_else(|| unavailable(
            "Connect numera-core-daemon and set NUMERA_CORE_AUTH_TOKEN before using this action.",
        ))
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
        // Run async CoreClient on a dedicated thread outside the GUI's Tokio runtime.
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
                "This daemon wire version cannot update Core. Use the standalone updater.",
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
                    .ok_or_else(|| unavailable("Refresh the profile list before launching."))?,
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
        let mut active = sessions.into_iter().filter(|session| {
            &session.profile_id == profile_id
                && matches!(
                    session.lifecycle,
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
                "The selected profile has more than one active session.",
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
                |value| format!("daemon reachable (version {value})"),
            );
            return Ok(format!(
                "Core: {reachable}. Check GitHub Releases or use the standalone updater for Core packages."
            ));
        }
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesCheck(UpdateSelection {
            engine_family,
            package_digest: None,
        }))?;
        Ok(format!(
            "{component}: the daemon completed the update check."
        ))
    }

    fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        let engine_family = self.engine_family(component)?;
        self.call(OperationPayload::UpdatesApply(UpdateSelection {
            engine_family,
            package_digest: None,
        }))?;
        Ok(format!(
            "{component}: update request accepted by the daemon."
        ))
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

fn profile_row(profile_id: ProfileId, engine_family: EngineFamily) -> ProfileRow {
    ProfileRow {
        display_name: profile_id.to_string(),
        profile_id,
        engine_family,
        device_preset_id: String::new(),
        data_dir: PathBuf::new(),
        website_appearance: core_domain::WebsiteAppearance::FollowProfileDefault,
        identity_seed_commitment: String::new(),
        active_session: false,
    }
}

fn default_snapshot(
    profile: &ProfileId,
    engine: EngineFamily,
) -> Result<LaunchSnapshot, CoreError> {
    let material = profile.as_str().replace('-', "");
    serde_json::from_value(serde_json::json!({
        "profile_id": profile, "launch_id": RequestId::new_v4(), "idempotency_key": RequestId::new_v4(), "authority_ref": "local",
        "engine": engine, "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": {"schema_revision": 1, "seed": material.repeat(2), "strict": false}, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.0.0", "mode": "system"}, "website_appearance": "follow_profile_default",
        "resource_grant": profile, "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    })).map_err(|_| error(ErrorCode::InvalidConfiguration, "Cannot construct standalone launch settings for this profile."))
}

fn unavailable(message: &str) -> CoreError {
    error(ErrorCode::UnsupportedCapability, message)
}

fn run_worker<F>(job: F) -> Result<serde_json::Value, CoreError>
where
    F: FnOnce() -> Result<serde_json::Value, Box<CoreError>> + Send + 'static,
{
    let worker = std::thread::Builder::new().spawn(job).map_err(|_| {
        error(
            ErrorCode::InsufficientResources,
            "Cannot start the daemon IPC worker thread.",
        )
    })?;
    worker
        .join()
        .map_err(|_| {
            error(
                ErrorCode::RecoveryRequired,
                "The daemon IPC worker thread terminated unexpectedly.",
            )
        })?
        .map_err(|err| *err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_actions_fail_cleanly_and_helpers_work() {
        let mut actions = CoreClientActions::new(None, None);
        assert!(!actions.is_connected());
        actions.set_diagnostics_dir(PathBuf::from("diag-out"));

        let profile_id = ProfileId::new_v4();
        let row = profile_row(profile_id.clone(), EngineFamily::Chromium);
        assert_eq!(row.profile_id, profile_id);
        assert_eq!(row.engine_family, EngineFamily::Chromium);

        let snap = default_snapshot(&profile_id, EngineFamily::Firefox);
        assert!(snap.is_ok());
        if let Ok(snap) = snap {
            assert_eq!(snap.profile_id, profile_id);
            assert_eq!(snap.engine, EngineFamily::Firefox);
            actions.set_launch_snapshot(snap);
        }

        assert!(actions.refresh_profiles().is_err());
        assert!(actions.launch_profile(&profile_id).is_err());
        assert!(actions.stop_profile(&profile_id).is_err());
        assert!(actions.check_updates(UpdateComponent::Core).is_err());
        assert!(actions.apply_update(UpdateComponent::Chromium).is_err());
        assert!(
            actions
                .set_auto_stable(UpdateComponent::Firefox, false)
                .is_err()
        );
        assert!(actions.export_diagnostics(Path::new("diag-out")).is_err());
        assert!(actions.inspect_cache().is_err());
        assert!(
            actions
                .purge_cache(CachePurgeRequest {
                    categories: None,
                    dry_run: true,
                })
                .is_err()
        );

        assert!(actions.engine_family(UpdateComponent::Core).is_err());
        assert!(actions.engine_family(UpdateComponent::Chromium).is_err());
        if let Ok(cred) = CredentialRef::new("fixture-gui-actions-token-12345".to_owned()) {
            let connected = CoreClientActions::new(
                Some(LocalEndpoint::new("ipc://fixture-gui-test".to_owned())),
                Some(cred),
            );
            assert!(connected.is_connected());
            assert!(connected.engine_family(UpdateComponent::Core).is_err());
            assert_eq!(
                connected.engine_family(UpdateComponent::Chromium).ok(),
                Some(EngineFamily::Chromium)
            );
            assert_eq!(
                connected.engine_family(UpdateComponent::Firefox).ok(),
                Some(EngineFamily::Firefox)
            );
        }

        let invalid_ep = CoreClientActions::from_cli_or_env(Some(String::new()), None);
        assert!(!invalid_ep.is_connected());
    }
}
