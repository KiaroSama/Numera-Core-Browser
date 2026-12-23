use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

fn cli(log_dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_Numera-Browser-core-cli"));
    command
        .args(["--log-dir"])
        .arg(log_dir)
        .env_remove("NUMERA_CORE_ENDPOINT")
        .env_remove("NUMERA_CORE_AUTH_TOKEN")
        .stdin(Stdio::null());
    command
}

#[test]
fn auth_environment_value_is_hidden_in_help_and_unavailable_output()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let token = "fixture-credential-must-not-be-printed";
    let help = cli(temp.path())
        .env("NUMERA_CORE_AUTH_TOKEN", token)
        .args(["daemon", "start", "--help"])
        .output()?;
    assert_eq!(help.status.code(), Some(0));
    let help = String::from_utf8(help.stdout)?;
    assert!(help.contains("--auth-token"));
    assert!(help.contains("--endpoint"));
    assert!(help.contains("--db"));
    assert!(!help.contains(token));

    let result = cli(temp.path())
        .args(["--auth-token", token, "--json", "engines", "list"])
        .output()?;
    assert_eq!(result.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(report["error"]["code"], "unsupported_capability");
    assert!(!String::from_utf8(result.stdout)?.contains(token));
    assert!(!String::from_utf8(result.stderr)?.contains(token));
    for entry in std::fs::read_dir(temp.path())? {
        assert!(!std::fs::read_to_string(entry?.path())?.contains(token));
    }
    Ok(())
}

#[test]
fn unreachable_daemon_returns_unavailable_without_echoing_token()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    #[cfg(windows)]
    let endpoint = format!(r"\\.\pipe\numera-cli-test-{}", uuid::Uuid::new_v4());
    #[cfg(unix)]
    let endpoint = temp.path().join("missing.sock");
    let token = "fixture-credential-for-absent-daemon";
    let result = cli(temp.path())
        .env("NUMERA_CORE_ENDPOINT", endpoint)
        .env("NUMERA_CORE_AUTH_TOKEN", token)
        .args(["daemon", "status", "--json"])
        .output()?;
    assert_eq!(result.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(report["error"]["code"], "unsupported_capability");
    assert!(!String::from_utf8(result.stdout)?.contains(token));
    assert!(!String::from_utf8(result.stderr)?.contains(token));
    Ok(())
}
