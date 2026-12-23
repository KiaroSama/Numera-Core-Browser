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

#[test]
fn offline_install_plan_and_validation_errors_via_mcp() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = McpContext::default();
    let temp = tempfile::tempdir()?;
    let install_dir = temp.path().join("install");
    let data_root = temp.path().join("data");

    let req = json!({
        "jsonrpc": "2.0",
        "id": 20,
        "method": "tools/call",
        "params": {
            "name": "install_plan",
            "arguments": {
                "components": ["cli", "gui"],
                "install_dir": install_dir.to_string_lossy(),
                "data_root": data_root.to_string_lossy(),
                "portable": true
            }
        }
    });
    let plan = call(&req.to_string(), &ctx)?;
    assert_eq!(plan["result"]["isError"], false);

    let missing_arg = call(
        r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"session_get","arguments":{}}}"#,
        &ctx,
    )?;
    assert!(missing_arg["error"]["code"] == -32_602 || missing_arg["result"]["isError"] == true);

    let daemon_tools = [
        "capabilities_get",
        "diagnostics_collect",
        "engines_list",
        "session_list",
        "cache_purge",
        "updates_check",
    ];
    for (idx, name) in daemon_tools.iter().enumerate() {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 30 + idx,
            "method": "tools/call",
            "params": { "name": name, "arguments": {} }
        });
        let resp = call(&req.to_string(), &ctx)?;
        assert_eq!(
            resp["result"]["isError"], true,
            "expected daemon error for {name}"
        );
    }
    Ok(())
}

#[test]
fn cli_local_dispatch_handles_offline_commands() -> Result<(), Box<dyn std::error::Error>> {
    use crate::commands::local;
    use crate::commands::types::Cli;
    use clap::Parser;

    let temp = tempfile::tempdir()?;
    let install_dir = temp.path().join("inst");
    let data_root = temp.path().join("data");

    let cli = Cli::try_parse_from([
        BINARY_NAME,
        "install",
        "plan",
        "--install-dir",
        &install_dir.to_string_lossy(),
        "--data-root",
        &data_root.to_string_lossy(),
        "--portable",
    ])?;
    match local::try_dispatch(cli.command) {
        local::LocalDispatch::Handled(Ok(value)) => {
            assert!(value.is_object());
        }
        _ => return Err("expected handled install plan".into()),
    }

    let missing = Cli::try_parse_from([BINARY_NAME, "install"])?;
    match local::try_dispatch(missing.command) {
        local::LocalDispatch::Handled(Err(_)) => {}
        _ => return Err("expected missing install-dir error".into()),
    }

    let media = Cli::try_parse_from([BINARY_NAME, "media-inventory"])?;
    match local::try_dispatch(media.command) {
        local::LocalDispatch::Handled(Ok(value)) => {
            assert!(value["open_codecs"].is_array());
        }
        _ => return Err("expected handled media-inventory".into()),
    }

    let cache = Cli::try_parse_from([BINARY_NAME, "cache", "purge", "--dry-run"])?;
    assert!(matches!(
        local::try_dispatch(cache.command),
        local::LocalDispatch::Remote(_)
    ));
    Ok(())
}

#[test]
fn serve_reader_writer_handles_framing_errors_and_eof() -> Result<(), Box<dyn std::error::Error>> {
    use crate::logging::FileLogger;
    use crate::mcp::{MAX_LINE_BYTES, serve_reader_writer};
    use crate::output::EXIT_OK;

    let temp = tempfile::tempdir()?;
    let mut logger = FileLogger::open_in_dir(temp.path(), BINARY_NAME);
    let mut stderr = Vec::new();
    let mut stdout = Vec::new();
    let ctx = McpContext::default();

    let mut payload = Vec::new();
    payload.extend_from_slice(b"\n   \n");
    payload.extend_from_slice(br#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#);
    payload.extend_from_slice(b"\n");
    payload.extend_from_slice(br#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}"#);
    payload.extend_from_slice(b"\n");
    payload.extend_from_slice(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    payload.extend_from_slice(b"\n");
    payload.extend_from_slice(br#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#);
    payload.extend_from_slice(b"\n");
    payload.extend_from_slice(b"\xff\xfe\n");
    payload.extend_from_slice(&vec![b'a'; MAX_LINE_BYTES + 16]);
    payload.push(b'\n');

    let mut reader = Cursor::new(payload);
    let code = serve_reader_writer(&mut reader, &mut stdout, &ctx, &mut logger, &mut stderr);
    assert_eq!(code, EXIT_OK);

    let out_text = String::from_utf8(stdout)?;
    let lines: Vec<Value> = out_text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[2]["id"], 3);
    assert_eq!(lines[3]["error"]["code"], -32_700);
    assert_eq!(lines[4]["error"]["code"], -32_600);

    // Exercise stdout write-failure paths cleanly.
    struct FailWriter;
    impl std::io::Write for FailWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut bad_out = FailWriter;
    assert_eq!(
        serve_reader_writer(
            &mut Cursor::new(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#.as_slice()),
            &mut bad_out,
            &ctx,
            &mut logger,
            &mut stderr,
        ),
        crate::output::EXIT_RUNTIME_ERROR
    );
    assert_eq!(
        serve_reader_writer(
            &mut Cursor::new(b"\xff\n".as_slice()),
            &mut bad_out,
            &ctx,
            &mut logger,
            &mut stderr,
        ),
        crate::output::EXIT_RUNTIME_ERROR
    );
    let mut huge = vec![b'x'; MAX_LINE_BYTES + 4];
    huge.push(b'\n');
    assert_eq!(
        serve_reader_writer(
            &mut Cursor::new(huge),
            &mut bad_out,
            &ctx,
            &mut logger,
            &mut stderr,
        ),
        crate::output::EXIT_RUNTIME_ERROR
    );
    // EOF mid-overflow and EOF mid-line without newline.
    let no_nl_big = vec![b'z'; 16];
    assert_eq!(
        read_bounded_line(&mut Cursor::new(no_nl_big), 8)?,
        LineRead::TooLarge
    );
    assert_eq!(
        read_bounded_line(&mut Cursor::new(b"hi\r\n".as_slice()), 16)?,
        LineRead::Line("hi".to_owned())
    );
    Ok(())
}
