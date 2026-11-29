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
    BuildPolicy, ConfigDigest, EngineFamily, ErrorCode, OperationState, PackageDigest, RequestId,
    SecretRef, SessionId, SessionLifecycle,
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

    pub fn session_effective_config(
        &self,
        principal: &str,
        id: &SessionId,
    ) -> Result<core_domain::EffectiveConfig, CoreError> {
        let session = self.owned_session(principal, id)?;
        serde_json::from_value(session.config).map_err(|_| journal_error())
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
        if !snapshot.extension_refs.is_empty() || !snapshot.startup_urls.is_empty() {
            return Err(error(
                ErrorCode::UnsupportedCapability,
                "The requested launch settings cannot be applied.",
            ));
        }
        let mut warnings =
            vec!["Resolved identity is planned; engine application has not been verified.".into()];
        let mut network = BTreeMap::new();
        let mut field = |key: &str, value, origin| {
            network.insert(
                key.into(),
                core_domain::EffectiveFieldValue {
                    value,
                    origin,
                    limitation: None,
                },
            );
        };
        use core_domain::{
            EffectiveFieldOrigin::{Configured, SeedDerived},
            ProxyDnsMode, ProxyScheme,
        };
        field(
            "network_transport_class",
            "browser_session_proxy".into(),
            SeedDerived,
        );
        let supported = match &snapshot.network_policy {
            core_contracts::NetworkPolicy::Direct => {
                field("network_policy", "direct".into(), Configured);
                "direct networking"
            }
            core_contracts::NetworkPolicy::RequiredProxy(spec) => {
                let validated = core_network::validate_proxy_spec(
                    spec,
                    core_network::UnencryptedAuthPolicy::Reject,
                )?;
                core_network::plan_dns(&validated)?;
                let scheme = match validated.scheme {
                    ProxyScheme::Http => "http",
                    ProxyScheme::Https => "https",
                    ProxyScheme::Socks5 => "socks5",
                    ProxyScheme::Socks5h => "socks5h",
                };
                let dns = match validated.dns_mode {
                    ProxyDnsMode::Remote => "remote",
                    ProxyDnsMode::Local => "local",
                };
                field("network_policy", "required_proxy".into(), Configured);
                field("proxy_scheme", scheme.into(), Configured);
                field(
                    "proxy_endpoint",
                    validated.host.authority(validated.port),
                    Configured,
                );
                field("proxy_dns_mode", dns.into(), Configured);
                field("network_excluded_transports", "webrtc_udp_unproxied,quic_udp_unproxied,sdk_http_separate,manager_scraper_http_separate".into(), SeedDerived);
                if !validated.limitations.is_empty() {
                    field(
                        "network_limitations",
                        validated.limitations.join("; "),
                        SeedDerived,
                    );
                }
                warnings.push("Required proxy policy validated; live Chromium relay enforcement awaits native browser launch.".into());
                "required_proxy_policy_validated"
            }
        };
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
        let mut identity_request = snapshot.identity.clone();
        if let Some((seed, revision)) = self.journal.profile_identity(&profile.id)? {
            identity_request.seed = seed;
            identity_request.schema_revision = revision.value();
        } else {
            identity_request.schema_revision = identity_request.schema_revision.max(1);
        }
        let effective_identity = core_identity::resolve_identity(
            &identity_request,
            &core_identity::EngineCapabilities::chromium_default(),
            &core_identity::HostFacts::for_current_host(),
            &snapshot.required_capabilities,
        )?;
        if snapshot.device_mode != core_domain::DeviceMode::Desktop
            || !snapshot.required_capabilities.is_empty()
        {
            return Err(error(
                ErrorCode::UnsupportedCapability,
                "The installed runtime does not verify the requested identity behavior.",
            ));
        }
        let plan_digest = ConfigDigest::parse(format!(
            "sha256:{}",
            hex::encode(Sha256::digest(journal::encode(&(
                snapshot,
                package,
                &profile.data,
                &profile.cache,
                &effective_identity,
            ))?))
        ))
        .map_err(|_| journal_error())?;
        let unsupported = if snapshot.website_appearance
            != core_domain::WebsiteAppearance::FollowProfileDefault
        {
            if identity_request.strict {
                return Err(error(
                    ErrorCode::UnsupportedCapability,
                    "The requested website appearance cannot be applied.",
                ));
            }
            vec!["website appearance override".into()]
        } else {
            Vec::new()
        };
        let mut fields = effective_identity_fields(&effective_identity)?;
        fields.extend(network);
        Ok(LaunchPlan {
            package_digest: package.clone(),
            effective_config: core_domain::EffectiveConfig {
                engine_family: profile.engine,
                package_digest: package.clone(),
                config_digest: plan_digest.clone(),
                device_mode: snapshot.device_mode,
                desktop_os_profile: effective_identity.desktop_os_profile,
                seed_derivation_revision: identity_request.schema_revision,
                native_profile_format: profile.format,
                fields,
                unsupported_requests: unsupported.clone(),
            },
            supported_settings: vec![supported.into()],
            unsupported_settings: unsupported,
            warnings,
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
        if matches!(
            &snapshot.network_policy,
            core_contracts::NetworkPolicy::RequiredProxy(_)
        ) {
            return Err(error(
                ErrorCode::UnsupportedCapability,
                "The required Chromium proxy relay is not attached.",
            ));
        }
        let profile = self.journal.profile(&snapshot.profile_id, principal)?;
        let (seed, revision) = self.journal.ensure_profile_identity(
            &profile.id,
            &snapshot.identity.seed,
            snapshot.identity.schema_revision,
        )?;
        let planned_digest = plan
            .effective_config
            .fields
            .get("profile_seed_digest")
            .map(|entry| entry.value.as_str());
        if planned_digest != Some(core_identity::seed_commitment(&seed).as_str())
            || plan.effective_config.seed_derivation_revision != revision.value()
        {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "The persisted identity changed after planning.",
            ));
        }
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
            id: self::id()?,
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
fn map_origin(source: core_identity::FieldProvenance) -> core_domain::EffectiveFieldOrigin {
    match source {
        core_identity::FieldProvenance::RealHost => core_domain::EffectiveFieldOrigin::RealHost,
        core_identity::FieldProvenance::Configured => core_domain::EffectiveFieldOrigin::Configured,
        core_identity::FieldProvenance::Derived => core_domain::EffectiveFieldOrigin::SeedDerived,
        core_identity::FieldProvenance::Unsupported => {
            core_domain::EffectiveFieldOrigin::Unsupported
        }
    }
}
fn effective_identity_fields(
    identity: &core_identity::EffectiveIdentity,
) -> Result<BTreeMap<String, core_domain::EffectiveFieldValue>, CoreError> {
    let origin_for = |key: &str| {
        identity
            .provenance
            .get(key)
            .copied()
            .map_or(core_domain::EffectiveFieldOrigin::SeedDerived, map_origin)
    };
    let mut fields = BTreeMap::new();
    let mut put =
        |key: &str, val: String, origin: core_domain::EffectiveFieldOrigin, limit: Option<&str>| {
            fields.insert(
                key.into(),
                core_domain::EffectiveFieldValue {
                    value: val,
                    origin,
                    limitation: limit.map(str::to_owned),
                },
            );
        };
    put(
        "profile_seed_digest",
        identity.profile_seed_digest.clone(),
        core_domain::EffectiveFieldOrigin::SeedDerived,
        None,
    );
    put(
        "language",
        identity.language.clone(),
        origin_for("language"),
        None,
    );
    put(
        "timezone",
        identity.timezone.clone(),
        origin_for("timezone"),
        None,
    );
    put(
        "user_agent",
        identity.user_agent.clone(),
        origin_for("user_agent"),
        None,
    );
    put(
        "screen_width",
        identity.geometry.screen_width.to_string(),
        origin_for("screen"),
        None,
    );
    put(
        "screen_height",
        identity.geometry.screen_height.to_string(),
        origin_for("screen"),
        None,
    );
    put(
        "viewport_width",
        identity.geometry.viewport_width.to_string(),
        origin_for("viewport"),
        None,
    );
    put(
        "viewport_height",
        identity.geometry.viewport_height.to_string(),
        origin_for("viewport"),
        None,
    );
    put(
        "device_pixel_ratio",
        identity.geometry.device_pixel_ratio.to_string(),
        origin_for("device_pixel_ratio"),
        None,
    );
    put(
        "hardware_concurrency",
        identity.hardware_concurrency.to_string(),
        origin_for("hardware_concurrency"),
        None,
    );
    put(
        "device_memory_gib",
        identity.device_memory_gib.to_string(),
        origin_for("device_memory_gib"),
        None,
    );
    put(
        "graphics_backend",
        serde_json::to_string(&identity.graphics.backend)
            .map_err(|_| journal_error())?
            .trim_matches('"')
            .to_owned(),
        origin_for("graphics_backend"),
        identity.graphics.fallback_reason.as_deref(),
    );
    put(
        "graphics_hardware_accelerated",
        identity.graphics.hardware_accelerated.to_string(),
        origin_for("graphics_backend"),
        identity.graphics.fallback_reason.as_deref(),
    );
    for (domain, digest) in &identity.derived_fingerprints {
        put(
            &format!("derived.{domain}"),
            digest.clone(),
            core_domain::EffectiveFieldOrigin::SeedDerived,
            Some("planned_not_verified_in_engine"),
        );
    }
    put(
        "effective_identity",
        serde_json::to_string(identity).map_err(|_| journal_error())?,
        core_domain::EffectiveFieldOrigin::SeedDerived,
        Some("planned_not_verified_in_engine"),
    );
    Ok(fields)
}
