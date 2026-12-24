//! Live NCB-2 daemon command dispatch shared by CLI and MCP surfaces.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::str::FromStr;

use core_client::{CoreClient, CredentialRef, LocalEndpoint, call_blocking};
use core_contracts::{
    CacheCategory, CachePurgeRequest, EmptyRequest, EventsSubscribeRequest, MAX_FRAME_BYTES,
    NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationPayload, OperationRequest,
    PackageRequest, ProfileRequest, ProfileSnapshotRequest, RequestEnvelope, SessionAttachRequest,
    SessionFilter, SessionLaunchRequest, SessionRequest, SessionStopRequest, SessionView,
    ThemeSetRequest, UpdatePolicyRequest, UpdateSelection,
};
use core_domain::{
    ChromeTheme, ChromeThemeMode, ConfigDigest, EngineFamily, ErrorCode, OperationId, ProfileId,
    RequestId, SessionId,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::types::{
    AttachMode, AutoStable, Automation, Cache, Command, Component, Daemon, Diagnostics, Engines,
    Events, Launch, Operation, Profile, Session, StopPolicy, Theme, ThemeMode, Updates,
    UpdatesPolicy,
};
use crate::output::{
    EXIT_AUTH_ERROR, EXIT_CANCELLED, EXIT_INVALID_INPUT, EXIT_RECONCILE_REQUIRED,
    EXIT_RUNTIME_ERROR, EXIT_UNAVAILABLE,
};

const AUTH_ENV: &str = "NUMERA_CORE_AUTH_TOKEN";
const RPC_DEADLINE_MS: u32 = 30_000;
const THEME_REVISION: &str = "1.0.0";

#[derive(Clone)]
pub(crate) struct AuthToken(String);

impl AuthToken {
    pub(crate) fn into_inner(self) -> String {
        self.0
    }
}

impl From<String> for AuthToken {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Debug for AuthToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Failure {
    pub(crate) code: ErrorCode,
    pub(crate) message: &'static str,
}

impl Failure {
    pub(crate) fn invalid(message: &'static str) -> Self {
        Self {
            code: ErrorCode::InvalidConfiguration,
            message,
        }
    }

    pub(crate) fn unavailable(message: &'static str) -> Self {
        Self {
            code: ErrorCode::UnsupportedCapability,
            message,
        }
    }

    fn remote(code: ErrorCode) -> Self {
        let message = match exit_code(code) {
            EXIT_INVALID_INPUT => "The daemon rejected the request configuration.",
            EXIT_UNAVAILABLE => "The daemon or requested capability is unavailable.",
            EXIT_AUTH_ERROR => "The daemon denied authentication or access.",
            EXIT_CANCELLED => "The operation timed out or was cancelled.",
            EXIT_RECONCILE_REQUIRED => "The operation requires verification or reconciliation.",
            _ => "The daemon could not complete the operation.",
        };
        Self { code, message }
    }
}

pub(crate) const fn exit_code(code: ErrorCode) -> u8 {
    match code {
        ErrorCode::InvalidConfiguration | ErrorCode::IncompatibleProfileData => EXIT_INVALID_INPUT,
        ErrorCode::ProtocolMismatch
        | ErrorCode::UnsupportedCapability
        | ErrorCode::MissingPackage
        | ErrorCode::IncompatibleEngine => EXIT_UNAVAILABLE,
        ErrorCode::AuthenticationFailed | ErrorCode::AuthorizationDenied => EXIT_AUTH_ERROR,
        ErrorCode::OwnershipConflict
        | ErrorCode::InsufficientResources
        | ErrorCode::ProxyFailed
        | ErrorCode::TlsValidationFailed
        | ErrorCode::LaunchFailed
        | ErrorCode::EventCursorExpired
        | ErrorCode::RecoveryRequired => EXIT_RUNTIME_ERROR,
        ErrorCode::AdmissionTimeout | ErrorCode::Cancelled => EXIT_CANCELLED,
        ErrorCode::SignatureFailed
        | ErrorCode::MetadataExpired
        | ErrorCode::UpdateBlocked
        | ErrorCode::OutcomeUnknown => EXIT_RECONCILE_REQUIRED,
    }
}

pub(crate) fn dispatch(
    command: Command,
    endpoint: Option<String>,
    auth_token: Option<AuthToken>,
) -> Result<Value, Failure> {
    if !supported(&command) {
        return Err(Failure::unavailable(
            "The requested command is not available in this build.",
        ));
    }
    let (endpoint, credential) = connect_params(endpoint, auth_token.map(AuthToken::into_inner))?;
    if let Command::Daemon(Daemon::Start { db, profile_root }) = command {
        return start(&db, profile_root.as_deref(), &endpoint, &credential);
    }
    if let Command::Daemon(Daemon::Run { data_root }) = command {
        return run_daemon(&data_root, &endpoint, &credential);
    }
    let mut result = if matches!(command, Command::Hello | Command::Daemon(Daemon::Status)) {
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(Failure::invalid(
                "Run the blocking CLI outside the async runtime.",
            ));
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::unavailable("Could not initialize the daemon connection."))?;
        let client = runtime
            .block_on(CoreClient::connect(
                endpoint,
                credential_for_call(&credential)?,
            ))
            .map_err(|error| Failure::remote(error.code))?;
        serde_json::to_value(client.hello_result()).map_err(|_| Failure {
            code: ErrorCode::ProtocolMismatch,
            message: "Could not encode the daemon status response.",
        })?
    } else {
        let payload = payload(command, &endpoint, &credential)?;
        call(&endpoint, &credential, payload)?
    };
    redact_credential(&mut result, credential.token());
    Ok(result)
}

/// Call a pre-built NCB-2 payload directly (reused by MCP dispatch).
pub(crate) fn call_payload(
    endpoint: Option<&str>,
    auth_token: Option<&str>,
    payload: OperationPayload,
) -> Result<Value, Failure> {
    let (endpoint, credential) = connect_params(
        endpoint.map(ToOwned::to_owned),
        auth_token.map(ToOwned::to_owned),
    )?;
    let mut result = call(&endpoint, &credential, payload)?;
    redact_credential(&mut result, credential.token());
    Ok(result)
}

fn connect_params(
    endpoint: Option<String>,
    auth_token: Option<String>,
) -> Result<(LocalEndpoint, CredentialRef), Failure> {
    let (Some(endpoint), Some(token)) = (endpoint, auth_token) else {
        return Err(Failure::unavailable(
            "Configure a local daemon endpoint and credential first.",
        ));
    };
    if endpoint.is_empty() {
        return Err(Failure::unavailable(
            "Configure a local daemon endpoint and credential first.",
        ));
    }
    let credential = CredentialRef::new(token).map_err(|error| Failure::remote(error.code))?;
    Ok((LocalEndpoint::new(endpoint), credential))
}

fn supported(command: &Command) -> bool {
    matches!(
        command,
        Command::Daemon(Daemon::Start { .. } | Daemon::Status | Daemon::Run { .. })
            | Command::Hello
            | Command::Capabilities { .. }
            | Command::Cache(_)
            | Command::Engines(_)
            | Command::Profile(_)
            | Command::Events(_)
            | Command::Automation(_)
            | Command::Updates(_)
            | Command::Diagnostics(_)
            | Command::Launch(Launch::Plan { .. })
            | Command::Session(_)
            | Command::Operation(_)
            | Command::Theme(Theme::Set { .. })
    )
}

fn payload(
    command: Command,
    endpoint: &LocalEndpoint,
    credential: &CredentialRef,
) -> Result<OperationPayload, Failure> {
    let payload = match command {
        Command::Capabilities { query } => OperationPayload::CapabilitiesGet(read_input(&query)?),
        Command::Cache(Cache::Inspect) => OperationPayload::CacheInspect(EmptyRequest {}),
        Command::Cache(Cache::Purge { category, dry_run }) => {
            let categories = (!category.is_empty())
                .then(|| category.into_iter().map(CacheCategory::from).collect());
            OperationPayload::CachePurge(CachePurgeRequest {
                categories,
                dry_run,
            })
        }
        Command::Engines(Engines::List) => OperationPayload::EnginesList(EmptyRequest {}),
        Command::Engines(Engines::Verify { package_digest }) => {
            OperationPayload::EnginesVerify(PackageRequest {
                package_digest: parse(&package_digest, "Invalid package digest.")?,
            })
        }
        Command::Engines(Engines::Install { manifest }) => {
            OperationPayload::EnginesInstall(read_input(&manifest)?)
        }
        Command::Engines(Engines::Remove { package_digest }) => {
            OperationPayload::EnginesRemove(PackageRequest {
                package_digest: parse(&package_digest, "Invalid package digest.")?,
            })
        }
        Command::Profile(Profile::Snapshot { profile_id }) => {
            OperationPayload::ProfileSnapshot(ProfileSnapshotRequest {
                profile_id: parse(&profile_id, "Invalid profile ID.")?,
                consistency_policy: "stopped_only".into(),
            })
        }
        Command::Session(Session::List { profile }) => {
            OperationPayload::SessionList(SessionFilter {
                profile_id: profile
                    .as_deref()
                    .map(|id| parse(id, "Invalid profile ID."))
                    .transpose()?,
            })
        }
        Command::Events(Events::Subscribe {
            stream_id,
            after_sequence,
        }) => OperationPayload::EventsSubscribe(EventsSubscribeRequest {
            stream_id,
            after_sequence,
        }),
        Command::Automation(Automation::Attach { request }) => {
            OperationPayload::AutomationAttach(read_input(&request)?)
        }
        Command::Updates(Updates::Check { component }) => {
            OperationPayload::UpdatesCheck(UpdateSelection {
                engine_family: update_engine(component)?,
                package_digest: None,
            })
        }
        Command::Updates(Updates::Apply {
            component,
            package_digest,
        }) => OperationPayload::UpdatesApply(UpdateSelection {
            engine_family: update_engine(component)?,
            package_digest: package_digest
                .as_deref()
                .map(|digest| parse(digest, "Invalid package digest."))
                .transpose()?,
        }),
        Command::Updates(Updates::Rollback { component, to }) => {
            OperationPayload::UpdatesRollback(UpdateSelection {
                engine_family: update_engine(component)?,
                package_digest: Some(parse(&to, "Invalid package digest.")?),
            })
        }
        Command::Updates(Updates::Policy(UpdatesPolicy::Set {
            component,
            auto_stable,
        })) => OperationPayload::UpdatesPolicySet(UpdatePolicyRequest {
            engine_family: update_engine(component)?,
            automatic_updates: matches!(auto_stable, AutoStable::On),
        }),
        Command::Diagnostics(Diagnostics::Collect { .. }) => {
            OperationPayload::DiagnosticsCollect(EmptyRequest {})
        }
        Command::Profile(Profile::Register { spec }) => {
            OperationPayload::ProfileRegister(read_input(&spec)?)
        }
        Command::Profile(Profile::Inspect { profile_id }) => {
            OperationPayload::ProfileInspect(ProfileRequest {
                profile_id: parse(&profile_id, "Invalid profile ID.")?,
            })
        }
        Command::Launch(Launch::Plan { snapshot }) => {
            OperationPayload::LaunchPlan(read_input(&snapshot)?)
        }
        Command::Session(Session::Launch {
            snapshot,
            plan_digest,
        }) => OperationPayload::SessionLaunch(SessionLaunchRequest {
            snapshot: read_input(&snapshot)?,
            plan_digest: parse::<ConfigDigest>(&plan_digest, "Invalid plan digest.")?,
        }),
        Command::Session(Session::Get { session_id }) => {
            OperationPayload::SessionGet(session_request(&session_id)?)
        }
        Command::Session(Session::Attach { session_id, mode }) => {
            OperationPayload::SessionAttach(SessionAttachRequest {
                session_id: parse(&session_id, "Invalid session ID.")?,
                mode: match mode {
                    AttachMode::Observe => "observe".into(),
                },
            })
        }
        Command::Session(Session::Detach { session_id }) => {
            OperationPayload::SessionDetach(session_request(&session_id)?)
        }
        Command::Session(Session::Stop { session_id, policy }) => {
            OperationPayload::SessionStop(SessionStopRequest {
                session_id: parse(&session_id, "Invalid session ID.")?,
                stop_policy: match policy {
                    StopPolicy::Graceful => "graceful".into(),
                },
            })
        }
        Command::Operation(Operation::Get { operation_id }) => {
            OperationPayload::OperationGet(operation_request(&operation_id)?)
        }
        Command::Operation(Operation::Cancel { operation_id }) => {
            OperationPayload::OperationCancel(operation_request(&operation_id)?)
        }
        Command::Theme(Theme::Set {
            session,
            profile,
            mode,
        }) => {
            let profile_id = if let Some(session_id) = session {
                let request = session_request(&session_id)?;
                let response = call(
                    endpoint,
                    credential,
                    OperationPayload::SessionGet(request.clone()),
                )?;
                let view: SessionView = serde_json::from_value(response)
                    .map_err(|_| Failure::remote(ErrorCode::ProtocolMismatch))?;
                if view.session_id != request.session_id {
                    return Err(Failure::remote(ErrorCode::ProtocolMismatch));
                }
                Some(view.profile_id)
            } else {
                profile
                    .as_deref()
                    .map(ProfileId::parse)
                    .transpose()
                    .map_err(|_| Failure::invalid("Invalid profile ID."))?
            };
            let mode = match mode {
                ThemeMode::Light => ChromeThemeMode::Light,
                ThemeMode::Dark => ChromeThemeMode::Dark,
                ThemeMode::System => ChromeThemeMode::System,
            };
            OperationPayload::ThemeSet(ThemeSetRequest {
                profile_id,
                theme: ChromeTheme {
                    token_revision: THEME_REVISION.into(),
                    mode,
                    profile_color_hex: None,
                    profile_avatar_id: None,
                },
            })
        }
        _ => {
            return Err(Failure::unavailable(
                "The requested operation has no wire contract.",
            ));
        }
    };
    Ok(payload)
}

fn update_engine(component: Component) -> Result<EngineFamily, Failure> {
    match component {
        Component::Chromium => Ok(EngineFamily::Chromium),
        Component::Firefox => Ok(EngineFamily::Firefox),
        Component::Core => Err(Failure::unavailable(
            "The NCB-2 update payload cannot name the Core component.",
        )),
    }
}

fn call(
    endpoint: &LocalEndpoint,
    credential: &CredentialRef,
    payload: OperationPayload,
) -> Result<Value, Failure> {
    let request = RequestEnvelope {
        namespace: NCB_NAMESPACE.into(),
        wire_major: NCB_WIRE_MAJOR,
        schema_revision: NCB_SCHEMA_REVISION,
        request_id: RequestId::new_v4(),
        deadline_ms: RPC_DEADLINE_MS,
        operation: payload.operation(),
        payload,
        extensions: None,
    };
    call_blocking(endpoint.clone(), credential_for_call(credential)?, &request)
        .map(|reply| reply.result)
        .map_err(|failure| Failure::remote(failure.error.code))
}

fn credential_for_call(credential: &CredentialRef) -> Result<CredentialRef, Failure> {
    CredentialRef::new(credential.token().to_owned()).map_err(|error| Failure::remote(error.code))
}

fn parse<T: FromStr>(input: &str, message: &'static str) -> Result<T, Failure> {
    input.parse().map_err(|_| Failure::invalid(message))
}

fn session_request(input: &str) -> Result<SessionRequest, Failure> {
    Ok(SessionRequest {
        session_id: parse::<SessionId>(input, "Invalid session ID.")?,
    })
}

fn operation_request(input: &str) -> Result<OperationRequest, Failure> {
    Ok(OperationRequest {
        operation_id: parse::<OperationId>(input, "Invalid operation ID.")?,
    })
}

fn read_input<T: DeserializeOwned>(path: &Path) -> Result<T, Failure> {
    if !std::fs::metadata(path)
        .map_err(|_| Failure::invalid("Could not inspect the JSON input file."))?
        .is_file()
    {
        return Err(Failure::invalid("JSON input must be a regular file."));
    }
    let file =
        File::open(path).map_err(|_| Failure::invalid("Could not open the JSON input file."))?;
    if !file
        .metadata()
        .map_err(|_| Failure::invalid("Could not inspect the JSON input file."))?
        .is_file()
    {
        return Err(Failure::invalid("JSON input must be a regular file."));
    }
    let mut data = Vec::new();
    file.take(MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| Failure::invalid("Could not read the JSON input file."))?;
    if data.len() > MAX_FRAME_BYTES {
        return Err(Failure::invalid(
            "JSON input exceeds the NCB-2 frame limit.",
        ));
    }
    serde_json::from_slice(&data)
        .map_err(|_| Failure::invalid("The JSON input does not match the operation contract."))
}

fn build_daemon_command(
    db: &Path,
    profile_root: &Path,
    endpoint: &LocalEndpoint,
    credential: &CredentialRef,
) -> Result<Process, Failure> {
    let current = std::env::current_exe()
        .map_err(|_| Failure::unavailable("Could not locate Numera-Browser-core-cli."))?;
    let daemon = current
        .canonicalize()
        .map_err(|_| Failure::unavailable("Could not resolve Numera-Browser-core-cli."))?;
    let valid_name = daemon
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem == "Numera-Browser-core-cli");
    if !daemon.is_absolute() || !daemon.is_file() || !valid_name {
        return Err(Failure::unavailable(
            "Daemon self-invocation requires Numera-Browser-core-cli.",
        ));
    }
    let mut command = Process::new(daemon);
    command
        .arg("__daemon")
        .arg("--db")
        .arg(db)
        .arg("--endpoint")
        .arg(endpoint.as_str())
        .arg("--profile-root")
        .arg(profile_root)
        .args(["--auth-token-env", AUTH_ENV])
        .env(AUTH_ENV, credential.token())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

fn start(
    db: &Path,
    profile_root: Option<&Path>,
    endpoint: &LocalEndpoint,
    credential: &CredentialRef,
) -> Result<Value, Failure> {
    let default_root = db
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join("profiles");
    let child = build_daemon_command(
        db,
        profile_root.unwrap_or(&default_root),
        endpoint,
        credential,
    )?
    .spawn()
    .map_err(|_| Failure {
        code: ErrorCode::LaunchFailed,
        message: "Could not start the sibling daemon executable.",
    })?;
    Ok(json!({ "spawned": true, "pid": child.id(), "readiness_checked": false }))
}

fn run_daemon(
    data_root: &Path,
    endpoint: &LocalEndpoint,
    credential: &CredentialRef,
) -> Result<Value, Failure> {
    if !data_root.is_absolute() {
        return Err(Failure::invalid("--data-root must be an absolute path."));
    }
    let db = data_root.join("numera-core.db");
    let profile_root = data_root.join("profiles");
    let status = build_daemon_command(&db, &profile_root, endpoint, credential)?
        .status()
        .map_err(|_| Failure {
            code: ErrorCode::LaunchFailed,
            message: "Could not run the sibling daemon executable.",
        })?;
    if !status.success() {
        return Err(Failure {
            code: ErrorCode::LaunchFailed,
            message: "The sibling daemon exited with a failure status.",
        });
    }
    Ok(json!({ "exited": true, "exit_code": status.code() }))
}

pub(crate) fn redact_credential(value: &mut Value, token: &str) {
    if token.is_empty() {
        return;
    }
    match value {
        Value::String(text) => *text = text.replace(token, "[REDACTED]"),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| redact_credential(item, token)),
        Value::Object(fields) => {
            for (key, mut item) in std::mem::take(fields) {
                redact_credential(&mut item, token);
                fields.insert(key.replace(token, "[REDACTED]"), item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
