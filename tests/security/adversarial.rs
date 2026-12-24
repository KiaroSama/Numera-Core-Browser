#![forbid(unsafe_code)]

use core_cli::{
    install::{
        InstallComponent, build_install_plan, execute_install, inspect_extension_provenance,
    },
    logging::{LogLevel, LogRecord, write_diagnostic},
};
use core_client::{CoreClient, CredentialRef, LocalEndpoint};
use core_contracts::{
    CoreError, ErrorEnvelope, LaunchPlan, LaunchSnapshot, MAX_FRAME_BYTES, PackageRequest,
    ProfileRegistration, SessionLaunchRequest, SessionView, SuccessEnvelope, decode_request_raw,
};
use core_daemon::{
    ipc::{Authentication, PrincipalRole, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::{
    ErrorCode, LaunchId, PackageDigest, ProfileId, RequestId, ResourceGrantRef, SessionId,
    SessionLifecycle,
};
use core_network::ProxyHost;
use core_profiles::{
    ProfileLockRecord, acquire_profile_lock, generate_lease_nonce, lock_file_path,
    read_profile_lock, release_profile_lock,
};
use core_updater::{
    ActivationOutcome, ActivationPolicy, CiProvenance, RoleKind, RoleThreshold, RootMetadata,
    SnapshotMetadata, TargetArtifact, TargetsMetadata, TimestampMetadata, TrustStore,
    UpdateComponent, UpdaterService, VerifiedCandidate, canonical_json_bytes,
    collect_unreferenced_packages, sign_canonical, verifying_key_record,
};
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn rejected<T>(result: Result<T, CoreError>, expected: ErrorCode) {
    assert_eq!(result.err().map(|error| error.code), Some(expected));
}

#[test]
fn malformed_and_oversized_ncb2_frames_rejected_without_panic() -> TestResult {
    let valid = json!({
        "namespace": "numera.core", "wire_major": 2, "schema_revision": 1,
        "request_id": RequestId::new_v4(), "deadline_ms": 1_000,
        "operation": "engines.list", "payload": {}
    });
    decode_request_raw(&serde_json::to_vec(&valid)?)?;
    let oversized = vec![b' '; MAX_FRAME_BYTES + 1];
    let nested = format!("{}null{}", "{\"fixture\":".repeat(160), "}".repeat(160));
    for bytes in [
        oversized.as_slice(),
        b"",
        b"{",
        b"{\"x\":\"\xe2\x82",
        b"{}\0",
        nested.as_bytes(),
    ] {
        rejected(decode_request_raw(bytes), ErrorCode::InvalidConfiguration);
    }
    for (key, value, code) in [
        ("unexpected", json!(true), ErrorCode::InvalidConfiguration),
        (
            "extensions",
            json!(["invalid container"]),
            ErrorCode::InvalidConfiguration,
        ),
        (
            "payload",
            json!({"unexpected": true}),
            ErrorCode::InvalidConfiguration,
        ),
        ("wire_major", json!(3), ErrorCode::ProtocolMismatch),
        (
            "namespace",
            json!("fixture.wrong"),
            ErrorCode::ProtocolMismatch,
        ),
    ] {
        let mut request = valid.clone();
        request[key] = value;
        rejected(decode_request_raw(&serde_json::to_vec(&request)?), code);
    }
    let mut extensible = valid;
    extensible["extensions"] = json!({"fixture.extension": true});
    decode_request_raw(&serde_json::to_vec(&extensible)?)?;
    Ok(())
}

struct DaemonGuard {
    daemon: Arc<DaemonService>,
    server: JoinHandle<std::io::Result<()>>,
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        self.server.abort();
        self.daemon.reap_test_workers();
    }
}

fn prefix_for(path: &std::path::Path) -> Vec<String> {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("Numera-Browser-core-cli"))
    {
        vec!["__engine-host".into()]
    } else {
        Vec::new()
    }
}

