//! Unit tests for `commands::live` helpers, payload builders, exit codes, and redaction.

use std::path::PathBuf;

use clap::Parser;
use core_client::{CredentialRef, LocalEndpoint};
use core_domain::{EngineFamily, ErrorCode};
use serde_json::json;

use super::*;
use crate::commands::types::Cli;
use crate::output::{
    EXIT_AUTH_ERROR, EXIT_CANCELLED, EXIT_INVALID_INPUT, EXIT_OK, EXIT_RECONCILE_REQUIRED,
    EXIT_RUNTIME_ERROR, EXIT_UNAVAILABLE,
};

#[test]
fn exit_codes_and_failures_map_deterministically() {
    assert_eq!(
        exit_code(ErrorCode::InvalidConfiguration),
        EXIT_INVALID_INPUT
    );
    assert_eq!(
        exit_code(ErrorCode::IncompatibleProfileData),
        EXIT_INVALID_INPUT
    );
    assert_eq!(exit_code(ErrorCode::ProtocolMismatch), EXIT_UNAVAILABLE);
    assert_eq!(
        exit_code(ErrorCode::UnsupportedCapability),
        EXIT_UNAVAILABLE
    );
    assert_eq!(exit_code(ErrorCode::MissingPackage), EXIT_UNAVAILABLE);
    assert_eq!(exit_code(ErrorCode::IncompatibleEngine), EXIT_UNAVAILABLE);
    assert_eq!(exit_code(ErrorCode::AuthenticationFailed), EXIT_AUTH_ERROR);
    assert_eq!(exit_code(ErrorCode::AuthorizationDenied), EXIT_AUTH_ERROR);
    assert_eq!(exit_code(ErrorCode::OwnershipConflict), EXIT_RUNTIME_ERROR);
    assert_eq!(
        exit_code(ErrorCode::InsufficientResources),
        EXIT_RUNTIME_ERROR
    );
    assert_eq!(exit_code(ErrorCode::ProxyFailed), EXIT_RUNTIME_ERROR);
    assert_eq!(
        exit_code(ErrorCode::TlsValidationFailed),
        EXIT_RUNTIME_ERROR
    );
    assert_eq!(exit_code(ErrorCode::LaunchFailed), EXIT_RUNTIME_ERROR);
    assert_eq!(exit_code(ErrorCode::EventCursorExpired), EXIT_RUNTIME_ERROR);
    assert_eq!(exit_code(ErrorCode::RecoveryRequired), EXIT_RUNTIME_ERROR);
    assert_eq!(exit_code(ErrorCode::AdmissionTimeout), EXIT_CANCELLED);
    assert_eq!(exit_code(ErrorCode::Cancelled), EXIT_CANCELLED);
    assert_eq!(
        exit_code(ErrorCode::SignatureFailed),
        EXIT_RECONCILE_REQUIRED
    );
    assert_eq!(
        exit_code(ErrorCode::MetadataExpired),
        EXIT_RECONCILE_REQUIRED
    );
    assert_eq!(exit_code(ErrorCode::UpdateBlocked), EXIT_RECONCILE_REQUIRED);
    assert_eq!(
        exit_code(ErrorCode::OutcomeUnknown),
        EXIT_RECONCILE_REQUIRED
    );
    assert_eq!(EXIT_OK, 0);

    assert_eq!(
        Failure::invalid("bad").code,
        ErrorCode::InvalidConfiguration
    );
    assert_eq!(
        Failure::unavailable("down").code,
        ErrorCode::UnsupportedCapability
    );
    assert_eq!(
        Failure::remote(ErrorCode::Cancelled).code,
        ErrorCode::Cancelled
    );
}

#[test]
fn update_engine_redact_and_read_input_behave_safely() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        update_engine(Component::Chromium).ok(),
        Some(EngineFamily::Chromium)
    );
    assert_eq!(
        update_engine(Component::Firefox).ok(),
        Some(EngineFamily::Firefox)
    );
    assert!(update_engine(Component::Core).is_err());

    let mut value = json!({
        "token_val": "secret-xyz",
        "nested": ["prefix secret-xyz suffix", 42],
        "secret-xyz": true
    });
    redact_credential(&mut value, "secret-xyz");
    assert_eq!(value["token_val"], "[REDACTED]");
    assert_eq!(value["nested"][0], "prefix [REDACTED] suffix");
    assert_eq!(value["[REDACTED]"], true);

    let temp = tempfile::tempdir()?;
    let missing = temp.path().join("nope.json");
    assert!(read_input::<serde_json::Value>(&missing).is_err());

    let bad = temp.path().join("bad.json");
    std::fs::write(&bad, "{not-json")?;
    assert!(read_input::<serde_json::Value>(&bad).is_err());

    let good = temp.path().join("good.json");
    std::fs::write(&good, r#"{"ok":true}"#)?;
    assert_eq!(
        read_input::<serde_json::Value>(&good).ok(),
        Some(json!({"ok": true}))
    );
    Ok(())
}

