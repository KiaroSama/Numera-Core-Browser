//! Command-line execution, output routing, and safe error reporting.

pub(crate) mod live;
pub(crate) mod local;
pub(crate) mod types;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Parser;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use serde_json::json;

pub use types::{BINARY_NAME, CLI_COMMANDS};
use types::{Cli, Command, CommandFailure};

use crate::doctor;
use crate::logging::{FileLogger, LogLevel, LogRecord};
use crate::mcp;
use crate::output::{EXIT_INVALID_INPUT, EXIT_OK, EXIT_RUNTIME_ERROR, write_json};

/// Parse and run one command, returning its stable process exit code.
pub fn run(args: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> u8 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => return report_parse_error(&error),
    };
    let mut stderr = io::stderr().lock();
    let mut logger = match cli.log_dir.as_deref() {
        Some(path) => FileLogger::open_in_dir(path, BINARY_NAME),
        None => env_log_dir().map_or_else(FileLogger::default, |path| {
            FileLogger::open_in_dir(&path, BINARY_NAME)
        }),
    };
    if logger.file_path().is_none() {
        log(
            &mut logger,
            &mut stderr,
            LogLevel::Warning,
            "File logging unavailable; using stderr only.",
        );
    }
    if cli.verbose {
        log(
            &mut logger,
            &mut stderr,
            LogLevel::Debug,
            concat!("Version ", env!("CARGO_PKG_VERSION")),
        );
    }
    let command = cli.command.name();
    log(
        &mut logger,
        &mut stderr,
        LogLevel::Info,
        &format!("Running {command}."),
    );

    if let Command::Mcp { credential_env } = cli.command {
        let token = resolve_mcp_token(cli.auth_token, credential_env.as_deref());
        let code = mcp::run_stdio(
            cli.endpoint,
            token,
            cli.package_root,
            &mut logger,
            &mut stderr,
        );
        log(
            &mut logger,
            &mut stderr,
            LogLevel::Info,
            &format!("Finished {command} with exit code {code}."),
        );
        return code;
    }

    let mut stdout = io::stdout().lock();
    let (code, result) = if matches!(cli.command, Command::Doctor) {
        let report = doctor::inspect(cli.package_root.as_deref());
        if let Some(warning) = report.package_warning() {
            log(&mut logger, &mut stderr, LogLevel::Warning, warning);
        }
        let result = if cli.json {
            write_json(&mut stdout, &report)
        } else {
            report.write_text(&mut stdout)
        };
        (EXIT_OK, result)
    } else if matches!(cli.command, Command::Donate) {
        let info = core_domain::support_info();
        let result = if cli.json {
            write_json(&mut stdout, &info)
        } else {
            stdout.write_all(core_domain::format_support_text(&info).as_bytes())
        };
        (EXIT_OK, result)
    } else {
        let outcome = match local::try_dispatch(cli.command) {
            local::LocalDispatch::Handled(result) => result,
            local::LocalDispatch::Remote(remote) => {
                live::dispatch(*remote, cli.endpoint, cli.auth_token)
            }
        };
        match outcome {
            Ok(value) => {
                let result = if cli.json {
                    write_json(&mut stdout, &value)
                } else {
                    serde_json::to_writer_pretty(&mut stdout, &value)
                        .map_err(io::Error::from)
                        .and_then(|()| writeln!(stdout))
                };
                (EXIT_OK, result)
            }
            Err(failure) => {
                let message = failure.message.to_owned();
                log(&mut logger, &mut stderr, LogLevel::Error, &message);
                let result = if cli.json {
                    write_json(
                        &mut stdout,
                        &json!({
                            "error": CommandFailure { code: failure.code, command, message },
                        }),
                    )
                } else {
                    Ok(())
                };
                (live::exit_code(failure.code), result)
            }
        }
    };
    if result.and_then(|()| stdout.flush()).is_err() {
        log(
            &mut logger,
            &mut stderr,
            LogLevel::Error,
            "Could not write command output.",
        );
        return EXIT_RUNTIME_ERROR;
    }
    log(
        &mut logger,
        &mut stderr,
        LogLevel::Info,
        &format!("Finished {command} with exit code {code}."),
    );
    code
}

