//! Structured diagnostics with a single redaction boundary for every log sink.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::de::IgnoredAny;

const REDACTED: &str = "[REDACTED]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl LogLevel {
    const fn label(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug)]
pub struct LogRecord {
    pub timestamp_utc: Timestamp,
    pub level: LogLevel,
    pub component: String,
    pub message: String,
    pub fields: BTreeMap<String, String>,
}

impl LogRecord {
    #[must_use]
    pub fn new(level: LogLevel, component: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            timestamp_utc: Timestamp::now(),
            level,
            component: component.into(),
            message: message.into(),
            fields: BTreeMap::new(),
        }
    }
}

pub fn write_diagnostic(record: &LogRecord, sink: &mut dyn Write) -> io::Result<()> {
    sink.write_all(diagnostic_line(record).as_bytes())
}

fn diagnostic_line(record: &LogRecord) -> String {
    use std::fmt::Write as _;

    let mut line = format!(
        "[{} UTC] [{}] [{}] {}",
        record.timestamp_utc.strftime("%Y-%m-%d %H:%M:%S"),
        record.level.label(),
        safe_text(&record.component),
        safe_text(&record.message),
    );
    for (key, value) in &record.fields {
        let value = if sensitive_key(key.trim()) {
            REDACTED.to_owned()
        } else {
            safe_text(value)
        };
        let _ = write!(line, " {}={value}", safe_text(key));
    }
    line.push('\n');
    line
}

fn safe_text(input: &str) -> String {
    let sanitized = redact_secrets(input);
    if !sanitized.contains(char::is_control) {
        return sanitized;
    }
    let mut output = String::with_capacity(sanitized.len());
    for c in sanitized.chars() {
        if c.is_control() {
            output.extend(c.escape_debug());
        } else {
            output.push(c);
        }
    }
    output
}

/// A per-run diagnostic file with stderr fallback.
#[derive(Debug, Default)]
pub struct FileLogger {
    file: Option<(PathBuf, File)>,
}

