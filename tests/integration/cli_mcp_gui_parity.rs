//! Automated 3-surface parity check across NCB-2 wire ops, CLI commands, MCP tools, and GUI actions.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

use core_cli::commands::{BINARY_NAME, CLI_COMMANDS};
use core_cli::mcp::{MCP_TOOL_NAMES, tool_definitions};
use core_contracts::OperationName;
use core_gui::FocusTarget;

type TestResult = Result<(), Box<dyn Error>>;

const ALL_OPERATIONS: &[OperationName] = &[
    OperationName::Hello,
    OperationName::CapabilitiesGet,
    OperationName::EnginesList,
    OperationName::EnginesVerify,
    OperationName::EnginesInstall,
    OperationName::EnginesRemove,
    OperationName::ProfileRegister,
    OperationName::ProfileInspect,
    OperationName::ProfileSnapshot,
    OperationName::LaunchPlan,
    OperationName::SessionLaunch,
    OperationName::SessionGet,
    OperationName::SessionList,
    OperationName::SessionAttach,
    OperationName::SessionDetach,
    OperationName::SessionStop,
    OperationName::OperationGet,
    OperationName::OperationCancel,
    OperationName::EventsSubscribe,
    OperationName::AutomationAttach,
    OperationName::UpdatesCheck,
    OperationName::UpdatesApply,
    OperationName::UpdatesRollback,
    OperationName::UpdatesPolicySet,
    OperationName::ThemeSet,
    OperationName::DiagnosticsCollect,
    OperationName::CacheInspect,
    OperationName::CachePurge,
];

const ROADMAP_CLI_COMMANDS: &[&str] = &[
    "doctor",
    "daemon run",
    "engines list",
    "engines verify",
    "engines install",
    "engines remove",
    "profile register",
    "profile inspect",
    "profile snapshot",
    "launch plan",
    "session launch",
    "session get",
    "session list",
    "session attach",
    "session detach",
    "session stop",
    "operation get",
    "operation cancel",
    "events subscribe",
    "automation attach",
    "updates check",
    "updates apply",
    "updates policy set",
    "updates rollback",
    "theme set",
    "diagnostics collect",
    "install plan",
    "install repair",
    "install uninstall",
    "media-inventory",
    "donate",
    "cache inspect",
    "cache purge",
    "device list",
    "device inspect",
    "mcp",
];

fn surfaces_for_operation(op: OperationName) -> Option<(&'static str, &'static str)> {
    match op {
        OperationName::Hello => None,
        OperationName::CapabilitiesGet => Some(("capabilities", "capabilities_get")),
        OperationName::EnginesList => Some(("engines list", "engines_list")),
        OperationName::EnginesVerify => Some(("engines verify", "engines_verify")),
        OperationName::EnginesInstall => Some(("engines install", "engines_install")),
        OperationName::EnginesRemove => Some(("engines remove", "engines_remove")),
        OperationName::ProfileRegister => Some(("profile register", "profile_register")),
        OperationName::ProfileInspect => Some(("profile inspect", "profile_inspect")),
        OperationName::ProfileSnapshot => Some(("profile snapshot", "profile_snapshot")),
        OperationName::LaunchPlan => Some(("launch plan", "launch_plan")),
        OperationName::SessionLaunch => Some(("session launch", "session_launch")),
        OperationName::SessionGet => Some(("session get", "session_get")),
        OperationName::SessionList => Some(("session list", "session_list")),
        OperationName::SessionAttach => Some(("session attach", "session_attach")),
        OperationName::SessionDetach => Some(("session detach", "session_detach")),
        OperationName::SessionStop => Some(("session stop", "session_stop")),
        OperationName::OperationGet => Some(("operation get", "operation_get")),
        OperationName::OperationCancel => Some(("operation cancel", "operation_cancel")),
        OperationName::EventsSubscribe => Some(("events subscribe", "events_subscribe")),
        OperationName::AutomationAttach => Some(("automation attach", "automation_attach")),
        OperationName::UpdatesCheck => Some(("updates check", "updates_check")),
        OperationName::UpdatesApply => Some(("updates apply", "updates_apply")),
        OperationName::UpdatesRollback => Some(("updates rollback", "updates_rollback")),
        OperationName::UpdatesPolicySet => Some(("updates policy set", "updates_policy_set")),
        OperationName::ThemeSet => Some(("theme set", "theme_set")),
        OperationName::DiagnosticsCollect => Some(("diagnostics collect", "diagnostics_collect")),
        OperationName::CacheInspect => Some(("cache inspect", "cache_inspect")),
        OperationName::CachePurge => Some(("cache purge", "cache_purge")),
    }
}