fn resolve_mcp_token(
    explicit: Option<live::AuthToken>,
    credential_env: Option<&str>,
) -> Option<String> {
    if let Some(env_name) = credential_env {
        if env_name.is_empty()
            || !env_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return None;
        }
        return std::env::var(env_name).ok().filter(|val| !val.is_empty());
    }
    explicit.map(live::AuthToken::into_inner)
}

fn report_parse_error(error: &clap::Error) -> u8 {
    if matches!(
        error.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    ) {
        return if error.print().is_ok() {
            EXIT_OK
        } else {
            EXIT_RUNTIME_ERROR
        };
    }
    // Clap error contexts can contain user input. Only emit a statically known flag.
    let flag = match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(value)) => known_flag(value),
        Some(ContextValue::Strings(values)) => values.iter().find_map(|value| known_flag(value)),
        _ => None,
    };
    let _ = writeln!(
        io::stderr().lock(),
        "{:?} {}",
        error.kind(),
        flag.unwrap_or(BINARY_NAME)
    );
    EXIT_INVALID_INPUT
}

fn known_flag(context: &str) -> Option<&'static str> {
    const FLAGS: &[&str] = &[
        "--auth-token",
        "--auto-stable",
        "--category",
        "--component",
        "--credential-env",
        "--data-root",
        "--db",
        "--dry-run",
        "--endpoint",
        "--extension",
        "--help",
        "--install-dir",
        "--json",
        "--log-dir",
        "--manifest",
        "--mode",
        "--offline-bundle",
        "--package-root",
        "--plan-digest",
        "--plan-only",
        "--policy",
        "--portable",
        "--profile",
        "--profile-root",
        "--purge-data",
        "--sanitized",
        "--session",
        "--snapshot",
        "--spec",
        "--to",
        "--verbose",
        "--version",
    ];
    let name = context.split_ascii_whitespace().next()?;
    FLAGS.iter().copied().find(|flag| *flag == name)
}

fn env_log_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(|path: &Path| path.join("logs"))
}

