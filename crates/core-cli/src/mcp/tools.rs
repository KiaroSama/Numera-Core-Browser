//! Declarative sorted MCP tool catalog covering all local and NCB-2 operations.

use serde::Serialize;
use serde_json::{Value, json};

/// Deterministic sorted list of all exported MCP tool names (35 tools).
/// Covers 8 offline CLI operations plus all 27 non-handshake NCB-2 operations.
pub const MCP_TOOL_NAMES: &[&str] = &[
    "automation_attach",
    "cache_inspect",
    "cache_purge",
    "capabilities_get",
    "device_inspect",
    "device_list",
    "diagnostics_collect",
    "doctor",
    "donate_info",
    "engines_install",
    "engines_list",
    "engines_remove",
    "engines_verify",
    "events_subscribe",
    "install_plan",
    "install_repair",
    "install_uninstall",
    "launch_plan",
    "media_inventory",
    "operation_cancel",
    "operation_get",
    "profile_inspect",
    "profile_register",
    "profile_snapshot",
    "session_attach",
    "session_detach",
    "session_get",
    "session_launch",
    "session_list",
    "session_stop",
    "theme_set",
    "updates_apply",
    "updates_check",
    "updates_policy_set",
    "updates_rollback",
];

/// Wire metadata returned by `tools/list`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

fn empty_object_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

fn package_digest_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "package_digest": { "type": "string", "description": "SHA-256 package digest." }
        },
        "required": ["package_digest"],
        "additionalProperties": false
    })
}

fn profile_id_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "profile_id": { "type": "string", "description": "Profile identifier." }
        },
        "required": ["profile_id"],
        "additionalProperties": false
    })
}

fn session_id_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "session_id": { "type": "string", "description": "Session identifier." }
        },
        "required": ["session_id"],
        "additionalProperties": false
    })
}

fn operation_id_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operation_id": { "type": "string", "description": "Operation identifier." }
        },
        "required": ["operation_id"],
        "additionalProperties": false
    })
}

fn update_selection_schema(require_digest: bool) -> Value {
    let required = if require_digest {
        json!(["engine_family", "package_digest"])
    } else {
        json!(["engine_family"])
    };
    json!({
        "type": "object",
        "properties": {
            "engine_family": { "type": "string", "enum": ["chromium", "firefox"] },
            "package_digest": { "type": ["string", "null"] }
        },
        "required": required,
        "additionalProperties": false
    })
}

fn open_object_schema(description: &str, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "description": description,
        "required": required,
        "additionalProperties": true
    })
}

