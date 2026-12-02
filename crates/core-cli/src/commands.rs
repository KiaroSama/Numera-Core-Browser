//! Command-line parsing and dispatch.

mod live;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Parser, Subcommand, ValueEnum};
use core_domain::ErrorCode;
use serde::Serialize;

use crate::doctor;
use crate::install::{self, InstallComponent};
use crate::logging::{FileLogger, LogLevel, LogRecord};
use crate::output::{EXIT_INVALID_INPUT, EXIT_OK, EXIT_RUNTIME_ERROR, write_json};

const BINARY_NAME: &str = "numera-core";

#[derive(Debug, Parser)]
#[command(name = BINARY_NAME, bin_name = BINARY_NAME, version, about = "Numera Core Browser command line")]
struct Cli {
    /// Write command results as JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Include debug diagnostics.
    #[arg(long, global = true)]
    verbose: bool,
    /// Override the log directory next to the executable.
    #[arg(long, global = true)]
    log_dir: Option<PathBuf>,
    /// Inspect this package directory instead of assuming no package was supplied.
    #[arg(long, global = true)]
    package_root: Option<PathBuf>,
    /// Local daemon socket or named pipe.
    #[arg(
        long,
        global = true,
        env = "NUMERA_CORE_ENDPOINT",
        hide_env_values = true
    )]
    endpoint: Option<String>,
    /// Daemon credential. Prefer NUMERA_CORE_AUTH_TOKEN to keep it off the command line.
    #[arg(
        long,
        global = true,
        env = "NUMERA_CORE_AUTH_TOKEN",
        hide_env_values = true
    )]
    auth_token: Option<live::AuthToken>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect CLI health and browser readiness without launching a browser.
    Doctor,
    /// Print project links and authorized donation wallets without connecting to the daemon.
    Donate,
    Hello,
    Capabilities {
        #[arg(long)]
        query: PathBuf,
    },
    /// Plan or install selected component descriptors.
    Install {
        #[arg(long, value_enum, value_delimiter = ',')]
        component: Vec<InstallComponent>,
        #[arg(long)]
        install_dir: PathBuf,
        #[arg(long)]
        data_root: Option<PathBuf>,
        #[arg(long)]
        portable: bool,
        #[arg(long)]
        offline_bundle: Option<PathBuf>,
        #[arg(long)]
        plan_only: bool,
    },
    /// Restore managed component files without changing profile data.
    Repair {
        #[arg(long)]
        install_dir: PathBuf,
        #[arg(long)]
        data_root: PathBuf,
        #[arg(long)]
        offline_bundle: Option<PathBuf>,
    },
    /// Remove managed component files, preserving data unless explicitly purged.
    Uninstall {
        #[arg(long)]
        install_dir: PathBuf,
        #[arg(long)]
        data_root: PathBuf,
        #[arg(long)]
        purge_data: bool,
    },
    /// Report codec policy or inspect a local extension file or directory.
    MediaInventory {
        #[arg(long)]
        extension: Option<PathBuf>,
    },
    #[command(subcommand)]
    Daemon(Daemon),
    #[command(subcommand)]
    Engines(Engines),
    #[command(subcommand)]
    Profile(Profile),
    #[command(subcommand)]
    Launch(Launch),
    #[command(subcommand)]
    Session(Session),
    #[command(subcommand)]
    Operation(Operation),
    #[command(subcommand)]
    Events(Events),
    #[command(subcommand)]
    Automation(Automation),
    #[command(subcommand)]
    Updates(Updates),
    #[command(subcommand)]
    Theme(Theme),
    #[command(subcommand)]
    Diagnostics(Diagnostics),
}

