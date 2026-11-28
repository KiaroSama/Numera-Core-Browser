//! Command-line parsing and dispatch. Runtime commands are reserved for later phases.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Parser, Subcommand, ValueEnum};
use core_domain::ErrorCode;
use serde::Serialize;

use crate::doctor;
use crate::logging::{FileLogger, LogLevel, LogRecord};
use crate::output::{
    EXIT_INVALID_INPUT, EXIT_OK, EXIT_RUNTIME_ERROR, EXIT_UNAVAILABLE, write_json,
};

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
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect CLI health and browser readiness without launching a browser.
    Doctor,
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
    Updates(Updates),
    #[command(subcommand)]
    Theme(Theme),
    #[command(subcommand)]
    Diagnostics(Diagnostics),
}

#[derive(Debug, Subcommand)]
enum Daemon {
    Run {
        #[arg(long, value_name = "ABSOLUTE_PATH")]
        data_root: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum Engines {
    List,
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

#[derive(Debug, Subcommand)]
enum Session {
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
    },
    Detach {
        session_id: String,
    },
    Stop {
        session_id: String,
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
    Set {
        #[arg(long)]
        session: String,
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
            Self::Daemon(Daemon::Run { .. }) => "daemon run",
            Self::Engines(Engines::List) => "engines list",
            Self::Engines(Engines::Install { .. }) => "engines install",
            Self::Engines(Engines::Remove { .. }) => "engines remove",
            Self::Profile(Profile::Register { .. }) => "profile register",
            Self::Profile(Profile::Inspect { .. }) => "profile inspect",
            Self::Profile(Profile::Snapshot { .. }) => "profile snapshot",
            Self::Launch(Launch::Plan { .. }) => "launch plan",
            Self::Session(Session::Launch { .. }) => "session launch",
            Self::Session(Session::Get { .. }) => "session get",
            Self::Session(Session::Attach { .. }) => "session attach",
            Self::Session(Session::Detach { .. }) => "session detach",
            Self::Session(Session::Stop { .. }) => "session stop",
            Self::Operation(Operation::Get { .. }) => "operation get",
            Self::Operation(Operation::Cancel { .. }) => "operation cancel",
            Self::Updates(Updates::Check { .. }) => "updates check",
            Self::Updates(Updates::Apply { .. }) => "updates apply",
            Self::Updates(Updates::Policy(UpdatesPolicy::Set { .. })) => "updates policy set",
            Self::Updates(Updates::Rollback { .. }) => "updates rollback",
            Self::Theme(Theme::Set { .. }) => "theme set",
            Self::Diagnostics(Diagnostics::Collect { .. }) => "diagnostics collect",
        }
    }
}

#[derive(Debug, Serialize)]
struct UnsupportedCapability {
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
    } else {
        let message = format!("The command '{command}' is not available in this build.");
        log(&mut logger, &mut stderr, LogLevel::Error, &message);
        let result = if cli.json {
            write_json(
                &mut stdout,
                &serde_json::json!({
                    "error": UnsupportedCapability { code: ErrorCode::UnsupportedCapability, command, message },
                }),
            )
        } else {
            Ok(())
        };
        (EXIT_UNAVAILABLE, result)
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
        "--auto-stable",
        "--component",
        "--data-root",
        "--help",
        "--json",
        "--log-dir",
        "--manifest",
        "--mode",
        "--package-root",
        "--plan-digest",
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
