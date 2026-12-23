//! Unit tests for MCP `2026-07-28` + `2025-11-25` stdio protocol and offline tools.

use std::io::Cursor;

use serde_json::{Value, json};

use crate::commands::BINARY_NAME;
use crate::mcp::{LineRead, MCP_TOOL_NAMES, McpContext, handle_line, read_bounded_line};

fn call(line: &str, ctx: &McpContext) -> Result<Value, Box<dyn std::error::Error>> {
    let reply = handle_line(line, ctx).ok_or("expected JSON-RPC response")?;
    Ok(serde_json::from_str(&reply)?)
}

#[test]
fn discover_initialize_ping_and_notifications() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = McpContext::default();

    let discover = call(
        r#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#,
        &ctx,
    )?;
    assert_eq!(discover["id"], 1);
    assert_eq!(
        discover["result"]["supportedVersions"],
        json!(["2026-07-28", "2025-11-25"])
    );
    assert_eq!(discover["result"]["serverInfo"]["name"], BINARY_NAME);

    let init = call(
        r#"{"jsonrpc":"2.0","id":"init-1","method":"initialize","params":{}}"#,
        &ctx,
    )?;
    assert_eq!(init["id"], "init-1");
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(init["result"]["serverInfo"]["name"], BINARY_NAME);
    assert!(init["result"]["capabilities"]["tools"].is_object());

    assert!(
        handle_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &ctx
        )
        .is_none()
    );
    assert!(
        handle_line(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#,
            &ctx
        )
        .is_none()
    );

    let ping = call(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#, &ctx)?;
    assert_eq!(ping["result"], json!({}));
    Ok(())
}

#[test]
fn tools_list_is_deterministic_sorted_and_matches_export() -> Result<(), Box<dyn std::error::Error>>
{
    let ctx = McpContext::default();
    let first = call(r#"{"jsonrpc":"2.0","id":10,"method":"tools/list"}"#, &ctx)?;
    let second = call(r#"{"jsonrpc":"2.0","id":11,"method":"tools/list"}"#, &ctx)?;
    assert_eq!(first["result"], second["result"]);

    let tools = first["result"]["tools"]
        .as_array()
        .ok_or("tools is not an array")?;
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names.len(), MCP_TOOL_NAMES.len());
    assert_eq!(names.as_slice(), MCP_TOOL_NAMES);

    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);

    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["description"].as_str().is_some_and(|d| !d.is_empty()));
    }
    Ok(())
}

#[test]
fn protocol_error_codes_match_json_rpc_2_0() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = McpContext::default();

    let parse_err = call("{not-valid-json", &ctx)?;
    assert_eq!(parse_err["error"]["code"], -32_700);
    assert!(parse_err["id"].is_null());

    let invalid_req = call(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#, &ctx)?;
    assert_eq!(invalid_req["error"]["code"], -32_600);

    let unknown_method = call(
        r#"{"jsonrpc":"2.0","id":3,"method":"does/not/exist"}"#,
        &ctx,
    )?;
    assert_eq!(unknown_method["error"]["code"], -32_601);

    let unknown_tool = call(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"missing_tool"}}"#,
        &ctx,
    )?;
    assert_eq!(unknown_tool["error"]["code"], -32_602);

    let bad_args = call(
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"doctor","arguments":[]}}"#,
        &ctx,
    )?;
    assert_eq!(bad_args["error"]["code"], -32_602);
    Ok(())
}

#[test]
fn offline_tools_and_unconfigured_daemon_errors() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = McpContext::default();

    let doc = call(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"doctor","arguments":{}}}"#,
        &ctx,
    )?;
    assert_eq!(doc["result"]["isError"], false);
    assert_eq!(doc["result"]["resultType"], "complete");
    let doc_text = doc["result"]["content"][0]["text"]
        .as_str()
        .ok_or("missing text content")?;
    let doc_json: Value = serde_json::from_str(doc_text)?;
    assert_eq!(doc_json["cli_status"], "ok");

    let donate = call(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"donate_info"}}"#,
        &ctx,
    )?;
    assert_eq!(donate["result"]["isError"], false);
    let donate_json: Value = serde_json::from_str(
        donate["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing text content")?,
    )?;
    assert_eq!(donate_json["wallets"].as_array().map(Vec::len), Some(8));

    let media = call(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"media_inventory"}}"#,
        &ctx,
    )?;
    assert_eq!(media["result"]["isError"], false);
    let media_json: Value = serde_json::from_str(
        media["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing text content")?,
    )?;
    assert!(media_json["open_codecs"].is_array());

    let daemon_err = call(
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"cache_inspect"}}"#,
        &ctx,
    )?;
    assert_eq!(daemon_err["result"]["isError"], true);
    Ok(())
}

#[test]
fn bounded_line_reader_rejects_oversized_frame_safely() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = Cursor::new(b"0123456789\n{\"ok\":true}\n".to_vec());
    assert_eq!(read_bounded_line(&mut input, 8)?, LineRead::TooLarge);
    assert_eq!(
        read_bounded_line(&mut input, 32)?,
        LineRead::Line("{\"ok\":true}".to_owned())
    );
    assert_eq!(read_bounded_line(&mut input, 32)?, LineRead::Eof);
    Ok(())
}
