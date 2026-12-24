//! MCP tool dispatcher delegating strictly to shared CLI local and live handlers.

use std::path::PathBuf;

use core_contracts::{
    AutomationAttachRequest, CachePurgeRequest, CapabilityQuery, EmptyRequest,
    EventsSubscribeRequest, LaunchSnapshot, OperationPayload, OperationRequest, PackageRequest,
    ProfileRegistration, ProfileRequest, ProfileSnapshotRequest, SessionAttachRequest,
    SessionFilter, SessionLaunchRequest, SessionRequest, SessionStopRequest, ThemeSetRequest,
    UpdatePolicyRequest, UpdateSelection,
};
use core_domain::ErrorCode;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::commands::live::{self, Failure};
use crate::commands::local;
use crate::doctor;
use crate::install::InstallComponent;
use crate::mcp::McpContext;

pub(crate) fn call_tool(
    name: &str,
    mut args: Map<String, Value>,
    ctx: &McpContext,
) -> Result<Value, Failure> {
    match name {
        "device_list" => {
            let os = args.get("os").and_then(Value::as_str);
            local::run_device_list(os)
        }
        "device_inspect" => {
            let preset_id = args
                .get("preset_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| Failure::invalid("Missing required preset_id argument."))?;
            let engine = args
                .get("engine")
                .and_then(Value::as_str)
                .unwrap_or("chromium");
            let orientation = args.get("orientation").and_then(Value::as_str);
            let strictness = args
                .get("strictness")
                .and_then(Value::as_str)
                .unwrap_or("testing_only");
            local::run_device_inspect(preset_id, engine, orientation, strictness)
        }
        "doctor" => run_doctor(args, ctx),
        "donate_info" => run_donate(),
        "media_inventory" => run_media_inventory(args),
        "install_plan" => run_install_plan(args),
        "install_repair" => run_install_repair(args),
        "install_uninstall" => run_install_uninstall(args),
        _ => {
            let payload = build_payload(name, &mut args)?;
            live::call_payload(ctx.endpoint.as_deref(), ctx.auth_token.as_deref(), payload)
        }
    }
}

fn run_doctor(args: Map<String, Value>, ctx: &McpContext) -> Result<Value, Failure> {
    let package_root = optional_path(&args, "package_root").or_else(|| ctx.package_root.clone());
    let report = doctor::inspect(package_root.as_deref());
    serde_json::to_value(report).map_err(|_| Failure {
        code: ErrorCode::OutcomeUnknown,
        message: "Could not encode doctor report.",
    })
}

fn run_donate() -> Result<Value, Failure> {
    serde_json::to_value(core_domain::support_info()).map_err(|_| Failure {
        code: ErrorCode::OutcomeUnknown,
        message: "Could not encode support info.",
    })
}

fn run_media_inventory(args: Map<String, Value>) -> Result<Value, Failure> {
    let extension = optional_path(&args, "extension");
    local::run_media_inventory(extension.as_deref())
}

fn run_install_plan(args: Map<String, Value>) -> Result<Value, Failure> {
    let install_dir = required_path(&args, "install_dir")?;
    let data_root = optional_path(&args, "data_root");
    let offline_bundle = optional_path(&args, "offline_bundle");
    let portable = optional_bool(&args, "portable", false)?;
    let components = parse_components(&args)?;
    local::run_install_plan(
        &components,
        install_dir,
        data_root,
        portable,
        offline_bundle,
    )
}

fn run_install_repair(args: Map<String, Value>) -> Result<Value, Failure> {
    let install_dir = required_path(&args, "install_dir")?;
    let data_root = required_path(&args, "data_root")?;
    let offline_bundle = optional_path(&args, "offline_bundle");
    local::run_install_repair(&install_dir, &data_root, offline_bundle.as_deref())
}

fn run_install_uninstall(args: Map<String, Value>) -> Result<Value, Failure> {
    let install_dir = required_path(&args, "install_dir")?;
    let data_root = required_path(&args, "data_root")?;
    let purge_data = optional_bool(&args, "purge_data", false)?;
    local::run_install_uninstall(&install_dir, &data_root, purge_data)
}

fn build_payload(name: &str, args: &mut Map<String, Value>) -> Result<OperationPayload, Failure> {
    match name {
        "capabilities_get" => {
            decode::<CapabilityQuery>(args).map(OperationPayload::CapabilitiesGet)
        }
        "cache_inspect" => decode::<EmptyRequest>(args).map(OperationPayload::CacheInspect),
        "cache_purge" => {
            args.entry("dry_run").or_insert(Value::Bool(false));
            args.entry("categories").or_insert(Value::Null);
            decode::<CachePurgeRequest>(args).map(OperationPayload::CachePurge)
        }
        "engines_list" => decode::<EmptyRequest>(args).map(OperationPayload::EnginesList),
        "engines_verify" => decode::<PackageRequest>(args).map(OperationPayload::EnginesVerify),
        "engines_install" => decode::<PackageRequest>(args).map(OperationPayload::EnginesInstall),
        "engines_remove" => decode::<PackageRequest>(args).map(OperationPayload::EnginesRemove),
        "profile_register" => {
            decode::<ProfileRegistration>(args).map(OperationPayload::ProfileRegister)
        }
        "profile_inspect" => decode::<ProfileRequest>(args).map(OperationPayload::ProfileInspect),
        "profile_snapshot" => {
            args.entry("consistency_policy")
                .or_insert_with(|| json!("stopped_only"));
            decode::<ProfileSnapshotRequest>(args).map(OperationPayload::ProfileSnapshot)
        }
        "launch_plan" => decode::<LaunchSnapshot>(args).map(OperationPayload::LaunchPlan),
        "session_launch" => {
            decode::<SessionLaunchRequest>(args).map(OperationPayload::SessionLaunch)
        }
        "session_get" => decode::<SessionRequest>(args).map(OperationPayload::SessionGet),
        "session_list" => {
            args.entry("profile_id").or_insert(Value::Null);
            decode::<SessionFilter>(args).map(OperationPayload::SessionList)
        }
        "session_attach" => {
            args.entry("mode").or_insert_with(|| json!("observe"));
            decode::<SessionAttachRequest>(args).map(OperationPayload::SessionAttach)
        }
        "session_detach" => decode::<SessionRequest>(args).map(OperationPayload::SessionDetach),
        "session_stop" => {
            args.entry("stop_policy")
                .or_insert_with(|| json!("graceful"));
            decode::<SessionStopRequest>(args).map(OperationPayload::SessionStop)
        }
        "operation_get" => decode::<OperationRequest>(args).map(OperationPayload::OperationGet),
        "operation_cancel" => {
            decode::<OperationRequest>(args).map(OperationPayload::OperationCancel)
        }
        "events_subscribe" => {
            args.entry("after_sequence").or_insert(Value::Null);
            decode::<EventsSubscribeRequest>(args).map(OperationPayload::EventsSubscribe)
        }
        "automation_attach" => {
            decode::<AutomationAttachRequest>(args).map(OperationPayload::AutomationAttach)
        }
        "updates_check" => {
            args.entry("package_digest").or_insert(Value::Null);
            decode::<UpdateSelection>(args).map(OperationPayload::UpdatesCheck)
        }
        "updates_apply" => {
            args.entry("package_digest").or_insert(Value::Null);
            decode::<UpdateSelection>(args).map(OperationPayload::UpdatesApply)
        }
        "updates_rollback" => {
            decode::<UpdateSelection>(args).map(OperationPayload::UpdatesRollback)
        }
        "updates_policy_set" => {
            decode::<UpdatePolicyRequest>(args).map(OperationPayload::UpdatesPolicySet)
        }
        "theme_set" => {
            args.entry("profile_id").or_insert(Value::Null);
            decode::<ThemeSetRequest>(args).map(OperationPayload::ThemeSet)
        }
        "diagnostics_collect" => {
            decode::<EmptyRequest>(args).map(OperationPayload::DiagnosticsCollect)
        }
        _ => Err(Failure::unavailable("Unknown MCP tool.")),
    }
}

fn decode<T: DeserializeOwned>(args: &Map<String, Value>) -> Result<T, Failure> {
    serde_json::from_value(Value::Object(args.clone()))
        .map_err(|_| Failure::invalid("Tool arguments do not match the operation contract."))
}

fn required_path(args: &Map<String, Value>, key: &str) -> Result<PathBuf, Failure> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Failure::invalid("Missing required path argument."))
}

