use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use core_contracts::{
    CachePurgeRequest, CapabilityQuery, CoreError, LaunchSnapshot, NetworkPolicy, PackageRequest,
    ProfileSnapshotRequest, UpdatePolicyRequest, UpdateSelection,
};
use core_domain::{
    DeviceMode, EngineFamily, ErrorCode, HostPlatform, PackageDigest, SessionId, SessionLifecycle,
};
use core_engine_host::bootstrap::{BootstrapProxy, WorkerBootstrap};
use core_network::{CredentialStore, UnencryptedAuthPolicy};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{error, journal::UpdatePolicyRecord, journal_error, now, service::DaemonService};

const ENGINES: [EngineFamily; 2] = [EngineFamily::Chromium, EngineFamily::Firefox];

impl DaemonService {
    fn configured_digest(&self, engine: EngineFamily) -> Option<&PackageDigest> {
        match engine {
            EngineFamily::Chromium => self.config.chromium_digest.as_ref(),
            EngineFamily::Firefox => self.firefox_digest.as_ref(),
        }
    }

    pub(crate) fn engine_bin(&self, engine: EngineFamily) -> Option<&Path> {
        match engine {
            EngineFamily::Chromium => self.config.chromium_bin.as_deref(),
            EngineFamily::Firefox => self.firefox_bin.as_deref(),
        }
    }

    fn engine_policy(&self, engine: EngineFamily) -> Result<UpdatePolicyRecord, CoreError> {
        if let Some(record) = self.journal.stored_update_policy(engine)? {
            return Ok(record);
        }
        let mut policy = self.journal.update_policy(engine)?;
        policy.active_digest = self.configured_digest(engine).cloned();
        Ok(policy)
    }

    pub(crate) fn active_engine_digest(
        &self,
        engine: EngineFamily,
    ) -> Result<Option<PackageDigest>, CoreError> {
        Ok(self.engine_policy(engine)?.active_digest)
    }

    pub(crate) fn handle_engines_list(&self) -> Result<Value, CoreError> {
        let digests = ENGINES.map(|engine| self.active_engine_digest(engine));
        Ok(json!(
            digests
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        ))
    }

    pub(crate) fn handle_capabilities_get(
        &self,
        query: CapabilityQuery,
    ) -> Result<Value, CoreError> {
        let [chromium, firefox] = ENGINES.map(|engine| {
            Ok::<_, CoreError>(self.active_engine_digest(engine)?.is_some_and(|digest| {
                self.configured_digest(engine) == Some(&digest)
                    && (self.config.test_worker
                        || self.engine_bin(engine).is_some_and(Path::is_file))
            }))
        });
        let (chromium, firefox) = (chromium?, firefox?);
        let active = self.active_engine_digest(query.engine_family)?;
        let supported = match query.engine_family {
            EngineFamily::Chromium => chromium,
            EngineFamily::Firefox => firefox,
        } && HostPlatform::current() == Some(query.host_platform)
            && query
                .package_digest
                .as_ref()
                .is_none_or(|digest| Some(digest) == active.as_ref());
        let features: Vec<_> = [
            ("chromium_configured", chromium),
            ("firefox_configured", firefox),
            ("worker_proxy_relay", supported),
            ("mobile_android_simulation", supported),
            ("mobile_ios_testing_only_simulation", supported),
            ("startup_urls", supported),
            ("ink_violet_theme", true),
            ("tuf_update_policies", true),
            (
                "automation_cdp",
                supported
                    && query.engine_family == EngineFamily::Chromium
                    && self.config.test_worker,
            ),
            ("automation_webdriver_bidi", false),
        ]
        .into_iter()
        .map(|(name, supported)| json!({"name": name, "supported": supported}))
        .collect();
        Ok(
            json!({"engine_family":query.engine_family,"package_digest":query.package_digest,
            "host_platform":query.host_platform,"device_mode":query.device_mode,"transport":query.transport,
            "features":features,"supported":supported}),
        )
    }

