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
}
