//! JSON-RPC 2.0 framing and MCP `2026-07-28` + `2025-11-25` method handlers.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::commands::BINARY_NAME;
use crate::commands::live::redact_credential;
use crate::mcp::{McpContext, dispatch, tools};

pub(crate) const PARSE_ERROR: i64 = -32_700;
pub(crate) const INVALID_REQUEST: i64 = -32_600;
pub(crate) const METHOD_NOT_FOUND: i64 = -32_601;
pub(crate) const INVALID_PARAMS: i64 = -32_602;
pub(crate) const INTERNAL_ERROR: i64 = -32_603;

const LATEST_PROTOCOL_VERSION: &str = "2026-07-28";
const COMPAT_PROTOCOL_VERSION: &str = "2025-11-25";

#[derive(Debug, Serialize)]
struct JsonRpcSuccess {
    jsonrpc: &'static str,
    id: Value,
    result: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcErrorBody<'a> {
    code: i64,
    message: &'a str,
}

#[derive(Debug, Serialize)]
struct JsonRpcFailure<'a> {
    jsonrpc: &'static str,
    id: Value,
    error: JsonRpcErrorBody<'a>,
}

/// Process a single JSON-RPC 2.0 line and return an optional single-line JSON response.
/// Notifications return `None`.
#[must_use]
pub fn handle_line(line: &str, ctx: &McpContext) -> Option<String> {
    let raw: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => {
            return Some(error_response_json(
                Value::Null,
                PARSE_ERROR,
                "Parse error.",
            ));
        }
    };
    let Some(obj) = raw.as_object() else {
        return Some(error_response_json(
            Value::Null,
            INVALID_REQUEST,
            "Request must be a JSON object.",
        ));
    };
    let jsonrpc = obj.get("jsonrpc").and_then(Value::as_str);
    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    if has_id && !valid_id(&id) {
        return Some(error_response_json(
            Value::Null,
            INVALID_REQUEST,
            "Request id must be a string, number, or null.",
        ));
    }
    if jsonrpc != Some("2.0") {
        return Some(error_response_json(
            id,
            INVALID_REQUEST,
            "Missing or unsupported jsonrpc version.",
        ));
    }
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Some(error_response_json(
            id,
            INVALID_REQUEST,
            "Request method must be a string.",
        ));
    };
    if method.is_empty() {
        return Some(error_response_json(
            id,
            INVALID_REQUEST,
            "Request method must not be empty.",
        ));
    }

    // Notifications carry no `id` and never produce a response.
    if !has_id {
        return None;
    }

    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let response = match method {
        "server/discover" => ok_response(id, discover_result()),
        "initialize" => ok_response(id, initialize_result()),
        "ping" => ok_response(id, json!({})),
        "tools/list" => ok_response(id, json!({ "tools": tools::tool_definitions() })),
        "tools/call" => handle_tool_call(id, params, ctx),
        _ => error_response_json(id, METHOD_NOT_FOUND, "Method not found."),
    };
    Some(response)
}

fn valid_id(id: &Value) -> bool {
    id.is_string() || id.is_number() || id.is_null()
}

fn discover_result() -> Value {
    json!({
        "supportedVersions": [LATEST_PROTOCOL_VERSION, COMPAT_PROTOCOL_VERSION],
        "serverInfo": {
            "name": BINARY_NAME,
            "version": env!("CARGO_PKG_VERSION"),
        },
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        }
    })
}

fn initialize_result() -> Value {
    json!({
        "protocolVersion": COMPAT_PROTOCOL_VERSION,
        "serverInfo": {
            "name": BINARY_NAME,
            "version": env!("CARGO_PKG_VERSION"),
        },
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        }
    })
}

fn handle_tool_call(id: Value, params: Value, ctx: &McpContext) -> String {
    let Some(map) = params.as_object() else {
        return error_response_json(id, INVALID_PARAMS, "tools/call params must be an object.");
    };
    let Some(name) = map
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return error_response_json(id, INVALID_PARAMS, "Missing or invalid tool name.");
    };
    if !tools::MCP_TOOL_NAMES.contains(&name) {
        return error_response_json(id, INVALID_PARAMS, "Unknown tool name.");
    }
    let arguments = match map.get("arguments") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(args)) => args.clone(),
        Some(_) => {
            return error_response_json(
                id,
                INVALID_PARAMS,
                "Tool arguments must be a JSON object.",
            );
        }
    };

    let (mut payload, is_error) = match dispatch::call_tool(name, arguments, ctx) {
        Ok(value) => (value, false),
        Err(err) => (
            json!({
                "code": err.code,
                "tool": name,
                "message": err.message,
            }),
            true,
        ),
    };
    if let Some(token) = ctx.auth_token.as_deref() {
        redact_credential(&mut payload, token);
    }
    let text = match serde_json::to_string(&payload) {
        Ok(encoded) => encoded,
        Err(_) => {
            return error_response_json(id, INTERNAL_ERROR, "Could not encode tool response.");
        }
    };
    ok_response(
        id,
        json!({
            "resultType": "complete",
            "content": [{
                "type": "text",
                "text": text,
            }],
            "isError": is_error,
        }),
    )
}

fn ok_response(id: Value, result: Value) -> String {
    serde_json::to_string(&JsonRpcSuccess {
        jsonrpc: "2.0",
        id,
        result,
    })
    .unwrap_or_else(|_| error_response_json(Value::Null, INTERNAL_ERROR, "Serialization failed."))
}

pub(crate) fn error_response_json(id: Value, code: i64, message: &str) -> String {
    serde_json::to_string(&JsonRpcFailure {
        jsonrpc: "2.0",
        id,
        error: JsonRpcErrorBody { code, message },
    })
    .unwrap_or_else(|_| {
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32603,\"message\":\"Internal error.\"}}"
            .to_owned()
    })
}