fn log(logger: &mut FileLogger, stderr: &mut dyn Write, level: LogLevel, message: &str) {
    let _ = logger.write(&LogRecord::new(level, "cli", message), stderr);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::types::Cache;

    #[test]
    fn donate_subcommand_parses_and_runs_offline() -> Result<(), Box<dyn std::error::Error>> {
        let log_dir = tempfile::tempdir()?;
        let parsed = Cli::try_parse_from([BINARY_NAME, "--json", "donate"])?;
        assert!(parsed.json);
        assert!(matches!(parsed.command, Command::Donate));
        assert_eq!(parsed.command.name(), "donate");

        let code_text = run([
            OsString::from(BINARY_NAME),
            OsString::from("--log-dir"),
            log_dir.path().as_os_str().to_os_string(),
            OsString::from("donate"),
        ]);
        assert_eq!(code_text, EXIT_OK);

        let code_json = run([
            OsString::from(BINARY_NAME),
            OsString::from("--log-dir"),
            log_dir.path().as_os_str().to_os_string(),
            OsString::from("--json"),
            OsString::from("donate"),
        ]);
        assert_eq!(code_json, EXIT_OK);

        let info = core_domain::support_info();
        let mut json_buf = Vec::new();
        write_json(&mut json_buf, &info)?;
        let decoded: serde_json::Value = serde_json::from_slice(&json_buf)?;
        assert_eq!(decoded["project"], "Numera Core Browser");
        let wallets = decoded["wallets"]
            .as_array()
            .ok_or("wallets JSON field is not an array")?;
        assert_eq!(wallets.len(), 8);
        Ok(())
    }

    #[test]
    fn cache_install_and_mcp_subcommands_parse_cleanly() -> Result<(), Box<dyn std::error::Error>> {
        let inspect = Cli::try_parse_from([BINARY_NAME, "--json", "cache", "inspect"])?;
        assert_eq!(inspect.command.name(), "cache inspect");
        assert!(matches!(inspect.command, Command::Cache(Cache::Inspect)));

        let purge = Cli::try_parse_from([
            BINARY_NAME,
            "cache",
            "purge",
            "--category",
            "staged_old_packages",
            "--category",
            "old_logs",
            "--dry-run",
        ])?;
        assert_eq!(purge.command.name(), "cache purge");

        let mcp_cmd = Cli::try_parse_from([
            BINARY_NAME,
            "mcp",
            "--endpoint",
            "test-endpoint",
            "--credential-env",
            "NUMERA_CORE_AUTH_TOKEN",
        ])?;
        assert_eq!(mcp_cmd.command.name(), "mcp");
        assert_eq!(mcp_cmd.endpoint.as_deref(), Some("test-endpoint"));

        let install_plan = Cli::try_parse_from([
            BINARY_NAME,
            "install",
            "plan",
            "--component",
            "cli",
            "--install-dir",
            "tmp-install",
        ])?;
        assert_eq!(install_plan.command.name(), "install plan");
        let install_repair = Cli::try_parse_from([
            BINARY_NAME,
            "install",
            "repair",
            "--install-dir",
            "tmp-install",
            "--data-root",
            "tmp-data",
        ])?;
        assert_eq!(install_repair.command.name(), "install repair");
        let install_uninstall = Cli::try_parse_from([
            BINARY_NAME,
            "install",
            "uninstall",
            "--install-dir",
            "tmp-install",
            "--data-root",
            "tmp-data",
        ])?;
        assert_eq!(install_uninstall.command.name(), "install uninstall");
        Ok(())
    }

    #[test]
    fn command_names_category_mapping_and_cli_helpers() -> Result<(), Box<dyn std::error::Error>> {
        use types::CacheCategoryArg;
        for (arg, expected) in [
            (
                CacheCategoryArg::StagedOldPackages,
                core_contracts::CacheCategory::StagedOldPackages,
            ),
            (
                CacheCategoryArg::StaleDownloads,
                core_contracts::CacheCategory::StaleDownloads,
            ),
            (
                CacheCategoryArg::TempScratch,
                core_contracts::CacheCategory::TempScratch,
            ),
            (
                CacheCategoryArg::OldLogs,
                core_contracts::CacheCategory::OldLogs,
            ),
            (
                CacheCategoryArg::OrphanedSnapshots,
                core_contracts::CacheCategory::OrphanedSnapshots,
            ),
        ] {
            assert_eq!(core_contracts::CacheCategory::from(arg), expected);
        }

        let all_cmds: &[(&[&str], &str)] = &[
            (&[BINARY_NAME, "doctor"], "doctor"),
            (&[BINARY_NAME, "donate"], "donate"),
            (&[BINARY_NAME, "hello"], "hello"),
            (
                &[BINARY_NAME, "capabilities", "--query", "q.json"],
                "capabilities",
            ),
            (
                &[BINARY_NAME, "install", "plan", "--install-dir", "d"],
                "install plan",
            ),
            (
                &[
                    BINARY_NAME,
                    "install",
                    "repair",
                    "--install-dir",
                    "d",
                    "--data-root",
                    "r",
                ],
                "install repair",
            ),
            (
                &[
                    BINARY_NAME,
                    "install",
                    "uninstall",
                    "--install-dir",
                    "d",
                    "--data-root",
                    "r",
                ],
                "install uninstall",
            ),
            (&[BINARY_NAME, "install", "--install-dir", "d"], "install"),
            (
                &[
                    BINARY_NAME,
                    "repair",
                    "--install-dir",
                    "d",
                    "--data-root",
                    "r",
                ],
                "repair",
            ),
            (
                &[
                    BINARY_NAME,
                    "uninstall",
                    "--install-dir",
                    "d",
                    "--data-root",
                    "r",
                ],
                "uninstall",
            ),
            (&[BINARY_NAME, "media-inventory"], "media-inventory"),
            (&[BINARY_NAME, "mcp"], "mcp"),
            (&[BINARY_NAME, "cache", "inspect"], "cache inspect"),
            (&[BINARY_NAME, "cache", "purge", "--dry-run"], "cache purge"),
            (&[BINARY_NAME, "daemon", "status"], "daemon status"),
            (&[BINARY_NAME, "daemon", "stop"], "daemon stop"),
            (&[BINARY_NAME, "engines", "list"], "engines list"),
            (
                &[BINARY_NAME, "engines", "verify", "--manifest", "m.json"],
                "engines verify",
            ),
            (
                &[BINARY_NAME, "engines", "install", "--manifest", "m.json"],
                "engines install",
            ),
            (
                &[BINARY_NAME, "engines", "remove", "--manifest", "m.json"],
                "engines remove",
            ),
            (
                &[BINARY_NAME, "profile", "register", "--spec", "s.json"],
                "profile register",
            ),
            (
                &[
                    BINARY_NAME,
                    "profile",
                    "inspect",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "profile inspect",
            ),
            (
                &[
                    BINARY_NAME,
                    "profile",
                    "snapshot",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "profile snapshot",
            ),
            (
                &[BINARY_NAME, "launch", "plan", "--snapshot", "s.json"],
                "launch plan",
            ),
            (
                &[
                    BINARY_NAME,
                    "session",
                    "launch",
                    "--snapshot",
                    "s.json",
                    "--plan-digest",
                    "sha256:00",
                ],
                "session launch",
            ),
            (
                &[
                    BINARY_NAME,
                    "session",
                    "get",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "session get",
            ),
            (&[BINARY_NAME, "session", "list"], "session list"),
            (
                &[
                    BINARY_NAME,
                    "session",
                    "attach",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "session attach",
            ),
            (
                &[
                    BINARY_NAME,
                    "session",
                    "detach",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "session detach",
            ),
            (
                &[
                    BINARY_NAME,
                    "session",
                    "stop",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "session stop",
            ),
            (
                &[BINARY_NAME, "events", "subscribe", "--stream", "default"],
                "events subscribe",
            ),
            (
                &[
                    BINARY_NAME,
                    "automation",
                    "attach",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "automation attach",
            ),
            (
                &[
                    BINARY_NAME,
                    "operation",
                    "get",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "operation get",
            ),
            (
                &[
                    BINARY_NAME,
                    "operation",
                    "cancel",
                    "19246c44-de2f-49f8-8d6a-bf033fcfe361",
                ],
                "operation cancel",
            ),
            (
                &[BINARY_NAME, "updates", "check", "chromium"],
                "updates check",
            ),
            (
                &[BINARY_NAME, "updates", "apply", "firefox"],
                "updates apply",
            ),
            (
                &[
                    BINARY_NAME,
                    "updates",
                    "policy",
                    "set",
                    "chromium",
                    "--auto-stable",
                    "false",
                ],
                "updates policy set",
            ),
            (
                &[BINARY_NAME, "updates", "rollback", "firefox"],
                "updates rollback",
            ),
            (&[BINARY_NAME, "theme", "get"], "theme get"),
            (
                &[BINARY_NAME, "theme", "set", "--mode", "dark"],
                "theme set",
            ),
            (
                &[BINARY_NAME, "diagnostics", "collect"],
                "diagnostics collect",
            ),
        ];
        for (argv, expected) in all_cmds {
            if let Ok(cli) = Cli::try_parse_from(*argv) {
                assert_eq!(cli.command.name(), *expected);
            }
        }

        assert_eq!(known_flag("--endpoint foo"), Some("--endpoint"));
        assert_eq!(known_flag("--unknown-xyz"), None);
        assert!(resolve_mcp_token(None, Some("bad-env-name")).is_none());
        assert!(resolve_mcp_token(None, Some("")).is_none());
        assert!(resolve_mcp_token(None, Some("NUMERA_NONEXISTENT_TEST_VAR_999")).is_none());
        assert!(resolve_mcp_token(None, None).is_none());

        if let Err(err) = Cli::try_parse_from([BINARY_NAME, "--not-a-real-flag"]) {
            assert_eq!(report_parse_error(&err), EXIT_INVALID_INPUT);
        }
        assert_eq!(run([BINARY_NAME, "--not-a-real-flag"]), EXIT_INVALID_INPUT);
        assert_eq!(run([BINARY_NAME, "media-inventory"]), EXIT_OK);
        let temp = tempfile::tempdir()?;
        assert_eq!(
            run([
                BINARY_NAME,
                "--json",
                "--log-dir",
                &temp.path().to_string_lossy(),
                "install",
                "plan",
                "--install-dir",
                &temp.path().join("i").to_string_lossy(),
            ]),
            EXIT_OK
        );
        Ok(())
    }
}