#[derive(Debug, Subcommand)]
enum Daemon {
    /// Start the sibling numera-core-daemon executable.
    Start {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        profile_root: Option<PathBuf>,
    },
    /// Report whether the configured daemon answers the NCB-2 handshake.
    Status,
    /// Request daemon shutdown when supported by the protocol.
    Stop,
    Run {
        #[arg(long, value_name = "ABSOLUTE_PATH")]
        data_root: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum Engines {
    List,
    Verify {
        package_digest: String,
    },
    Install {
        #[arg(long)]
        manifest: PathBuf,
    },
    Remove {
        package_digest: String,
    },
}

#[derive(Debug, Subcommand)]
enum Profile {
    Register {
        #[arg(long)]
        spec: PathBuf,
    },
    Inspect {
        profile_id: String,
    },
    Snapshot {
        profile_id: String,
    },
}

#[derive(Debug, Subcommand)]
enum Launch {
    Plan {
        #[arg(long)]
        snapshot: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AttachMode {
    Observe,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum StopPolicy {
    Graceful,
}

#[derive(Debug, Subcommand)]
enum Session {
    List {
        #[arg(long)]
        profile: Option<String>,
    },
    Launch {
        #[arg(long)]
        snapshot: PathBuf,
        #[arg(long)]
        plan_digest: String,
    },
    Get {
        session_id: String,
    },
    Attach {
        session_id: String,
        #[arg(long, default_value = "observe")]
        mode: AttachMode,
    },
    Detach {
        session_id: String,
    },
    Stop {
        session_id: String,
        #[arg(long, default_value = "graceful")]
        policy: StopPolicy,
    },
}

#[derive(Debug, Subcommand)]
enum Events {
    Subscribe {
        stream_id: String,
        #[arg(long)]
        after_sequence: Option<u64>,
    },
}

#[derive(Debug, Subcommand)]
enum Automation {
    Attach {
        #[arg(long)]
        request: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum Operation {
    Get { operation_id: String },
    Cancel { operation_id: String },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Component {
    Core,
    Chromium,
    Firefox,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AutoStable {
    On,
    Off,
}

#[derive(Debug, Subcommand)]
enum Updates {
    Check {
        #[arg(long)]
        component: Component,
    },
    Apply {
        #[arg(long)]
        component: Component,
        #[arg(long)]
        package_digest: Option<String>,
    },
    #[command(subcommand)]
    Policy(UpdatesPolicy),
    Rollback {
        #[arg(long)]
        component: Component,
        #[arg(long)]
        to: String,
    },
}

#[derive(Debug, Subcommand)]
enum UpdatesPolicy {
    Set {
        #[arg(long)]
        component: Component,
        #[arg(long)]
        auto_stable: AutoStable,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Debug, Subcommand)]
enum Theme {
    Get {
        #[arg(long, conflicts_with = "profile")]
        session: Option<String>,
        #[arg(long)]
        profile: Option<String>,
    },
    Set {
        #[arg(long, conflicts_with = "profile")]
        session: Option<String>,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        mode: ThemeMode,
    },
}

#[derive(Debug, Subcommand)]
enum Diagnostics {
    Collect {
        #[arg(long)]
        sanitized: bool,
    },
}

impl Command {
    const fn name(&self) -> &'static str {
        match self {
            Self::Doctor => "doctor",
            Self::Donate => "donate",
            Self::Hello => "hello",
            Self::Capabilities { .. } => "capabilities",
            Self::Install { .. } => "install",
            Self::Repair { .. } => "repair",
            Self::Uninstall { .. } => "uninstall",
            Self::MediaInventory { .. } => "media-inventory",
            Self::Daemon(Daemon::Start { .. }) => "daemon start",
            Self::Daemon(Daemon::Status) => "daemon status",
            Self::Daemon(Daemon::Stop) => "daemon stop",
            Self::Daemon(Daemon::Run { .. }) => "daemon run",
            Self::Engines(Engines::List) => "engines list",
            Self::Engines(Engines::Verify { .. }) => "engines verify",
            Self::Engines(Engines::Install { .. }) => "engines install",
            Self::Engines(Engines::Remove { .. }) => "engines remove",
            Self::Profile(Profile::Register { .. }) => "profile register",
            Self::Profile(Profile::Inspect { .. }) => "profile inspect",
            Self::Profile(Profile::Snapshot { .. }) => "profile snapshot",
            Self::Launch(Launch::Plan { .. }) => "launch plan",
            Self::Session(Session::Launch { .. }) => "session launch",
            Self::Session(Session::Get { .. }) => "session get",
            Self::Session(Session::List { .. }) => "session list",
            Self::Session(Session::Attach { .. }) => "session attach",
            Self::Session(Session::Detach { .. }) => "session detach",
            Self::Session(Session::Stop { .. }) => "session stop",
            Self::Events(Events::Subscribe { .. }) => "events subscribe",
            Self::Automation(Automation::Attach { .. }) => "automation attach",
            Self::Operation(Operation::Get { .. }) => "operation get",
            Self::Operation(Operation::Cancel { .. }) => "operation cancel",
            Self::Updates(Updates::Check { .. }) => "updates check",
            Self::Updates(Updates::Apply { .. }) => "updates apply",
            Self::Updates(Updates::Policy(UpdatesPolicy::Set { .. })) => "updates policy set",
            Self::Updates(Updates::Rollback { .. }) => "updates rollback",
            Self::Theme(Theme::Get { .. }) => "theme get",
            Self::Theme(Theme::Set { .. }) => "theme set",
            Self::Diagnostics(Diagnostics::Collect { .. }) => "diagnostics collect",
        }
    }
}

#[derive(Debug, Serialize)]
struct CommandFailure {
    code: ErrorCode,
    command: &'static str,
    message: String,
}

/// Parse and run one command, returning its stable process exit code.
pub fn run(args: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> u8 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => return report_parse_error(&error),
    };
    let mut stderr = io::stderr().lock();
    let mut stdout = io::stdout().lock();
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
        match dispatch(cli.command, cli.endpoint, cli.auth_token) {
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
                        &serde_json::json!({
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

fn dispatch(
    command: Command,
    endpoint: Option<String>,
    auth_token: Option<live::AuthToken>,
) -> Result<serde_json::Value, live::Failure> {
    let result = match command {
        Command::Install {
            component,
            install_dir,
            data_root,
            portable,
            offline_bundle,
            plan_only,
        } => install::build_install_plan(
            &component,
            install_dir,
            data_root,
            portable,
            offline_bundle,
        )
        .and_then(|plan| {
            if plan_only {
                Ok(serde_json::to_value(plan))
            } else {
                install::execute_install(&plan).map(serde_json::to_value)
            }
        }),
        Command::Repair {
            install_dir,
            data_root,
            offline_bundle,
        } => install::repair_install(&install_dir, &data_root, offline_bundle.as_deref())
            .map(serde_json::to_value),
        Command::Uninstall {
            install_dir,
            data_root,
            purge_data,
        } => install::uninstall_install(&install_dir, &data_root, purge_data)
            .map(serde_json::to_value),
        Command::MediaInventory { extension } => match extension {
            Some(path) => install::inspect_extension_provenance(&path).map(serde_json::to_value),
            None => Ok(serde_json::to_value(install::media_codec_inventory())),
        },
        other => return live::dispatch(other, endpoint, auth_token),
    };
    result
        .map_err(|error| live::Failure {
            code: error.code,
            message: match error.code {
                ErrorCode::InvalidConfiguration => {
                    "The installation request or its paths are invalid."
                }
                ErrorCode::MissingPackage => "A required installation file is missing.",
                ErrorCode::SignatureFailed => {
                    "An installation file did not match its expected SHA-256 inventory."
                }
                ErrorCode::UnsupportedCapability => "The extension format is unsupported.",
                _ => "The installation operation could not be completed.",
            },
        })?
        .map_err(|_| live::Failure {
            code: ErrorCode::OutcomeUnknown,
            message: "Could not encode the installation result.",
        })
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
        "--component",
        "--data-root",
        "--db",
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

    #[test]
    fn donate_subcommand_parses_and_runs_offline() -> Result<(), Box<dyn std::error::Error>> {
        let log_dir = tempfile::tempdir()?;
        let parsed = Cli::try_parse_from(["numera-core", "--json", "donate"])?;
        assert!(parsed.json);
        assert!(matches!(parsed.command, Command::Donate));
        assert_eq!(parsed.command.name(), "donate");

        let code_text = run([
            OsString::from("numera-core"),
            OsString::from("--log-dir"),
            log_dir.path().as_os_str().to_os_string(),
            OsString::from("donate"),
        ]);
        assert_eq!(code_text, EXIT_OK);

        let code_json = run([
            OsString::from("numera-core"),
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
}