    fn package_engine(&self, digest: &PackageDigest) -> Result<EngineFamily, CoreError> {
        let mut matches = ENGINES
            .into_iter()
            .filter(|engine| self.configured_digest(*engine) == Some(digest));
        let engine = matches.next().ok_or_else(missing_package)?;
        if matches.next().is_some() {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "The package digest matches more than one engine.",
            ));
        }
        Ok(engine)
    }

    pub(crate) fn require_package(
        &self,
        engine: EngineFamily,
        digest: &PackageDigest,
    ) -> Result<(), CoreError> {
        if self.configured_digest(engine) != Some(digest)
            || !(self.config.test_worker || self.engine_bin(engine).is_some_and(Path::is_file))
        {
            return Err(missing_package());
        }
        Ok(())
    }

    pub(crate) fn handle_engines_verify(&self, req: PackageRequest) -> Result<Value, CoreError> {
        let engine = self.package_engine(&req.package_digest)?;
        self.require_package(engine, &req.package_digest)?;
        Ok(package_status(
            engine,
            &req.package_digest,
            self.engine_bin(engine).is_some_and(Path::is_file),
        ))
    }

    pub(crate) fn handle_engines_install(&self, req: PackageRequest) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let engine = self.package_engine(&req.package_digest)?;
        self.apply_digest(engine, &req.package_digest, "engines.install")?;
        Ok(package_status(
            engine,
            &req.package_digest,
            self.engine_bin(engine).is_some_and(Path::is_file),
        ))
    }

    pub(crate) fn handle_engines_remove(&self, req: PackageRequest) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let engine = self.package_engine(&req.package_digest)?;
        self.ensure_engine_idle(engine)?;
        let mut record = self.engine_policy(engine)?;
        if record.active_digest.as_ref() != Some(&req.package_digest) {
            return Err(missing_package());
        }
        record.active_digest = None;
        self.journal
            .save_update_policy(&record, Some("engines.remove"))?;
        Ok(json!({"engine_family":engine,"package_digest":req.package_digest,"removed":true}))
    }

    pub(crate) fn handle_profile_snapshot(
        &self,
        principal: &str,
        req: ProfileSnapshotRequest,
    ) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        if req.consistency_policy != "stopped_only" {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Only the stopped_only snapshot policy is supported.",
            ));
        }
        let profile = self.journal.profile(&req.profile_id, principal)?;
        if self
            .journal
            .sessions(Some(principal))?
            .iter()
            .any(|session| session.profile == profile.id && holds_lease(session.lifecycle))
            || core_profiles::read_profile_lock(&profile.data)?.is_some()
        {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "The profile still has a session lease.",
            ));
        }
        for root in [&profile.data, &profile.cache] {
            if !root.canonicalize().is_ok_and(|actual| actual == *root) {
                return Err(snapshot_error());
            }
        }
        let mut hashes = BTreeMap::new();
        for name in [
            "compatibility.ini",
            "times.json",
            "First Run",
            "Last Version",
        ] {
            if let Some(digest) = metadata_digest(&profile.data.join(name))? {
                hashes.insert(name, digest);
            }
        }
        let snapshot_id = uuid::Uuid::new_v4().to_string();
        let dir = profile.cache.join("snapshots");
        ensure_snapshot_dir(&dir, &profile.cache)?;
        let path = dir.join(format!("{snapshot_id}.json"));
        let temp = dir.join(format!(".{snapshot_id}.tmp"));
        let result = json!({"snapshot_id":snapshot_id,"profile_id":profile.id,"engine_family":profile.engine,
            "created_at_utc":now(),"metadata_sha256":hashes});
        let encoded = serde_json::to_vec_pretty(&result).map_err(|_| snapshot_error())?;
        let mut file = File::create_new(&temp).map_err(|_| snapshot_error())?;
        let write = file.write_all(&encoded).and_then(|()| file.sync_all());
        drop(file);
        if write.and_then(|()| fs::rename(&temp, &path)).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(snapshot_error());
        }
        if let Err(error) =
            self.journal
                .record_profile_snapshot(&profile.id, principal, &snapshot_id, &path)
        {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        Ok(result)
    }

    pub(crate) fn handle_updates_check(&self, req: UpdateSelection) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let mut record = self.engine_policy(req.engine_family)?;
        record.last_checked_utc = Some(now());
        self.journal.upsert_update_policy(&record)?;
        Ok(
            json!({"engine_family":record.engine_family,"automatic_updates":record.automatic_updates,
            "active_digest":record.active_digest,"previous_digest":record.previous_digest,"last_checked_utc":record.last_checked_utc,
            "candidate_digest":req.package_digest,"update_available":false}),
        )
    }

    pub(crate) fn handle_updates_apply(&self, req: UpdateSelection) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let digest = req.package_digest.ok_or_else(|| {
            error(
                ErrorCode::UpdateBlocked,
                "No verified candidate package digest was supplied to apply.",
            )
        })?;
        self.apply_digest(req.engine_family, &digest, "updates.apply")
    }

    fn apply_digest(
        &self,
        engine: EngineFamily,
        digest: &PackageDigest,
        event: &str,
    ) -> Result<Value, CoreError> {
        self.require_package(engine, digest)?;
        let mut record = self.engine_policy(engine)?;
        if record.active_digest.as_ref() != Some(digest) {
            record.previous_digest = record.active_digest.replace(digest.clone());
        }
        self.journal.save_update_policy(&record, Some(event))?;
        serde_json::to_value(record).map_err(|_| journal_error())
    }

    pub(crate) fn handle_updates_rollback(&self, req: UpdateSelection) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        self.ensure_engine_idle(req.engine_family)?;
        let mut record = self.engine_policy(req.engine_family)?;
        let previous = record.previous_digest.take().ok_or_else(|| {
            error(
                ErrorCode::UpdateBlocked,
                "No prior package digest is recorded for rollback.",
            )
        })?;
        if req
            .package_digest
            .as_ref()
            .is_some_and(|requested| requested != &previous)
        {
            return Err(error(
                ErrorCode::UpdateBlocked,
                "The requested digest is not the recorded rollback target.",
            ));
        }
        self.require_package(req.engine_family, &previous)?;
        record.active_digest = Some(previous);
        self.journal
            .save_update_policy(&record, Some("updates.rollback"))?;
        serde_json::to_value(record).map_err(|_| journal_error())
    }

    pub(crate) fn handle_updates_policy_set(
        &self,
        req: UpdatePolicyRequest,
    ) -> Result<Value, CoreError> {
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let mut record = self.engine_policy(req.engine_family)?;
        record.automatic_updates = req.automatic_updates;
        self.journal.upsert_update_policy(&record)?;
        serde_json::to_value(record).map_err(|_| journal_error())
    }

    fn ensure_engine_idle(&self, engine: EngineFamily) -> Result<(), CoreError> {
        if self
            .journal
            .sessions(None)?
            .iter()
            .any(|session| session.engine == engine && holds_lease(session.lifecycle))
        {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "The engine still has active or unresolved session leases.",
            ));
        }
        Ok(())
    }

    pub(crate) fn handle_diagnostics_collect(&self, principal: &str) -> Result<Value, CoreError> {
        let profiles: Vec<_> = self
            .journal
            .profiles(Some(principal))?
            .into_iter()
            .map(|p| json!({"profile_id":p.id,"engine_family":p.engine,"format":p.format}))
            .collect();
        let sessions = self.journal.sessions(Some(principal))?;
        let active = sessions
            .iter()
            .filter(|session| holds_lease(session.lifecycle))
            .count();
        let mut lifecycle_counts = BTreeMap::new();
        for session in &sessions {
            *lifecycle_counts
                .entry(crate::journal::tag(&session.lifecycle)?)
                .or_insert(0u64) += 1;
        }
        let update_policies = ENGINES
            .into_iter()
            .map(|engine| self.engine_policy(engine))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(
            json!({"version":env!("CARGO_PKG_VERSION"),"daemon_version":env!("CARGO_PKG_VERSION"),"host_platform":HostPlatform::current(),
            "engines":{"chromium_digest":self.config.chromium_digest,"firefox_digest":self.firefox_digest},
            "profiles":profiles,"active_sessions":active,"total_sessions":sessions.len(),"sessions_by_lifecycle":lifecycle_counts,
            "update_policies":update_policies,"recent_event_count":self.journal.recent_event_count(principal)?}),
        )
    }

    fn updater_state_dir(&self) -> std::path::PathBuf {
        self.config.profile_root.join(".numera-state")
    }

    pub(crate) fn handle_cache_inspect(&self) -> Result<Value, CoreError> {
        let state_dir = self.updater_state_dir();
        let active_store = core_updater::ActiveStore::new(&state_dir);
        let report = core_updater::inspect_cache(&state_dir, &active_store, &self.updater_leases)?;
        serde_json::to_value(report).map_err(|_| journal_error())
    }

    pub(crate) fn handle_cache_purge(
        &self,
        role: crate::ipc::PrincipalRole,
        req: CachePurgeRequest,
    ) -> Result<Value, CoreError> {
        if !req.dry_run && role != crate::ipc::PrincipalRole::Admin {
            return Err(error(
                ErrorCode::AuthorizationDenied,
                "Principal is not authorized to purge daemon cache state.",
            ));
        }
        let _guard = self.changes.lock().map_err(|_| journal_error())?;
        let state_dir = self.updater_state_dir();
        let active_store = core_updater::ActiveStore::new(&state_dir);
        let report =
            core_updater::purge_cache(&state_dir, &active_store, &self.updater_leases, &req)?;
        serde_json::to_value(report).map_err(|_| journal_error())
    }

    pub(crate) fn build_worker_bootstrap(
        &self,
        principal: &str,
        session: &SessionId,
        snapshot: &LaunchSnapshot,
        identity: &core_identity::EffectiveIdentity,
        device: Option<&core_identity::EffectiveDevice>,
    ) -> Result<WorkerBootstrap, CoreError> {
        let mut bootstrap = WorkerBootstrap {
            engine_family: snapshot.engine,
            startup_urls: snapshot.startup_urls.clone(),
            chromium_extra_args: Vec::new(),
            firefox_prefs: BTreeMap::new(),
            firefox_env: BTreeMap::new(),
            chromium_env: BTreeMap::new(),
            proxy: None,
        };
        match snapshot.engine {
            EngineFamily::Chromium => {
                let policy = engine_chromium::build_chromium_identity_policy(identity)?;
                bootstrap.chromium_extra_args = policy.cli_args;
                bootstrap.chromium_env = policy.env_overrides;
                if let Some(device) = device {
                    let policy = engine_chromium::build_chromium_mobile_policy(device)?;
                    bootstrap.chromium_extra_args.retain(|arg| {
                        !arg.starts_with("--window-size=")
                            && !arg.starts_with("--force-device-scale-factor=")
                            && !(arg.starts_with("--numera-max-touch-points=")
                                && policy
                                    .args
                                    .iter()
                                    .any(|new| new.starts_with("--numera-max-touch-points=")))
                    });
                    bootstrap.chromium_extra_args.extend(policy.args);
                }
            }
            EngineFamily::Firefox => {
                let policy = engine_firefox::build_firefox_identity_prefs(identity)?;
                bootstrap.firefox_prefs = policy.prefs;
                bootstrap.firefox_env = policy.env_overrides;
                if let Some(device) = device {
                    bootstrap
                        .firefox_prefs
                        .extend(engine_firefox::build_firefox_mobile_policy(device)?.prefs);
                }
            }
        }
        if let NetworkPolicy::RequiredProxy(spec) = &snapshot.network_policy {
            core_network::validate_proxy_spec(spec, UnencryptedAuthPolicy::Reject)?;
            let credential = spec.secret_ref.as_ref().map(|secret| self.proxy_credentials.resolve(principal, session, secret)
                .map_err(|_| error(ErrorCode::ProxyFailed, "Required proxy credentials could not be resolved for this session."))).transpose()?;
            bootstrap.proxy = Some(BootstrapProxy {
                spec: spec.clone(),
                username: credential.as_ref().map(|item| item.username().to_owned()),
                password: credential.as_ref().map(|item| item.password().to_owned()),
            });
        }
        Ok(bootstrap)
    }
}