fn optional_path(args: &Map<String, Value>, key: &str) -> Option<PathBuf> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn optional_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, Failure> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(val)) => Ok(*val),
        Some(_) => Err(Failure::invalid("Expected a boolean argument.")),
    }
}

fn parse_components(args: &Map<String, Value>) -> Result<Vec<InstallComponent>, Failure> {
    let Some(value) = args.get("components") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(Failure::invalid("components must be an array of strings."));
    };
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let component: InstallComponent = serde_json::from_value(item.clone())
            .map_err(|_| Failure::invalid("Unknown install component."))?;
        result.push(component);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_payload_and_helpers_cover_mcp_contract_branches() {
        let uuid = "19246c44-de2f-49f8-8d6a-bf033fcfe361";
        let mut empty = Map::new();
        assert!(build_payload("engines_list", &mut empty).is_ok());
        assert!(build_payload("cache_inspect", &mut empty).is_ok());
        assert!(build_payload("diagnostics_collect", &mut empty).is_ok());
        assert!(build_payload("unknown_tool_xyz", &mut empty).is_err());

        let mut purge = Map::new();
        assert!(build_payload("cache_purge", &mut purge).is_ok());
        assert_eq!(purge.get("dry_run"), Some(&Value::Bool(false)));

        let mut sess_list = Map::new();
        assert!(build_payload("session_list", &mut sess_list).is_ok());

        let mut events = Map::from_iter([("stream_id".to_owned(), json!("default"))]);
        assert!(build_payload("events_subscribe", &mut events).is_ok());

        let mut sess_get = Map::from_iter([("session_id".to_owned(), json!(uuid))]);
        assert!(build_payload("session_get", &mut sess_get).is_ok());
        let mut sess_detach = Map::from_iter([("session_id".to_owned(), json!(uuid))]);
        assert!(build_payload("session_detach", &mut sess_detach).is_ok());
        let mut sess_attach = Map::from_iter([("session_id".to_owned(), json!(uuid))]);
        assert!(build_payload("session_attach", &mut sess_attach).is_ok());
        let mut sess_stop = Map::from_iter([("session_id".to_owned(), json!(uuid))]);
        assert!(build_payload("session_stop", &mut sess_stop).is_ok());

        let mut op_get = Map::from_iter([("operation_id".to_owned(), json!(uuid))]);
        assert!(build_payload("operation_get", &mut op_get).is_ok());
        let mut op_cancel = Map::from_iter([("operation_id".to_owned(), json!(uuid))]);
        assert!(build_payload("operation_cancel", &mut op_cancel).is_ok());

        let mut prof_inspect = Map::from_iter([("profile_id".to_owned(), json!(uuid))]);
        assert!(build_payload("profile_inspect", &mut prof_inspect).is_ok());
        let mut prof_snap = Map::from_iter([("profile_id".to_owned(), json!(uuid))]);
        assert!(build_payload("profile_snapshot", &mut prof_snap).is_ok());

        let mut bad_bool = Map::from_iter([("dry_run".to_owned(), json!("yes"))]);
        assert!(optional_bool(&bad_bool, "dry_run", false).is_err());
        bad_bool.insert("dry_run".to_owned(), json!(true));
        assert_eq!(optional_bool(&bad_bool, "dry_run", false).ok(), Some(true));
        assert_eq!(optional_bool(&Map::new(), "dry_run", true).ok(), Some(true));

        let empty_path = Map::from_iter([("p".to_owned(), json!(""))]);
        assert!(required_path(&empty_path, "p").is_err());
        assert!(optional_path(&empty_path, "p").is_none());
        let good_path = Map::from_iter([("p".to_owned(), json!("/tmp/x"))]);
        assert_eq!(
            required_path(&good_path, "p").ok(),
            Some(PathBuf::from("/tmp/x"))
        );
        assert_eq!(
            optional_path(&good_path, "p"),
            Some(PathBuf::from("/tmp/x"))
        );

        let bad_comps = Map::from_iter([("components".to_owned(), json!("cli"))]);
        assert!(parse_components(&bad_comps).is_err());
        let unknown_comp = Map::from_iter([("components".to_owned(), json!(["bogus"]))]);
        assert!(parse_components(&unknown_comp).is_err());
        assert!(parse_components(&Map::new()).is_ok());

        assert!(run_install_repair(Map::new()).is_err());
        assert!(run_install_uninstall(Map::new()).is_err());
    }
}
