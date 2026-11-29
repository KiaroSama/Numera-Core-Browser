use crate::{
    automation_broker::AutomationBroker,
    error,
    ipc::PrincipalRole,
    journal::{self, Journal, OperationRecord, ProfileRecord, SessionRecord},
    journal_error,
    operations::OperationService,
    reconcile::{self, SessionService},
};
use core_contracts::{
    CoreError, LaunchPlan, LaunchSnapshot, OperationAccepted, OperationPayload, RequestEnvelope,
    SessionView, negotiate,
};
use core_domain::{
    BuildPolicy, ConfigDigest, EngineFamily, ErrorCode, OperationId, OperationState, PackageDigest,
    RequestId, SecretRef, SessionId, SessionLifecycle,
};
use core_profiles::{
    ProfileLockRecord, acquire_profile_lock, canonicalize_profile_dir, generate_lease_nonce,
    paths_overlap,
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    process::Child,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub profile_root: PathBuf,
    pub engine_host_bin: PathBuf,
    pub test_worker: bool,
    pub chromium_bin: Option<PathBuf>,
    pub chromium_digest: Option<PackageDigest>,
    pub grants: BTreeMap<String, (PathBuf, PathBuf)>,
}

#[derive(Debug)]
pub struct DaemonService {
    journal: Arc<Journal>,
    pub(crate) config: DaemonConfig,
    pub operations: OperationService,
    pub sessions: SessionService,
    pub(crate) workers: Mutex<BTreeMap<String, Child>>,
    changes: Mutex<()>,
    broker: AutomationBroker,
}

impl DaemonService {
    pub fn new(journal: Journal, config: DaemonConfig) -> Self {
        let journal = Arc::new(journal);
        Self {
            operations: OperationService::new(journal.clone()),
            sessions: SessionService::new(journal.clone()),
            journal,
            config,
            workers: Mutex::default(),
            changes: Mutex::default(),
            broker: AutomationBroker::default(),
        }
    }

    pub fn dispatch(&self, principal: &str, request: RequestEnvelope) -> Result<Value, CoreError> {
        self.dispatch_with_role(principal, PrincipalRole::Admin, request)
    }

