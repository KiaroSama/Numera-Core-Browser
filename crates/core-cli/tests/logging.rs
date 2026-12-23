use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use core_cli::logging::{FileLogger, LogLevel, LogRecord, redact_secrets, write_diagnostic};
use jiff::Timestamp;
use serde_json::Value;

fn cli(logs: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_Numera-Browser-core-cli"));
    command.args(["--log-dir"]).arg(logs).stdin(Stdio::null());
    command
}

fn json(output: &Output) -> serde_json::Result<Value> {
    serde_json::from_slice(&output.stdout)
}

#[test]
fn json_stdout_is_clean() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let logs = temp.path().join("گزارش آزمایشی");
    let output = cli(&logs)
        .args(["doctor", "--json", "--verbose"])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("SESSIONNAME")
        .output()?;
    assert_eq!(output.status.code(), Some(0));
    let report = json(&output)?;
    assert_eq!(report["cli_status"], "ok");
    assert_eq!(report["browser_readiness"], "not_ready");
    assert_eq!(report["engines"]["chromium"]["status"], "not_installed");
    assert_eq!(report["engines"]["firefox"]["status"], "not_installed");
    assert_eq!(report["host"]["display_available"], false);
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("[DEBUG]"));
    assert!(stderr.contains("[INFO]"));
    let paths = fs::read_dir(logs)?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(paths.len(), 1);
    let path = paths[0].path();
    let name = paths[0].file_name();
    assert!(
        name.to_string_lossy()
            .starts_with("Numera-Browser-core-cli_")
    );
    assert!(name.to_string_lossy().ends_with("_UTC.log"));
    assert_eq!(fs::read_to_string(path)?, stderr);
    Ok(())
}

#[test]
fn redacts_synthetic_secrets_in_all_sinks() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let logs = temp.path().join("logs");
    let mut logger = FileLogger::open_in_dir(&logs, "Numera-Browser-core-cli");
    let sample = "PASSWORD=fixture-pw Proxy-Authorization: bAsIc fixture-basic";
    let tokens = [
        "fixture-pw",
        "fixture-basic",
        "fixture-token",
        "fixture-url-user",
        "fixture-url-password",
        "fixture-cookie",
        "fixture-secondary",
        "fixture-json",
        "fixture-map-value",
        "synthetic_secret_fixture",
        "fixture-nested",
    ];
    let timestamp: Timestamp = "2026-11-29T04:03:02Z".parse()?;
    let mut stderr = Vec::new();
    let mut direct = Vec::new();
    for level in [
        LogLevel::Debug,
        LogLevel::Info,
        LogLevel::Warning,
        LogLevel::Error,
    ] {
        let mut record = LogRecord::new(level, "TEST", sample);
        record.timestamp_utc = timestamp;
        record
            .fields
            .insert("header".into(), "Bearer fixture-token".into());
        record.fields.insert(
            "proxy".into(),
            "https://fixture-url-user:fixture-url-password@example.invalid".into(),
        );
        record.fields.insert(
            "cookies".into(),
            "Cookie: a=fixture-cookie; b=fixture-secondary".into(),
        );
        record.fields.insert(
            "payload".into(),
            r#"{"PaSsWoRd" : "fixture-json", "secret": {"value": "fixture-nested"}}"#.into(),
        );
        record
            .fields
            .insert("api_key".into(), "fixture-map-value".into());
        record
            .fields
            .insert("marker".into(), "synthetic_secret_fixture".into());
        logger.write(&record, &mut stderr)?;
        write_diagnostic(&record, &mut direct)?;
    }
    let path = logger
        .file_path()
        .ok_or("file logging was unexpectedly unavailable")?;
    let file = fs::read_to_string(path)?;
    let stderr = String::from_utf8(stderr)?;
    let direct = String::from_utf8(direct)?;
    let cli_output = cli(&logs)
        .args(["--json", "doctor", "--package-root"])
        .arg(temp.path().join("password=fixture-pw"))
        .env(
            "HTTP_PROXY",
            "https://fixture-url-user:fixture-url-password@example.invalid",
        )
        .output()?;
    assert_eq!(cli_output.status.code(), Some(0));
    assert_eq!(json(&cli_output)?["cli_status"], "ok");
    for sink in [
        &file[..],
        &stderr,
        &direct,
        &String::from_utf8(cli_output.stdout)?,
        &String::from_utf8(cli_output.stderr)?,
    ] {
        for token in tokens {
            assert!(
                !sink.contains(token),
                "a synthetic credential reached a sink"
            );
        }
    }
    for entry in fs::read_dir(&logs)? {
        let contents = fs::read_to_string(entry?.path())?;
        for token in tokens {
            assert!(
                !contents.contains(token),
                "a synthetic credential reached a log file"
            );
        }
    }
    for (line, level) in file.lines().zip(["DEBUG", "INFO", "WARNING", "ERROR"]) {
        assert!(line.starts_with(&format!("[2026-11-29 04:03:02 UTC] [{level}] [TEST] ")));
        assert!(line.contains("https://[REDACTED]@example.invalid"));
    }
    assert_eq!(file.lines().count(), 4);
    assert_eq!(file, stderr);
    assert_eq!(file, direct);
    Ok(())
}