pub(crate) fn resolve_mobile_device(
    snapshot: &LaunchSnapshot,
    fields: &BTreeMap<String, core_domain::EffectiveFieldValue>,
) -> Result<Option<core_identity::EffectiveDevice>, CoreError> {
    use core_identity::{
        DeviceOrientation, DevicePresetId, DeviceStrictness, EngineBuild, builtin_catalog,
        resolve_device_with_overrides,
    };
    if snapshot.device_mode == DeviceMode::Desktop {
        return Ok(None);
    }
    let preset = fields.get("device_preset_id").ok_or_else(journal_error)?;
    let host = HostPlatform::current().unwrap_or(HostPlatform::LinuxX8664);
    let version = match snapshot.engine {
        EngineFamily::Chromium if cfg!(windows) => "159.0.8154.34",
        EngineFamily::Chromium => "158.0.8127.88",
        EngineFamily::Firefox => "161.0",
    };
    let build = EngineBuild {
        engine_family: snapshot.engine,
        engine_version: version.into(),
        host_platform: host,
    };
    let strict = if snapshot.identity.strict {
        DeviceStrictness::Strict
    } else {
        DeviceStrictness::TestingOnly
    };
    let orientation = fields.get("device_orientation").ok_or_else(journal_error)?;
    let mut device = resolve_device_with_overrides(
        &builtin_catalog()?,
        &DevicePresetId::parse(preset.value.as_str())?,
        &build,
        strict,
        Some(DeviceOrientation::parse_str(&orientation.value)?),
        None,
    )?;
    // Planning already checked pointer and hover coherence; preserve its resolved touch-point count.
    device.interaction.max_touch_points = fields
        .get("device_max_touch_points")
        .and_then(|field| field.value.parse().ok())
        .ok_or_else(journal_error)?;
    Ok(Some(device))
}