    pub fn dispatch_with_role(
        &self,
        principal: &str,
        role: PrincipalRole,
        request: RequestEnvelope,
    ) -> Result<Value, CoreError> {
        use OperationPayload as P;
        match request.payload {
            P::EnginesInstall(_)
            | P::EnginesRemove(_)
            | P::UpdatesApply(_)
            | P::UpdatesRollback(_)
            | P::UpdatesPolicySet(_)
                if role != PrincipalRole::Admin =>
            {
                Err(error(
                    ErrorCode::AuthorizationDenied,
                    "Principal is not authorized to modify engine packages or update policy.",
                ))
            }
            P::AutomationAttach(req) => {
                let _guard = self.changes.lock().map_err(|_| journal_error())?;
                let session = self.owned_session(principal, &req.session_id)?;
                self.sessions.reconcile(&session.id)?;
                value(self.broker.attach_session(
                    principal,
                    &session,
                    &req,
                    self.config.test_worker,
                )?)
            }
            P::Hello(hello) => value(negotiate(&hello)?),
            P::CapabilitiesGet(query) => Ok(
                json!({"engine_family":query.engine_family,"package_digest":query.package_digest,"host_platform":query.host_platform,"device_mode":query.device_mode,"transport":query.transport,"features":[]}),
            ),
            P::EnginesList(_) => Ok(json!(
                self.config.chromium_digest.iter().collect::<Vec<_>>()
            )),
            P::ProfileRegister(reg) => {
                let grant = reg.resource_grant.as_str();
                let (data, cache) = if let Some(paths) = self.config.grants.get(grant) {
                    paths.clone()
                } else if grant == reg.profile_id.as_str() {
                    let dir = self.config.profile_root.join(reg.profile_id.as_str());
                    (dir.join("data"), dir.join("cache"))
                } else {
                    return Err(error(
                        ErrorCode::AuthorizationDenied,
                        "Storage grant was not authorized.",
                    ));
                };
                let data = canonicalize_profile_dir(&data)?;
                let cache = canonicalize_profile_dir(&cache)?;
                if paths_overlap(&data, &cache) {
                    return Err(error(
                        ErrorCode::OwnershipConflict,
                        "Profile storage overlaps.",
                    ));
                }
                let record = ProfileRecord {
                    id: reg.profile_id,
                    engine: EngineFamily::Chromium,
                    data,
                    cache,
                    format: "chromium-v1".into(),
                    owner: principal.into(),
                };
                self.journal.register(&record)?;
                Ok(profile_view(&record))
            }
            P::ProfileInspect(reg) => Ok(profile_view(
                &self.journal.profile(&reg.profile_id, principal)?,
            )),
            P::LaunchPlan(snapshot) => value(self.plan(principal, &snapshot)?),
            P::SessionLaunch(launch) => self.launch(
                principal,
                &request.request_id,
                launch.snapshot,
                &launch.plan_digest,
            ),
            P::SessionGet(req) | P::SessionDetach(req) => value(reconcile::view(
                &self.owned_session(principal, &req.session_id)?,
            )),
            P::SessionAttach(req) => {
                if req.mode != "observe" {
                    return Err(error(
                        ErrorCode::UnsupportedCapability,
                        "Only observation attachments are supported.",
                    ));
                }
                value(reconcile::view(
                    &self.owned_session(principal, &req.session_id)?,
                ))
            }
            P::SessionList(filter) => value(
                self.journal
                    .sessions(Some(principal))?
                    .iter()
                    .filter(|s| filter.profile_id.as_ref().is_none_or(|id| id == &s.profile))
                    .map(reconcile::view)
                    .collect::<Vec<SessionView>>(),
            ),
            P::SessionStop(req) => {
                let grace_ms = match req.stop_policy.as_str() {
                    "graceful" => 5_000,
                    "force" => 250,
                    _ => {
                        return Err(error(
                            ErrorCode::InvalidConfiguration,
                            "Invalid session stop policy.",
                        ));
                    }
                };
                self.stop(principal, &request.request_id, &req.session_id, grace_ms)
            }
            P::OperationGet(req) => value(self.operations.get(principal, &req.operation_id)?),
            P::OperationCancel(req) => value(self.operations.cancel(principal, &req.operation_id)?),
            P::EventsSubscribe(req) => value(self.journal.events_after(
                principal,
                &req.stream_id,
                req.after_sequence,
            )?),
            P::ThemeSet(req) => {
                if let Some(id) = &req.profile_id {
                    self.journal.profile(id, principal)?;
                }
                let target = req
                    .profile_id
                    .as_ref()
                    .map(core_domain::ProfileId::as_str)
                    .unwrap_or_default();
                self.journal.set_theme(principal, target, &req.theme)?;
                value(req.theme)
            }
            _ => Err(error(
                ErrorCode::UnsupportedCapability,
                "This operation is unavailable in this daemon.",
            )),
        }
    }

    pub fn broker_token_for_ref(
        &self,
        principal: &str,
        session_id: &SessionId,
        secret_ref: &SecretRef,
    ) -> Option<String> {
        let session = self.owned_session(principal, session_id).ok()?;
        if session.lifecycle != SessionLifecycle::Running {
            return None;
        }
        self.broker.token_for_ref(principal, session_id, secret_ref)
    }

    fn owned_session(&self, principal: &str, id: &SessionId) -> Result<SessionRecord, CoreError> {
        let session = self.journal.session(id)?;
        self.journal.profile(&session.profile, principal)?;
        Ok(session)
    }