impl FileLogger {
    /// Open a new log file, or use stderr only if the directory or file is unavailable.
    #[must_use]
    pub fn open_in_dir(log_dir: &Path, binary_name: &str) -> Self {
        if binary_name.is_empty()
            || !binary_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || fs::create_dir_all(log_dir).is_err()
        {
            return Self::default();
        }
        let now = Timestamp::now();
        let prefix = format!("{binary_name}_{}_UTC", now.strftime("%Y-%m-%d_%H-%M-%S"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        for suffix in 0..=u32::MAX {
            let name = if suffix == 0 {
                format!("{prefix}.log")
            } else {
                format!("{prefix}_{suffix}.log")
            };
            let path = log_dir.join(name);
            match options.open(&path) {
                Ok(file) => {
                    return Self {
                        file: Some((path, file)),
                    };
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => break,
            }
        }
        Self::default()
    }

    #[must_use]
    pub fn file_path(&self) -> Option<&Path> {
        self.file.as_ref().map(|(path, _)| path.as_path())
    }

    /// Write the same redacted record to stderr and, when available, the log file.
    pub fn write(&mut self, record: &LogRecord, stderr: &mut dyn Write) -> io::Result<()> {
        let line = diagnostic_line(record);
        let stderr_result = stderr.write_all(line.as_bytes());
        if let Some((_, file)) = &mut self.file
            && file
                .write_all(line.as_bytes())
                .and_then(|()| file.flush())
                .is_err()
        {
            self.file = None;
            write_diagnostic(
                &LogRecord::new(
                    LogLevel::Warning,
                    "logging",
                    "Could not write the log file; using stderr only.",
                ),
                stderr,
            )?;
        }
        stderr_result
    }
}

/// Mask known credential forms without sending the original text to any sink.
#[must_use]
pub fn redact_secrets(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(c) = input[cursor..].chars().next() {
        let rest = &input[cursor..];
        let at_boundary = cursor == 0 || !key_char(input.as_bytes()[cursor - 1]);
        if at_boundary && let Some((start, end)) = secret_span(rest) {
            output.push_str(&rest[..start]);
            output.push_str(REDACTED);
            cursor += end;
        } else if let Some(credentials) = url_credentials(rest) {
            output.push_str("://");
            output.push_str(REDACTED);
            cursor += 3 + credentials;
        } else {
            output.push(c);
            cursor += c.len_utf8();
        }
    }
    output
}

fn key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

fn sensitive_key(key: &str) -> bool {
    let key = key.strip_prefix("--").unwrap_or(key);
    [
        "password", "passwd", "secret", "token", "api_key", "api-key",
    ]
    .iter()
    .any(|name| key.eq_ignore_ascii_case(name))
        || is_header(key)
        || synthetic_marker(key)
}

fn synthetic_marker(key: &str) -> bool {
    key.get(..10).is_some_and(|prefix| {
        prefix.eq_ignore_ascii_case("synthetic_") || prefix.eq_ignore_ascii_case("synthetic-")
    })
}

fn is_header(key: &str) -> bool {
    [
        "cookie",
        "set-cookie",
        "authorization",
        "proxy-authorization",
    ]
    .iter()
    .any(|name| key.eq_ignore_ascii_case(name))
}

fn secret_span(input: &str) -> Option<(usize, usize)> {
    let quote = input.starts_with(['"', '\'']).then(|| input.as_bytes()[0]);
    let start = usize::from(quote.is_some());
    let end = start + input[start..].bytes().take_while(|b| key_char(*b)).count();
    let key = &input[start..end];
    if key.is_empty() {
        return None;
    }
    let key_is_quoted = quote.is_some_and(|q| input.as_bytes().get(end) == Some(&q));
    let after_key = &input[end + usize::from(key_is_quoted)..];
    if !key_is_quoted
        && matches!(after_key.as_bytes().first(), Some(b' ' | b'\t'))
        && (key.eq_ignore_ascii_case("bearer") || key.eq_ignore_ascii_case("basic"))
    {
        let value = trim_horizontal(after_key);
        return Some((
            input.len() - value.len(),
            input.len() - value.len() + bare_value_len(value),
        ));
    }
    if !sensitive_key(key) || (quote.is_some() && !key_is_quoted) {
        return None;
    }
    let delimiter = trim_horizontal(after_key);
    let Some(value) = delimiter.strip_prefix(['=', ':']) else {
        return synthetic_marker(key).then_some((start, end));
    };
    let value = trim_horizontal(value);
    let offset = input.len() - value.len();
    if is_header(key) && !key_is_quoted {
        return Some((offset, offset + header_len(value)));
    }
    if let Some(q) = value
        .as_bytes()
        .first()
        .copied()
        .filter(|q| matches!(q, b'"' | b'\''))
    {
        return Some((offset + 1, offset + quoted_end(value, q)));
    }
    if key_is_quoted && value.starts_with(['{', '[']) {
        let mut json = serde_json::Deserializer::from_str(value).into_iter::<IgnoredAny>();
        let length = if matches!(json.next(), Some(Ok(_))) {
            json.byte_offset()
        } else {
            value.len()
        };
        return Some((offset, offset + length));
    }
    Some((offset, offset + bare_value_len(value)))
}

fn trim_horizontal(input: &str) -> &str {
    input.trim_start_matches([' ', '\t'])
}

fn quoted_end(input: &str, quote: u8) -> usize {
    let mut escaped = false;
    for (index, byte) in input.bytes().enumerate().skip(1) {
        if !escaped && byte == quote {
            return index;
        }
        escaped = !escaped && byte == b'\\';
    }
    input.len()
}

fn bare_value_len(input: &str) -> usize {
    input
        .find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '&' | '}' | '>' | '"' | '\''))
        .unwrap_or(input.len())
}

fn header_len(input: &str) -> usize {
    let mut end = 0;
    for line in input.split_inclusive('\n') {
        if end > 0 && !line.starts_with([' ', '\t']) {
            break;
        }
        end += line.len();
    }
    input[..end].trim_end_matches(['\r', '\n']).len()
}

fn url_credentials(input: &str) -> Option<usize> {
    let after_scheme = input.strip_prefix("://")?;
    let authority_end = after_scheme
        .find(|c: char| {
            c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#' | '"' | '\'' | '<' | '>')
        })
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    authority.rfind('@').filter(|end| *end > 0)
}