#[test]
fn payload_builders_cover_cli_subcommands() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let json_file = temp.path().join("obj.json");
    std::fs::write(
        &json_file,
        r#"{"profile_id":"19246c44-de2f-49f8-8d6a-bf033fcfe361","resource_grant":"g"}"#,
    )?;
    let endpoint = LocalEndpoint::new(if cfg!(windows) {
        r"\\.\pipe\numera-cli-unit-test".to_owned()
    } else {
        temp.path().join("d.sock").to_string_lossy().into_owned()
    });
    let credential = CredentialRef::new("fixture-cli-token-for-payload-tests".to_owned())?;

    let cases: &[&[&str]] = &[
        &["Numera-Browser-core-cli", "engines", "list"],
        &["Numera-Browser-core-cli", "session", "list"],
        &["Numera-Browser-core-cli", "cache", "inspect"],
        &["Numera-Browser-core-cli", "cache", "purge", "--dry-run"],
        &[
            "Numera-Browser-core-cli",
            "session",
            "get",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "session",
            "attach",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "session",
            "detach",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "session",
            "stop",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "operation",
            "get",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "operation",
            "cancel",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &[
            "Numera-Browser-core-cli",
            "profile",
            "inspect",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &["Numera-Browser-core-cli", "diagnostics", "collect"],
    ];
    for argv in cases {
        let parsed = Cli::try_parse_from(*argv)?;
        assert!(supported(&parsed.command), "not supported: {argv:?}");
        assert!(
            payload(parsed.command, &endpoint, &credential).is_ok(),
            "payload failed: {argv:?}"
        );
    }

    let reg = Cli::try_parse_from([
        "Numera-Browser-core-cli",
        "profile",
        "register",
        "--spec",
        &json_file.to_string_lossy(),
    ])?;
    assert!(payload(reg.command, &endpoint, &credential).is_ok());

    let _ = build_daemon_command(
        &PathBuf::from("journal.sqlite"),
        &PathBuf::from("profiles"),
        &endpoint,
        &credential,
    );

    assert!(session_request("not-a-uuid").is_err());
    assert!(session_request("19246c44-de2f-49f8-8d6a-bf033fcfe361").is_ok());
    assert!(operation_request("not-a-uuid").is_err());
    assert!(operation_request("19246c44-de2f-49f8-8d6a-bf033fcfe361").is_ok());
    assert!(connect_params(None, None).is_err());
    assert!(connect_params(Some(endpoint.as_str().to_owned()), None).is_err());
    assert!(connect_params(Some(String::new()), Some("tok".to_owned())).is_err());
    assert!(connect_params(Some(endpoint.as_str().to_owned()), Some("tok".to_owned())).is_ok());

    let parsed_doc = Cli::try_parse_from(["Numera-Browser-core-cli", "doctor"])?;
    assert!(!supported(&parsed_doc.command));

    let missing_ep = Cli::try_parse_from(["Numera-Browser-core-cli", "engines", "list"])?;
    assert!(dispatch(missing_ep.command, None, None).is_err());

    let bad_parse = Cli::try_parse_from(["Numera-Browser-core-cli", "session", "get", "bad"]);
    assert!(bad_parse.is_ok());
    if let Ok(cli) = bad_parse {
        assert!(payload(cli.command, &endpoint, &credential).is_err());
    }

    let extra_cases: &[&[&str]] = &[
        &[
            "Numera-Browser-core-cli",
            "cache",
            "purge",
            "--category",
            "temp-scratch",
            "--dry-run",
        ],
        &[
            "Numera-Browser-core-cli",
            "profile",
            "snapshot",
            "19246c44-de2f-49f8-8d6a-bf033fcfe361",
        ],
        &["Numera-Browser-core-cli", "updates", "check", "chromium"],
        &["Numera-Browser-core-cli", "updates", "apply", "firefox"],
        &[
            "Numera-Browser-core-cli",
            "updates",
            "policy",
            "set",
            "chromium",
            "--auto-stable",
            "false",
        ],
        &["Numera-Browser-core-cli", "updates", "rollback", "firefox"],
        &["Numera-Browser-core-cli", "theme", "get"],
        &["Numera-Browser-core-cli", "theme", "set", "--mode", "dark"],
    ];
    for argv in extra_cases {
        if let Ok(parsed) = Cli::try_parse_from(*argv) {
            let _ = payload(parsed.command, &endpoint, &credential);
        }
    }
    let bad_update_args =
        Cli::try_parse_from(["Numera-Browser-core-cli", "updates", "check", "core"]);
    if let Ok(parsed) = bad_update_args {
        assert!(payload(parsed.command, &endpoint, &credential).is_err());
    }
    Ok(())
}