    fn plan(&self, principal: &str, snapshot: &LaunchSnapshot) -> Result<LaunchPlan, CoreError> {
        let profile = self.journal.profile(&snapshot.profile_id, principal)?;
        if snapshot.engine != profile.engine {
            return Err(error(
                ErrorCode::IncompatibleEngine,
                "The engine does not match the profile.",
            ));
        }
        if [&profile.data, &profile.cache].into_iter().any(|stored| {
            !stored
                .canonicalize()
                .is_ok_and(|current| &current == stored && current.is_dir())
        }) {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "Registered storage identity has changed.",
            ));
        }
        if snapshot.resource_grant.as_str() != profile.id.as_str()
            && !self
                .config
                .grants
                .get(snapshot.resource_grant.as_str())
                .is_some_and(|(d, c)| {
                    d.canonicalize().is_ok_and(|p| p == profile.data)
                        && c.canonicalize().is_ok_and(|p| p == profile.cache)
                })
        {
            return Err(error(
                ErrorCode::AuthorizationDenied,
                "Storage grant does not match the registered profile.",
            ));
        }
        if !matches!(
            snapshot.network_policy,
            core_contracts::NetworkPolicy::Direct
        ) || !snapshot.required_capabilities.is_empty()
            || !snapshot.extension_refs.is_empty()
            || !snapshot.startup_urls.is_empty()
        {
            return Err(error(
                ErrorCode::UnsupportedCapability,
                "The requested launch settings cannot be applied.",
            ));
        }
        let package = self.config.chromium_digest.as_ref().ok_or_else(|| {
            error(
                ErrorCode::MissingPackage,
                "No Chromium package is configured.",
            )
        })?;
        if snapshot.build_policy == BuildPolicy::PinnedDigest
            && snapshot.package_digest.as_ref() != Some(package)
        {
            return Err(error(
                ErrorCode::MissingPackage,
                "The pinned package is unavailable.",
            ));
        }
        let plan_digest = ConfigDigest::parse(format!(
            "sha256:{}",
            hex::encode(Sha256::digest(journal::encode(&(
                snapshot,
                package,
                &profile.data,
                &profile.cache
            ))?))
        ))
        .map_err(|_| journal_error())?;
        let host_preset = if cfg!(windows) {
            core_domain::DesktopOsProfile::Windows
        } else {
            core_domain::DesktopOsProfile::Linux
        };
        let identity = &snapshot.identity;
        let requested_identity = identity
            .desktop_os_profile
            .is_some_and(|p| p != host_preset)
            || identity.language.is_some()
            || identity.timezone.is_some()
            || identity.screen.is_some()
            || identity.viewport.is_some()
            || identity.device_pixel_ratio.is_some()
            || identity.touch.is_some()
            || identity.pointer.is_some()
            || identity.hover.is_some()
            || identity.orientation.is_some()
            || snapshot.website_appearance != core_domain::WebsiteAppearance::FollowProfileDefault;
        if snapshot.device_mode != core_domain::DeviceMode::Desktop
            || (identity.strict && requested_identity)
        {
            return Err(error(
                ErrorCode::UnsupportedCapability,
                "The requested identity settings cannot be applied.",
            ));
        }
        let unsupported = if requested_identity {
            vec!["website-facing identity overrides".into()]
        } else {
            Vec::new()
        };
        Ok(LaunchPlan {
            package_digest: package.clone(),
            effective_config: core_domain::EffectiveConfig {
                engine_family: profile.engine,
                package_digest: package.clone(),
                config_digest: plan_digest.clone(),
                device_mode: snapshot.device_mode,
                desktop_os_profile: host_preset,
                seed_derivation_revision: 0,
                native_profile_format: profile.format,
                fields: BTreeMap::new(),
                unsupported_requests: unsupported.clone(),
            },
            supported_settings: vec!["direct networking".into()],
            unsupported_settings: unsupported,
            warnings: Vec::new(),
            preparation_requirements: Vec::new(),
            plan_digest,
        })
    }

    fn launch(
        &self,
        principal: &str,
        request: &RequestId,
        snapshot: LaunchSnapshot,
        digest: &ConfigDigest,
    ) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        if let Some(op) = self
            .operations
            .replay(principal, "session.launch", request)?
        {
            return accepted(&op);
        }
        let plan = self.plan(principal, &snapshot)?;
        if &plan.plan_digest != digest {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "The launch plan digest no longer matches.",
            ));
        }
        let profile = self.journal.profile(&snapshot.profile_id, principal)?;
        let mut session = SessionRecord {
            id: id()?,
            profile: profile.id.clone(),
            launch: snapshot.launch_id,
            engine: profile.engine,
            package: self
                .config
                .chromium_digest
                .clone()
                .ok_or_else(journal_error)?,
            lifecycle: SessionLifecycle::Admitted,
            lifetime: snapshot.lifetime_policy,
            pid: None,
            nonce: generate_lease_nonce(),
            endpoint: String::new(),
            config: value(plan.effective_config)?,
        };
        let op = OperationRecord {
            id: id()?,
            session: session.id.clone(),
            state: OperationState::Accepted,
            result: None,
            failure: None,
        };
        let (op, started) = self.operations.submit(&profile, &session, &op, request)?;
        if !started {
            return accepted(&op);
        }
        let lease = ProfileLockRecord {
            pid: 0,
            session_id: session.id.clone(),
            launch_id: session.launch.clone(),
            lease_nonce: session.nonce.clone(),
            control_endpoint: String::new(),
        };
        if let Err(failure) = acquire_profile_lock(&profile.data, &lease) {
            session.lifecycle = SessionLifecycle::RecoveryRequired;
            self.journal.update_session(&session, false)?;
            self.operations
                .transition(&op.id, OperationState::Failed, Some(&failure))?;
            return Err(failure);
        }
        self.operations
            .transition(&op.id, OperationState::Running, None)?;
        session.lifecycle = SessionLifecycle::Starting;
        self.journal.update_session(&session, false)?;
        match self.spawn(&profile, &mut session) {
            Ok(child) => {
                self.workers
                    .lock()
                    .map_err(|_| journal_error())?
                    .insert(session.id.as_str().into(), child);
                session.lifecycle = SessionLifecycle::Running;
                self.journal.update_worker(&session)?;
                self.operations
                    .transition(&op.id, OperationState::Succeeded, None)?;
                accepted(&op)
            }
            Err(failure) => {
                let clean = failure.code == ErrorCode::LaunchFailed
                    && reconcile::clear_reservation(&profile.data, &session.nonce).is_ok();
                session.lifecycle = if clean {
                    SessionLifecycle::Failed
                } else {
                    SessionLifecycle::RecoveryRequired
                };
                self.journal.update_session(&session, clean)?;
                self.operations.transition(
                    &op.id,
                    if clean {
                        OperationState::Failed
                    } else {
                        OperationState::OutcomeUnknown
                    },
                    Some(&failure),
                )?;
                Err(failure)
            }
        }
    }

    fn stop(
        &self,
        principal: &str,
        request: &RequestId,
        id: &SessionId,
        grace_ms: u32,
    ) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        if let Some(op) = self.operations.replay(principal, "session.stop", request)? {
            return accepted(&op);
        }
        let mut session = self.owned_session(principal, id)?;
        self.sessions.reconcile(id)?;
        if session.lifecycle != SessionLifecycle::Running {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "The session is not running.",
            ));
        }
        let op = OperationRecord {
            id: id_value()?,
            session: id.clone(),
            state: OperationState::Accepted,
            result: None,
            failure: None,
        };
        let (op, started) = self
            .operations
            .submit_stop(principal, &session, &op, request)?;
        if !started {
            return accepted(&op);
        }
        self.operations
            .transition(&op.id, OperationState::Running, None)?;
        session.lifecycle = SessionLifecycle::Stopping;
        self.journal.update_session(&session, false)?;
        let data = self.journal.profile(&session.profile, principal)?.data;
        self.broker.revoke(id)?;
        let outcome = self.stop_worker(&session, &data, grace_ms);
        session.lifecycle = if outcome.is_ok() {
            SessionLifecycle::Stopped
        } else {
            SessionLifecycle::RecoveryRequired
        };
        self.journal.update_session(&session, outcome.is_ok())?;
        self.operations.transition(
            &op.id,
            if outcome.is_ok() {
                OperationState::Succeeded
            } else {
                OperationState::OutcomeUnknown
            },
            outcome.as_ref().err(),
        )?;
        outcome?;
        accepted(&op)
    }
}

fn id<T: std::str::FromStr>() -> Result<T, CoreError> {
    Uuid::new_v4()
        .to_string()
        .parse()
        .map_err(|_| journal_error())
}
fn id_value() -> Result<OperationId, CoreError> {
    id()
}
fn value<T: Serialize>(item: T) -> Result<Value, CoreError> {
    serde_json::to_value(item).map_err(|_| journal_error())
}
fn accepted(op: &OperationRecord) -> Result<Value, CoreError> {
    value(OperationAccepted {
        operation_id: op.id.clone(),
        state: op.state,
    })
}
fn profile_view(profile: &ProfileRecord) -> Value {
    json!({"profile_id":profile.id,"engine_family":profile.engine,"native_profile_format":profile.format})
}