fn worker_bin() -> TestResult<(PathBuf, Vec<String>)> {
    if let Some(path) = std::env::var_os("NUMERA_CORE_MULTI_CALL_BIN")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    let cli_name = format!("Numera-Browser-core-cli{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = std::env::current_exe()?
        .ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join(&cli_name))
        .find(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    if let Some(path) = std::env::var_os("CARGO_BIN_EXE_numera-core-engine-host")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        let prefix = prefix_for(&path);
        return Ok((path, prefix));
    }
    Err("The Numera-Browser-core-cli multi-call binary is required for local IPC acceptance".into())
}

fn decode<T: DeserializeOwned>(reply: Result<SuccessEnvelope, ErrorEnvelope>) -> TestResult<T> {
    Ok(serde_json::from_value(
        reply.map_err(|failure| failure.error)?.result,
    )?)
}

#[tokio::test]
async fn hostile_local_ipc_rejects_unauthenticated_and_cross_principal_calls() -> TestResult {
    const OWNER: &str = "fixture-owner";
    let owner_key = "disposable-owner-fixture-".repeat(2);
    let other_key = "disposable-other-fixture-".repeat(2);
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let address = if cfg!(windows) {
        format!(r"\\.\pipe\numera-boundary-fixture-{}", Uuid::new_v4())
    } else {
        root.join("daemon.sock").to_string_lossy().into_owned()
    };
    let authentication = Authentication::with_principals(&[
        (OWNER, &owner_key, PrincipalRole::Admin),
        ("fixture-other", &other_key, PrincipalRole::SessionClient),
    ])?;
    let (engine_host_bin, engine_host_prefix_args) = worker_bin()?;
    let daemon = Arc::new(DaemonService::new(
        Journal::open(&root.join("journal.sqlite"))?,
        DaemonConfig {
            profile_root: root,
            engine_host_bin,
            engine_host_prefix_args,
            test_worker: true,
            chromium_bin: None,
            chromium_digest: Some(package_digest(b"ipc fixture")?),
            grants: Default::default(),
        },
    ));
    let endpoint = LocalEndpoint::new(address.clone());
    let service = Arc::clone(&daemon);
    let server = tokio::spawn(async move { serve(&address, authentication, service).await });
    let guard = DaemonGuard { daemon, server };
    let mut owner = timeout(Duration::from_secs(5), async {
        loop {
            if guard.server.is_finished() {
                return Err("Disposable IPC server stopped before accepting connections".into());
            }
            let credential = CredentialRef::new(owner_key.clone())?;
            match CoreClient::connect(endpoint.clone(), credential).await {
                Ok(client) => return Ok::<_, Box<dyn Error>>(client),
                Err(error) if error.code == ErrorCode::UnsupportedCapability => {
                    sleep(Duration::from_millis(20)).await
                }
                Err(error) => return Err(error.into()),
            }
        }
    })
    .await??;
    let wrong = CredentialRef::new("unrecognized-fixture-credential".into())?;
    rejected(
        CoreClient::connect(endpoint.clone(), wrong).await,
        ErrorCode::AuthenticationFailed,
    );
    rejected(
        CredentialRef::new(String::new()),
        ErrorCode::AuthenticationFailed,
    );
    let mut other = CoreClient::connect(endpoint, CredentialRef::new(other_key)?).await?;

    let profile = ProfileId::new_v4();
    owner
        .register_profile(ProfileRegistration {
            profile_id: profile.clone(),
            resource_grant: ResourceGrantRef::parse(profile.as_str())?,
        })
        .await
        .map_err(|failure| failure.error)?;
    let snapshot: LaunchSnapshot = serde_json::from_value(json!({
        "profile_id": profile, "launch_id": LaunchId::new_v4(), "idempotency_key": Uuid::new_v4(),
        "authority_ref": OWNER, "engine": "chromium", "build_policy": "approved_stable",
        "device_mode": "desktop", "required_capabilities": [], "startup_urls": [], "extension_refs": [],
        "identity": {"schema_revision": 1, "seed": "42".repeat(32), "strict": false},
        "chrome_theme": {"token_revision": "1.0.0", "mode": "dark"}, "website_appearance": "light",
        "resource_grant": profile, "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    }))?;
    let plan: LaunchPlan = decode(owner.plan(snapshot.clone()).await)?;
    owner
        .launch(SessionLaunchRequest {
            snapshot,
            plan_digest: plan.plan_digest,
        })
        .await
        .map_err(|failure| failure.error)?;
    let before: Vec<SessionView> = decode(owner.list_sessions(None).await)?;
    let [session] = before.as_slice() else {
        return Err("Expected one owned fixture session".into());
    };
    assert_eq!(session.lifecycle, SessionLifecycle::Running);
    let id = session.session_id.clone();
    let stop = other
        .stop_session(id.clone(), "graceful")
        .await
        .map_err(|failure| failure.error);
    rejected(stop, ErrorCode::AuthorizationDenied);
    let read = other
        .get_session(id.clone())
        .await
        .map_err(|failure| failure.error);
    rejected(read, ErrorCode::AuthorizationDenied);
    let req = PackageRequest {
        package_digest: plan.package_digest,
    };
    rejected(
        other
            .install_engine(req)
            .await
            .map_err(|failure| failure.error),
        ErrorCode::AuthorizationDenied,
    );
    assert!(decode::<Vec<SessionView>>(other.list_sessions(None).await)?.is_empty());
    assert_eq!(
        decode::<SessionView>(owner.get_session(id.clone()).await)?,
        *session
    );
    owner
        .stop_session(id.clone(), "graceful")
        .await
        .map_err(|failure| failure.error)?;
    assert_eq!(
        decode::<SessionView>(owner.get_session(id).await)?.lifecycle,
        SessionLifecycle::Stopped
    );
    Ok(())
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn package_digest(bytes: &[u8]) -> TestResult<PackageDigest> {
    Ok(PackageDigest::parse(format!("sha256:{}", sha256(bytes)))?)
}

fn assert_update_metadata_rejections(path: &Path) -> TestResult {
    const SPEC: &str = "1.0.37";
    const FRESH: &str = "2031-01-02T00:00:00Z";
    const NOW: &str = "2031-01-01T00:00:00Z";
    let seeds = [[0x11; 32], [0x22; 32]];
    let keys = seeds.each_ref().map(verifying_key_record);
    let signers = [
        (keys[0].0.as_str(), seeds[0]),
        (keys[1].0.as_str(), seeds[1]),
    ];
    let role = RoleThreshold {
        key_ids: signers.iter().map(|(id, _)| (*id).into()).collect(),
        threshold: 2,
    };
    let root = RootMetadata {
        spec_version: SPEC.into(),
        version: 1,
        expires_utc: FRESH.into(),
        consistent_snapshot: true,
        keys: keys.iter().cloned().collect(),
        roles: [
            RoleKind::Root,
            RoleKind::Timestamp,
            RoleKind::Snapshot,
            RoleKind::Targets,
        ]
        .into_iter()
        .map(|kind| (kind, role.clone()))
        .collect(),
    };
    let now = NOW.parse()?;
    let mut trust = TrustStore::bootstrap(path, sign_canonical(root, &signers)?, now)?;
    let targets = sign_canonical(
        TargetsMetadata {
            spec_version: SPEC.into(),
            version: 2,
            expires_utc: FRESH.into(),
            channel: "stable".into(),
            upstream_observed: Default::default(),
            targets: Vec::new(),
        },
        &signers,
    )?;
    let bytes = canonical_json_bytes(&targets)?;
    let snapshot = sign_canonical(
        SnapshotMetadata {
            spec_version: SPEC.into(),
            version: 2,
            expires_utc: FRESH.into(),
            targets_version: 2,
            targets_sha256: sha256(&bytes),
            targets_length: bytes.len().try_into()?,
        },
        &signers,
    )?;
    let bytes = canonical_json_bytes(&snapshot)?;
    let timestamp = TimestampMetadata {
        spec_version: SPEC.into(),
        version: 2,
        expires_utc: FRESH.into(),
        snapshot_version: 2,
        snapshot_sha256: sha256(&bytes),
        snapshot_length: bytes.len().try_into()?,
    };
    let verify = |store: &mut TrustStore, body, signers: &[(&str, [u8; 32])]| {
        store.verify_repository(&sign_canonical(body, signers)?, &snapshot, &targets, now)
    };
    verify(&mut trust, timestamp.clone(), &signers)?;
    let mut expired = timestamp.clone();
    expired.expires_utc = NOW.into();
    rejected(
        verify(&mut trust, expired, &signers),
        ErrorCode::MetadataExpired,
    );
    let mut rollback = timestamp.clone();
    rollback.version = 1;
    rejected(
        verify(&mut trust, rollback, &signers),
        ErrorCode::UpdateBlocked,
    );
    rejected(
        verify(&mut trust, timestamp, &[signers[0]; 2]),
        ErrorCode::SignatureFailed,
    );
    Ok(())
}

#[test]
fn malicious_install_and_update_manifests_fail_closed() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let components = [InstallComponent::Cli];
    rejected(
        build_install_plan(
            &components,
            temp.path().join("nested").join("..").join("install"),
            None,
            false,
            None,
        ),
        ErrorCode::InvalidConfiguration,
    );
    rejected(
        build_install_plan(
            &components,
            PathBuf::from(format!("{}/nested/../install", root.display())),
            None,
            false,
            None,
        ),
        ErrorCode::InvalidConfiguration,
    );
    let bundle = root.join("bundle");
    fs::create_dir(&bundle)?;
    let cli = b"approved CLI fixture";
    let daemon = b"approved daemon fixture";
    fs::write(bundle.join("numera-core.component"), b"changed CLI fixture")?;
    fs::write(bundle.join("numera-core-daemon.component"), daemon)?;
    fs::write(
        bundle.join("offline-manifest.json"),
        serde_json::to_vec(&json!({
            "schema_version": 1, "files": {"numera-core.component": sha256(cli), "numera-core-daemon.component": sha256(daemon)}
        }))?,
    )?;
    let plan = build_install_plan(&components, root.join("install"), None, false, Some(bundle))?;
    rejected(execute_install(&plan), ErrorCode::SignatureFailed);
    assert!(!plan.install_dir.try_exists()?);
    assert!(!plan.data_root.try_exists()?);
    let unsupported = root.join("fixture.txt");
    fs::write(&unsupported, b"plain text fixture")?;
    rejected(
        inspect_extension_provenance(&unsupported),
        ErrorCode::UnsupportedCapability,
    );
    assert_update_metadata_rejections(&root)
}

#[test]
fn secret_redaction_holds_across_logs_and_proxy_errors() -> TestResult {
    let proxy = "user:supersecret@proxy.example:8080";
    let record = LogRecord::new(
        LogLevel::Warning,
        "fixture",
        format!("Proxy rejected http://{proxy}; Bearer tok_live_secret123 password=mysecret"),
    );
    let mut sink = Vec::new();
    write_diagnostic(&record, &mut sink)?;
    let line = String::from_utf8(sink)?;
    assert!(line.contains("[REDACTED]@proxy.example:8080"));
    assert!(line.contains("password=[REDACTED]"));
    let failure = ProxyHost::parse(proxy)
        .err()
        .ok_or("Credential-bearing proxy host was accepted")?;
    assert_eq!(failure.code, ErrorCode::InvalidConfiguration);
    for secret in [
        "user:supersecret",
        "supersecret",
        "tok_live_secret123",
        "mysecret",
    ] {
        assert!(!line.contains(secret));
        assert!(!failure.message.contains(secret));
    }
    Ok(())
}

#[test]
fn crashed_dead_pid_lockfile_recovers_without_profile_loss() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir(root.join("Default"))?;
    let files: [(&str, &[u8]); 2] = [
        ("Default/Cookies", b"fixture cookies\0"),
        ("Default/Preferences", b"{}\r\n"),
    ];
    for (name, bytes) in files {
        fs::write(root.join(name), bytes)?;
    }
    let stale = ProfileLockRecord {
        pid: u32::MAX,
        session_id: SessionId::new_v4(),
        launch_id: LaunchId::new_v4(),
        lease_nonce: generate_lease_nonce(),
        control_endpoint: String::new(),
    };
    fs::write(lock_file_path(&root), serde_json::to_vec(&stale)?)?;
    let next = ProfileLockRecord {
        pid: 0,
        session_id: SessionId::new_v4(),
        launch_id: LaunchId::new_v4(),
        lease_nonce: generate_lease_nonce(),
        control_endpoint: String::new(),
    };
    rejected(
        acquire_profile_lock(&root, &next),
        ErrorCode::OwnershipConflict,
    );
    rejected(
        release_profile_lock(&root, &next.lease_nonce),
        ErrorCode::RecoveryRequired,
    );
    assert_eq!(read_profile_lock(&root)?.as_ref(), Some(&stale));
    for (name, bytes) in files {
        assert_eq!(fs::read(root.join(name))?, bytes);
    }
    // Only the test owns this synthetic lock and can attest that no worker wrote it.
    release_profile_lock(&root, &stale.lease_nonce)?;
    acquire_profile_lock(&root, &next)?;
    assert_eq!(read_profile_lock(&root)?.as_ref(), Some(&next));
    release_profile_lock(&root, &next.lease_nonce)?;
    assert!(read_profile_lock(&root)?.is_none());
    for (name, bytes) in files {
        assert_eq!(fs::read(root.join(name))?, bytes);
    }
    Ok(())
}

#[test]
fn active_update_and_gc_boundaries_protect_live_sessions() -> TestResult {
    let temp = tempfile::tempdir()?;
    let updater = UpdaterService::new(temp.path().canonicalize()?)?;
    let stage = |component, version: &str, bytes: &[u8]| -> TestResult<VerifiedCandidate> {
        let hash = sha256(bytes);
        let target = TargetArtifact {
            component,
            version: version.into(),
            package_digest: package_digest(bytes)?,
            sha256: hash.clone(),
            length: bytes.len().try_into()?,
            min_profile_schema: 1,
            max_profile_schema: 1,
            ci_provenance: CiProvenance {
                workflow_ref: "fixture/workflow".into(),
                commit_sha: "4".repeat(40),
                artifact_sha256: hash,
            },
            publisher_approved: true,
        };
        Ok(VerifiedCandidate {
            staged: updater.stage_store().stage_bytes(&target, bytes)?,
            verified_targets_version: 1,
        })
    };
    let policy = ActivationPolicy {
        allow_core_handover: false,
        active_daemon_sessions: 0,
    };
    let chromium = UpdateComponent::Chromium;
    let older = stage(chromium, "1.0.0", b"older engine fixture")?;
    let digest = older.staged.package_digest.clone();
    assert_eq!(
        updater.activate_package(older, policy)?.outcome,
        ActivationOutcome::Activated
    );
    let session = SessionId::new_v4();
    updater
        .leases()
        .acquire_lease(session.clone(), chromium, digest.clone())?;
    let newer = stage(chromium, "2.0.0", b"new engine fixture")?;
    let active = updater.activate_package(newer, policy)?;
    assert_eq!(active.previous_digest.as_ref(), Some(&digest));
    let collect = || {
        collect_unreferenced_packages(
            updater.stage_store(),
            updater.active_store(),
            updater.leases(),
            chromium,
        )
    };
    assert!(collect()?.is_empty());
    assert!(
        updater
            .stage_store()
            .load_staged(chromium, &digest)?
            .is_some()
    );

    let core = UpdateComponent::Core;
    let old_core = updater.activate_package(stage(core, "1.0.0", b"old core fixture")?, policy)?;
    let in_use = ActivationPolicy {
        active_daemon_sessions: 1,
        ..policy
    };
    let deferred = updater.activate_package(stage(core, "2.0.0", b"new core fixture")?, in_use)?;
    assert_eq!(deferred.outcome, ActivationOutcome::DeferredCoreHandover);
    assert_eq!(
        updater.active_store().active_digest(core)?,
        Some(old_core.active_digest)
    );
    updater.leases().release_lease(&session)?;
    assert_eq!(collect()?, [digest]);
    assert_eq!(
        updater.active_store().active_digest(chromium)?,
        Some(active.active_digest)
    );
    Ok(())
}