#[test]
fn redactor_keeps_nonsensitive_text() {
    assert_eq!(
        redact_secrets("سلام passwd: 'two words' API_KEY=foo https://example.invalid/path?q=public"),
        "سلام passwd: '[REDACTED]' API_KEY=[REDACTED] https://example.invalid/path?q=public"
    );
    assert_eq!(
        redact_secrets("Authorization: Bearer abc\r\n\tcontinued\r\nINFO next"),
        "Authorization: [REDACTED]\r\nINFO next"
    );
}

#[test]
fn redacts_quoted_cookie_headers_and_synthetic_assignments() {
    let input = "SYNTHETIC_SECRET=fixture-value\nSet-Cookie: \"a=fixture-first\"; b=fixture-second";
    let output = redact_secrets(input);
    for secret in ["fixture-value", "fixture-first", "fixture-second"] {
        assert!(!output.contains(secret));
    }
    assert!(output.contains("Set-Cookie: [REDACTED]"));
}

#[test]
fn log_collisions_keep_existing_files() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let now = Timestamp::now().as_second();
    for seconds in -10..=10 {
        let stamp = Timestamp::from_second(now + seconds)?;
        fs::write(
            temp.path().join(format!(
                "Numera-Browser-core-cli_{}_UTC.log",
                stamp.strftime("%Y-%m-%d_%H-%M-%S")
            )),
            "existing",
        )?;
    }
    let mut logger = FileLogger::open_in_dir(temp.path(), "Numera-Browser-core-cli");
    let record = LogRecord::new(LogLevel::Info, "TEST", "new message");
    logger.write(&record, &mut Vec::new())?;
    let path = logger
        .file_path()
        .ok_or("file logging was unexpectedly unavailable")?;
    let first_path = path.with_file_name(
        path.file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or("missing log filename")?
            .replace("_1.log", ".log"),
    );
    assert_ne!(path, first_path);
    assert_eq!(fs::read_to_string(first_path)?, "existing");
    assert!(fs::read_to_string(path)?.contains("new message"));
    Ok(())
}

#[test]
fn unavailable_log_directory_falls_back_to_stderr() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let blocked = temp.path().join("not a directory");
    fs::write(&blocked, "must not be overwritten")?;
    assert!(
        FileLogger::open_in_dir(&blocked, "Numera-Browser-core-cli")
            .file_path()
            .is_none()
    );
    let output = cli(&blocked).args(["--json", "doctor"]).output()?;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(json(&output)?["cli_status"], "ok");
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("[WARNING]"));
    assert!(stderr.contains("stderr only"));
    assert_eq!(fs::read_to_string(blocked)?, "must not be overwritten");
    Ok(())
}

#[test]
fn parse_errors_do_not_echo_arguments() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let logs = temp.path().join("logs");
    let output = cli(&logs)
        .args([
            "updates",
            "check",
            "--component",
            "unlabeled-fixture-credential",
        ])
        .output()?;
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr)?;
    assert_eq!(stderr.trim_end(), "InvalidValue --component");
    assert!(!logs.exists());
    Ok(())
}

#[test]
fn future_commands_return_unavailable() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let output = cli(temp.path())
        .args([
            "updates",
            "policy",
            "set",
            "--component",
            "chromium",
            "--auto-stable",
            "on",
            "--json",
        ])
        .output()?;
    assert_eq!(output.status.code(), Some(3));
    let report = json(&output)?;
    assert_eq!(report["error"]["code"], "unsupported_capability");
    assert_eq!(report["error"]["command"], "updates policy set");
    Ok(())
}

#[test]
fn explicit_package_root_is_inspected_without_claiming_readiness()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let logs = temp.path().join("logs");
    let root = temp.path().join("بسته آزمایشی");
    let probe = || {
        cli(&logs)
            .args(["--json", "doctor", "--package-root"])
            .arg(&root)
            .output()
    };
    let report = json(&probe()?)?;
    assert_eq!(report["package_root"], "absent");
    fs::write(&root, "not a directory")?;
    let report = json(&probe()?)?;
    assert_eq!(report["package_root"], "malformed");
    fs::remove_file(&root)?;
    fs::create_dir(&root)?;
    fs::write(root.join("manifest.json"), "{bad json")?;
    let report = json(&probe()?)?;
    assert_eq!(report["package_root"], "malformed");
    fs::write(
        root.join("manifest.json"),
        r#"{"engine_family":"firefox","package_id":"candidate","upstream_version":"1"}"#,
    )?;
    let report = json(&probe()?)?;
    assert_eq!(report["package_root"], "unverified");
    assert_eq!(report["browser_readiness"], "not_ready");
    assert_eq!(report["engines"]["firefox"]["status"], "not_installed");
    Ok(())
}