pub(crate) fn validate_startup_urls(urls: &[String]) -> Result<(), CoreError> {
    if urls.len() > 16
        || urls.iter().any(|url| {
            url.len() > 2048
                || url.starts_with('-')
                || url.contains(|c: char| c.is_whitespace() || c.is_control())
                || (url != "about:blank"
                    && !url
                        .strip_prefix("http://")
                        .or_else(|| url.strip_prefix("https://"))
                        .is_some_and(|tail| !tail.is_empty()))
        })
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Startup URLs must be HTTP(S) or about:blank without whitespace or control characters.",
        ));
    }
    Ok(())
}

fn holds_lease(lifecycle: SessionLifecycle) -> bool {
    !matches!(
        lifecycle,
        SessionLifecycle::Failed | SessionLifecycle::Stopped
    )
}

fn missing_package() -> CoreError {
    error(
        ErrorCode::MissingPackage,
        "No configured executable matches the selected engine package digest.",
    )
}

fn package_status(engine: EngineFamily, digest: &PackageDigest, executable_present: bool) -> Value {
    json!({"engine_family":engine,"package_digest":digest,"verified":executable_present,"executable_present":executable_present})
}

fn snapshot_error() -> CoreError {
    error(
        ErrorCode::UpdateBlocked,
        "Could not write or verify the profile metadata snapshot.",
    )
}

fn ensure_snapshot_dir(dir: &Path, cache: &Path) -> Result<(), CoreError> {
    match fs::create_dir(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(snapshot_error()),
    }
    if !fs::symlink_metadata(dir)
        .is_ok_and(|entry| entry.is_dir() && !entry.file_type().is_symlink())
        || !dir
            .canonicalize()
            .is_ok_and(|actual| actual == cache.join("snapshots"))
    {
        return Err(snapshot_error());
    }
    Ok(())
}

fn metadata_digest(path: &Path) -> Result<Option<String>, CoreError> {
    const LIMIT: u64 = 1024 * 1024;
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= LIMIT => {}
        Ok(_) => return Err(snapshot_error()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(snapshot_error()),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| snapshot_error())?;
    if bytes.len() as u64 > LIMIT {
        return Err(snapshot_error());
    }
    Ok(Some(hex::encode(Sha256::digest(bytes))))
}
