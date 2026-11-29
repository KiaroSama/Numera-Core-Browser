use std::{
    collections::BTreeMap,
    fmt,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
};

use core_client::{CredentialRef, LocalEndpoint, call_blocking};
use core_contracts::{
    CoreError, EmptyRequest, LaunchPlan, LaunchSnapshot, NCB_NAMESPACE, NCB_SCHEMA_REVISION,
    NCB_WIRE_MAJOR, OperationPayload, RequestEnvelope, SessionFilter, SessionLaunchRequest,
    SessionStopRequest, SessionView, UpdatePolicyRequest, UpdateSelection,
};
use core_domain::{EngineFamily, ErrorCode, ProfileId, RequestId, SessionLifecycle};
use core_updater::UpdateComponent;

use crate::error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentUpdateRow {
    pub component: UpdateComponent,
    pub installed_version: String,
    pub available_version: Option<String>,
    pub auto_stable_enabled: bool,
    pub status_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePanelState {
    pub components: Vec<ComponentUpdateRow>,
}

impl UpdatePanelState {
    pub fn default_rows() -> Self {
        Self {
            components: [
                UpdateComponent::Core,
                UpdateComponent::Chromium,
                UpdateComponent::Firefox,
            ]
            .into_iter()
            .map(|component| ComponentUpdateRow {
                component,
                installed_version: String::new(),
                available_version: None,
                auto_stable_enabled: true,
                status_message: String::new(),
            })
            .collect(),
        }
    }

    pub fn toggle_auto_stable(&mut self, component: UpdateComponent) {
        if let Some(row) = self
            .components
            .iter_mut()
            .find(|row| row.component == component)
        {
            row.auto_stable_enabled = !row.auto_stable_enabled;
        }
    }

    pub fn set_status(&mut self, component: UpdateComponent, msg: impl Into<String>) {
        if let Some(row) = self
            .components
            .iter_mut()
            .find(|row| row.component == component)
        {
            row.status_message = msg.into();
        }
    }
}

pub trait LauncherActions: fmt::Debug {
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
}

#[derive(Debug, Default)]
pub struct CoreClientActions {
    endpoint: Option<LocalEndpoint>,
    credential: Option<CredentialRef>,
    launch_settings: BTreeMap<ProfileId, LaunchSnapshot>,
}

impl CoreClientActions {
    pub fn new(endpoint: Option<LocalEndpoint>, credential: Option<CredentialRef>) -> Self {
        Self {
            endpoint,
            credential,
            launch_settings: BTreeMap::new(),
        }
    }

    pub fn from_env() -> Self {
        let credential = std::env::var("NUMERA_CORE_AUTH_TOKEN")
            .ok()
            .and_then(|value| CredentialRef::new(value).ok());
        let endpoint = credential
            .as_ref()
            .map(|_| LocalEndpoint::from_env_or_default());
        Self::new(endpoint, credential)
    }

    pub fn set_launch_snapshot(&mut self, snapshot: LaunchSnapshot) {
        self.launch_settings
            .insert(snapshot.profile_id.clone(), snapshot);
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
        call_blocking(
            endpoint.clone(),
            CredentialRef::new(credential.token().into())?,
            &request,
        )
        .map(|reply| reply.result)
        .map_err(|failure| failure.error)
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
    fn launch_profile(&mut self, profile_id: &ProfileId) -> Result<String, CoreError> {
        self.connection()?;
        let snapshot = self
            .launch_settings
            .get(profile_id)
            .cloned()
            .ok_or_else(|| {
                unavailable("Supply launch settings for this profile before launching.")
            })?;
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
        let result = self.call(OperationPayload::DiagnosticsCollect(EmptyRequest {}))?;
        let bytes = serde_json::to_vec_pretty(&result).map_err(|_| {
            error(
                ErrorCode::InvalidConfiguration,
                "Cannot encode daemon diagnostics.",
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
}

fn unavailable(message: &str) -> CoreError {
    error(ErrorCode::UnsupportedCapability, message)
}