/// Build the deterministic sorted catalog matching `MCP_TOOL_NAMES` exactly.
#[must_use]
pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "automation_attach",
            description: "Attach an authorized automation client to a running session (NCB-2 automation.attach).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "protocol": { "type": "string" },
                    "client_version": { "type": "string" },
                    "access_scope": { "type": "string" }
                },
                "required": ["session_id", "protocol", "client_version", "access_scope"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "cache_inspect",
            description: "Inspect reclaimable cache bytes across safe allowlisted categories without deleting files.",
            input_schema: empty_object_schema(),
        },
        ToolDefinition {
            name: "cache_purge",
            description: "Purge selected allowlisted cache categories while skipping active profile leases. Set dry_run=true to preview.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "categories": {
                        "type": ["array", "null"],
                        "items": {
                            "type": "string",
                            "enum": [
                                "staged_old_packages",
                                "stale_downloads",
                                "temp_scratch",
                                "old_logs",
                                "orphaned_snapshots"
                            ]
                        }
                    },
                    "dry_run": { "type": "boolean", "default": false }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "capabilities_get",
            description: "Query engine and host capabilities via NCB-2 capabilities.get.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "engine_family": { "type": "string", "enum": ["chromium", "firefox"] },
                    "package_digest": { "type": ["string", "null"] },
                    "host_platform": { "type": "string" },
                    "device_mode": { "type": "string" },
                    "transport": { "type": "string" }
                },
                "required": ["engine_family", "host_platform", "device_mode", "transport"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "device_inspect",
            description: "Resolve one OS or mobile device simulation preset against Chromium or Firefox with honest capability disclosures.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "preset_id": { "type": "string" },
                    "engine": { "type": "string", "enum": ["chromium", "firefox"], "default": "chromium" },
                    "orientation": { "type": ["string", "null"], "enum": ["portrait", "landscape", null] },
                    "strictness": { "type": "string", "enum": ["strict", "testing_only"], "default": "testing_only" }
                },
                "required": ["preset_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "device_list",
            description: "List available OS and mobile simulation presets across Windows, Linux, macOS, Android, and iPhone (iOS) offline.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "os": { "type": ["string", "null"], "enum": ["windows", "linux", "macos", "android", "ios", null] }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "diagnostics_collect",
            description: "Collect sanitized daemon diagnostics via NCB-2 diagnostics.collect.",
            input_schema: empty_object_schema(),
        },
        ToolDefinition {
            name: "doctor",
            description: "Inspect CLI health, host hints, device catalog (8 presets across 5 OS families), v0.6.0 identity parity surfaces, and engine presence offline.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "package_root": { "type": "string", "description": "Optional package directory to inspect." }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "donate_info",
            description: "Return project links and authorized donation wallets offline.",
            input_schema: empty_object_schema(),
        },
        ToolDefinition {
            name: "engines_install",
            description: "Install an engine package by digest via NCB-2 engines.install.",
            input_schema: package_digest_schema(),
        },
        ToolDefinition {
            name: "engines_list",
            description: "List registered engine packages via NCB-2 engines.list.",
            input_schema: empty_object_schema(),
        },
        ToolDefinition {
            name: "engines_remove",
            description: "Remove an engine package by digest via NCB-2 engines.remove.",
            input_schema: package_digest_schema(),
        },
        ToolDefinition {
            name: "engines_verify",
            description: "Verify provenance and integrity of an engine package via NCB-2 engines.verify.",
            input_schema: package_digest_schema(),
        },
        ToolDefinition {
            name: "events_subscribe",
            description: "Subscribe to daemon events starting after an optional sequence number.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "stream_id": { "type": "string" },
                    "after_sequence": { "type": ["integer", "null"], "minimum": 0 }
                },
                "required": ["stream_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "install_plan",
            description: "Build an offline installation plan without modifying disk.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "components": {
                        "type": "array",
                        "items": { "type": "string", "enum": ["cli", "gui", "chromium", "firefox"] }
                    },
                    "install_dir": { "type": "string" },
                    "data_root": { "type": ["string", "null"] },
                    "portable": { "type": "boolean", "default": false },
                    "offline_bundle": { "type": ["string", "null"] }
                },
                "required": ["install_dir"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "install_repair",
            description: "Restore managed component files without changing profile data.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "install_dir": { "type": "string" },
                    "data_root": { "type": "string" },
                    "offline_bundle": { "type": ["string", "null"] }
                },
                "required": ["install_dir", "data_root"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "install_uninstall",
            description: "Remove managed component files; preserves profile data unless purge_data=true.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "install_dir": { "type": "string" },
                    "data_root": { "type": "string" },
                    "purge_data": { "type": "boolean", "default": false }
                },
                "required": ["install_dir", "data_root"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "launch_plan",
            description: "Compute a verified launch plan for a LaunchSnapshot including v0.6.0 identity parity fields (http_client_hints, webgl_params, audio_profile, media_codecs, battery, network_info, match_media, screen_orientation, webrtc_public_ip, client_rects_noise, system_ui_font, webauthn_uvpaa, bluetooth_available, storage_quota_mib, line_break_style, emoji_fallback_font, headless_window_frame, telemetry_disabled).",
            input_schema: open_object_schema(
                "NCB-2 LaunchSnapshot object.",
                &[
                    "profile_id",
                    "launch_id",
                    "idempotency_key",
                    "authority_ref",
                    "engine",
                ],
            ),
        },
        ToolDefinition {
            name: "media_inventory",
            description: "Report codec policy or inspect provenance of a local extension file or directory.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "extension": { "type": "string", "description": "Optional path to an extension file or directory." }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "operation_cancel",
            description: "Cancel an in-flight daemon operation via NCB-2 operation.cancel.",
            input_schema: operation_id_schema(),
        },
        ToolDefinition {
            name: "operation_get",
            description: "Inspect status of a daemon operation via NCB-2 operation.get.",
            input_schema: operation_id_schema(),
        },
        ToolDefinition {
            name: "profile_inspect",
            description: "Inspect a registered browser profile via NCB-2 profile.inspect.",
            input_schema: profile_id_schema(),
        },
        ToolDefinition {
            name: "profile_register",
            description: "Register a browser profile with its resource grant via NCB-2 profile.register.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "resource_grant": { "type": "string" }
                },
                "required": ["profile_id", "resource_grant"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "profile_snapshot",
            description: "Snapshot a stopped profile via NCB-2 profile.snapshot.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "consistency_policy": { "type": "string", "default": "stopped_only" }
                },
                "required": ["profile_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "session_attach",
            description: "Attach to an active session via NCB-2 session.attach.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "mode": { "type": "string", "default": "observe" }
                },
                "required": ["session_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "session_detach",
            description: "Detach from an active session via NCB-2 session.detach.",
            input_schema: session_id_schema(),
        },
        ToolDefinition {
            name: "session_get",
            description: "Fetch metadata for a browser session via NCB-2 session.get.",
            input_schema: session_id_schema(),
        },
        ToolDefinition {
            name: "session_launch",
            description: "Launch a browser session from a verified snapshot and plan_digest (NCB-2 session.launch).",
            input_schema: open_object_schema(
                "NCB-2 SessionLaunchRequest containing snapshot and plan_digest.",
                &["snapshot", "plan_digest"],
            ),
        },
        ToolDefinition {
            name: "session_list",
            description: "List sessions, optionally filtered by profile_id (NCB-2 session.list).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": ["string", "null"] }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "session_stop",
            description: "Stop an active session gracefully via NCB-2 session.stop.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "stop_policy": { "type": "string", "default": "graceful" }
                },
                "required": ["session_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "theme_set",
            description: "Update launcher or profile ChromeTheme via NCB-2 theme.set.",
            input_schema: open_object_schema(
                "NCB-2 ThemeSetRequest containing theme and optional profile_id.",
                &["theme"],
            ),
        },
        ToolDefinition {
            name: "updates_apply",
            description: "Apply a verified engine update via NCB-2 updates.apply.",
            input_schema: update_selection_schema(false),
        },
        ToolDefinition {
            name: "updates_check",
            description: "Check signed update metadata for an engine family via NCB-2 updates.check.",
            input_schema: update_selection_schema(false),
        },
        ToolDefinition {
            name: "updates_policy_set",
            description: "Toggle automatic stable updates for an engine family (NCB-2 updates.policy.set).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "engine_family": { "type": "string", "enum": ["chromium", "firefox"] },
                    "automatic_updates": { "type": "boolean" }
                },
                "required": ["engine_family", "automatic_updates"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "updates_rollback",
            description: "Roll back an engine family to a previous verified digest (NCB-2 updates.rollback).",
            input_schema: update_selection_schema(true),
        },
    ]
}