#[test]
fn ncb2_operations_map_one_to_one_to_cli_and_mcp() -> TestResult {
    assert_eq!(BINARY_NAME, "Numera-Browser-core-cli");
    assert_eq!(ALL_OPERATIONS.len(), 28);

    let cli_set: BTreeSet<&str> = CLI_COMMANDS.iter().copied().collect();
    let mcp_set: BTreeSet<&str> = MCP_TOOL_NAMES.iter().copied().collect();
    assert_eq!(mcp_set.len(), MCP_TOOL_NAMES.len(), "duplicate MCP tools");
    assert_eq!(cli_set.len(), CLI_COMMANDS.len(), "duplicate CLI commands");

    let mut mapped_mcp_tools = BTreeSet::new();
    for &op in ALL_OPERATIONS {
        if let Some((cli_cmd, mcp_tool)) = surfaces_for_operation(op) {
            assert!(
                cli_set.contains(cli_cmd),
                "NCB-2 op {op:?} missing CLI command '{cli_cmd}'"
            );
            assert!(
                mcp_set.contains(mcp_tool),
                "NCB-2 op {op:?} missing MCP tool '{mcp_tool}'"
            );
            assert!(
                mapped_mcp_tools.insert(mcp_tool),
                "MCP tool '{mcp_tool}' mapped more than once"
            );
        }
    }
    assert_eq!(mapped_mcp_tools.len(), 27);

    let offline_pairs = [
        ("device list", "device_list"),
        ("device inspect", "device_inspect"),
        ("doctor", "doctor"),
        ("donate", "donate_info"),
        ("install plan", "install_plan"),
        ("install repair", "install_repair"),
        ("install uninstall", "install_uninstall"),
        ("media-inventory", "media_inventory"),
    ];
    for (cli_cmd, mcp_tool) in offline_pairs {
        assert!(cli_set.contains(cli_cmd), "missing offline CLI '{cli_cmd}'");
        assert!(
            mcp_set.contains(mcp_tool),
            "missing offline MCP '{mcp_tool}'"
        );
    }

    let defs = tool_definitions();
    let def_names: Vec<&str> = defs.iter().map(|def| def.name).collect();
    assert_eq!(def_names.as_slice(), MCP_TOOL_NAMES);

    let report = core_cli::doctor::inspect(None);
    assert_eq!(report.identity_parity_surfaces.len(), 18);
    for surface in [
        "http_client_hints",
        "webgl_params",
        "audio_profile",
        "media_codecs",
        "battery",
        "network_info",
        "match_media",
        "screen_orientation",
        "webrtc_public_ip",
        "client_rects_noise",
        "system_ui_font",
        "webauthn_uvpaa",
        "bluetooth_available",
        "storage_quota_mib",
        "line_break_style",
        "emoji_fallback_font",
        "headless_window_frame",
        "telemetry_disabled",
    ] {
        assert!(
            report.identity_parity_surfaces.contains(&surface),
            "doctor missing identity parity surface '{surface}'"
        );
    }
    let launch_def = defs
        .iter()
        .find(|d| d.name == "launch_plan")
        .ok_or("missing launch_plan definition")?;
    assert!(launch_def.description.contains("http_client_hints"));
    assert!(launch_def.description.contains("screen_orientation"));
    assert!(launch_def.description.contains("webrtc_public_ip"));
    assert!(launch_def.description.contains("storage_quota_mib"));
    assert!(launch_def.description.contains("line_break_style"));
    assert!(launch_def.description.contains("telemetry_disabled"));
    Ok(())
}

#[test]
fn cli_covers_every_roadmap_command() {
    let cli_set: BTreeSet<&str> = CLI_COMMANDS.iter().copied().collect();
    for cmd in ROADMAP_CLI_COMMANDS {
        assert!(cli_set.contains(cmd), "CLI missing roadmap command '{cmd}'");
    }
}

#[test]
fn gui_covers_user_facing_non_automation_actions() -> TestResult {
    assert!(!FocusTarget::ALL.is_empty());

    let gui_src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/core-gui/src");
    let mut combined_enums = String::new();
    for entry in fs::read_dir(&gui_src_dir)? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            let content = fs::read_to_string(&path)?;
            if content.contains("pub enum LauncherMessage")
                || content.contains("pub enum FocusTarget")
            {
                combined_enums.push_str(&content);
                combined_enums.push('\n');
            }
        }
    }
    let lowered = combined_enums.to_ascii_lowercase();
    let required_categories: &[(&str, &[&str])] = &[
        ("profiles", &["profile"]),
        ("sessions_launch", &["launch"]),
        ("sessions_stop", &["stop"]),
        ("updates", &["update"]),
        (
            "cache_inspect",
            &[
                "inspectcache",
                "scancache",
                "refreshcache",
                "cacheinspect",
                "cachescan",
            ],
        ),
        (
            "cache_purge",
            &["purgecache", "cleancache", "cachepurge", "cacheclean"],
        ),
        ("theme", &["theme"]),
        ("diagnostics", &["diagnostics"]),
        ("donate", &["donate"]),
    ];
    for (category, needles) in required_categories {
        assert!(
            needles.iter().any(|needle| lowered.contains(needle)),
            "GUI FocusTarget/LauncherMessage missing user-facing category '{category}'"
        );
    }
    Ok(())
}
