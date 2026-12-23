//! Pure-Rust stdio JSON-RPC 2.0 MCP server (`2026-07-28` + `2025-11-25`).
//!
//! Stdout carries only newline-delimited UTF-8 JSON-RPC messages. All diagnostics
//! go strictly to stderr and the optional per-run log file.

mod dispatch;
mod protocol;
mod tools;

#[cfg(test)]
mod tests;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use crate::logging::{FileLogger, LogLevel, LogRecord};
use crate::output::{EXIT_OK, EXIT_RUNTIME_ERROR};

pub use protocol::handle_line;
pub use tools::{MCP_TOOL_NAMES, ToolDefinition, tool_definitions};

/// Hard per-line frame ceiling (1 MiB) matching the NCB-2 IPC limit.
pub const MAX_LINE_BYTES: usize = 1_048_576;

/// Shared runtime configuration for MCP tool execution.
#[derive(Debug, Clone, Default)]
pub struct McpContext {
    pub endpoint: Option<String>,
    pub auth_token: Option<String>,
    pub package_root: Option<PathBuf>,
}

/// Result of reading one bounded UTF-8 newline-delimited frame.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LineRead {
    Eof,
    Line(String),
    TooLarge,
}

/// Read a single line up to `max_bytes`, discarding any overflow until the next newline.
pub(crate) fn read_bounded_line(
    reader: &mut impl BufRead,
    max_bytes: usize,
) -> io::Result<LineRead> {
    let mut buf = Vec::new();
    let mut overflowed = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if overflowed {
                return Ok(LineRead::TooLarge);
            }
            if buf.is_empty() {
                return Ok(LineRead::Eof);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if !overflowed {
                if buf.len().saturating_add(pos) > max_bytes {
                    overflowed = true;
                } else {
                    buf.extend_from_slice(&available[..pos]);
                }
            }
            reader.consume(pos + 1);
            break;
        }
        let len = available.len();
        if !overflowed {
            if buf.len().saturating_add(len) > max_bytes {
                buf.clear();
                overflowed = true;
            } else {
                buf.extend_from_slice(available);
            }
        }
        reader.consume(len);
    }
    if overflowed {
        return Ok(LineRead::TooLarge);
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(LineRead::Line)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "MCP input line is not UTF-8."))
}

/// Serve JSON-RPC 2.0 MCP requests over stdin/stdout until EOF.
pub fn run_stdio(
    endpoint: Option<String>,
    auth_token: Option<String>,
    package_root: Option<PathBuf>,
    logger: &mut FileLogger,
    stderr: &mut dyn Write,
) -> u8 {
    let ctx = McpContext {
        endpoint,
        auth_token,
        package_root,
    };
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout().lock();
    serve_reader_writer(&mut reader, &mut stdout, &ctx, logger, stderr)
}

pub(crate) fn serve_reader_writer(
    reader: &mut impl BufRead,
    stdout: &mut dyn Write,
    ctx: &McpContext,
    logger: &mut FileLogger,
    stderr: &mut dyn Write,
) -> u8 {
    let _ = logger.write(
        &LogRecord::new(LogLevel::Info, "mcp", "Started stdio MCP server."),
        stderr,
    );
    loop {
        let frame = match read_bounded_line(reader, MAX_LINE_BYTES) {
            Ok(LineRead::Eof) => break,
            Ok(LineRead::Line(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                line
            }
            Ok(LineRead::TooLarge) => {
                let _ = logger.write(
                    &LogRecord::new(
                        LogLevel::Warning,
                        "mcp",
                        "Rejected oversized MCP request frame (> 1 MiB).",
                    ),
                    stderr,
                );
                let reply = protocol::error_response_json(
                    serde_json::Value::Null,
                    protocol::INVALID_REQUEST,
                    "Request line exceeds the 1 MiB frame limit.",
                );
                if write_frame(stdout, &reply).is_err() {
                    return EXIT_RUNTIME_ERROR;
                }
                continue;
            }
            Err(_) => {
                let _ = logger.write(
                    &LogRecord::new(
                        LogLevel::Error,
                        "mcp",
                        "Failed to read UTF-8 MCP input line.",
                    ),
                    stderr,
                );
                let reply = protocol::error_response_json(
                    serde_json::Value::Null,
                    protocol::PARSE_ERROR,
                    "Invalid UTF-8 input frame.",
                );
                if write_frame(stdout, &reply).is_err() {
                    return EXIT_RUNTIME_ERROR;
                }
                continue;
            }
        };
        if let Some(reply) = handle_line(&frame, ctx)
            && write_frame(stdout, &reply).is_err()
        {
            let _ = logger.write(
                &LogRecord::new(LogLevel::Error, "mcp", "Failed to write MCP stdout frame."),
                stderr,
            );
            return EXIT_RUNTIME_ERROR;
        }
    }
    let _ = logger.write(
        &LogRecord::new(LogLevel::Info, "mcp", "Stopped stdio MCP server on EOF."),
        stderr,
    );
    EXIT_OK
}

fn write_frame(stdout: &mut dyn Write, line: &str) -> io::Result<()> {
    stdout.write_all(line.as_bytes())?;
    stdout.write_all(b"\n")?;
    stdout.flush()
}
