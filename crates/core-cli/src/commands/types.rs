//! Clap definitions and stable command identifiers for `Numera-Browser-core-cli`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use core_contracts::CacheCategory;
use core_domain::ErrorCode;
use serde::Serialize;

use crate::commands::live::AuthToken;
use crate::install::InstallComponent;

/// Canonical CLI binary and default log-file prefix (ASCII alphanumeric + `-`).
pub const BINARY_NAME: &str = "Numera-Browser-core-cli";

/// Complete list of supported CLI command paths used by parity tests.
pub const CLI_COMMANDS: &[&str] = &[
    "automation attach",
    "cache inspect",
    "cache purge",
    "capabilities",
    "daemon run",
    "daemon start",
    "daemon status",
    "daemon stop",
    "device inspect",
    "device list",
    "diagnostics collect",
    "doctor",
    "donate",
    "engines install",
    "engines list",
    "engines remove",
    "engines verify",
    "events subscribe",
    "hello",
    "install",
    "install plan",
    "install repair",
    "install uninstall",
    "launch plan",
    "mcp",
    "media-inventory",
    "operation cancel",
    "operation get",
    "profile inspect",
    "profile register",
    "profile snapshot",
    "repair",
    "session attach",
    "session detach",
    "session get",
    "session launch",
    "session list",
    "session stop",
    "theme get",
    "theme set",
    "uninstall",
    "updates apply",
    "updates check",
    "updates policy set",
    "updates rollback",
];

#[derive(Debug, Parser)]
#[command(
    name = BINARY_NAME,
    bin_name = BINARY_NAME,
    version,
    about = "Numera Core Browser multi-call CLI (__daemon, __engine-host internal, mcp 35 tools)"
)]
pub(crate) struct Cli {
    /// Write command results as JSON.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Include debug diagnostics.
    #[arg(long, global = true)]
    pub(crate) verbose: bool,
    /// Override the log directory next to the executable.
    #[arg(long, global = true)]
    pub(crate) log_dir: Option<PathBuf>,
    /// Inspect this package directory instead of assuming no package was supplied.
    #[arg(long, global = true)]
    pub(crate) package_root: Option<PathBuf>,
    /// Local daemon socket or named pipe.
    #[arg(
        long,
        global = true,
        env = "NUMERA_CORE_ENDPOINT",
        hide_env_values = true
    )]
    pub(crate) endpoint: Option<String>,
    /// Daemon credential. Prefer NUMERA_CORE_AUTH_TOKEN to keep it off the command line.
    #[arg(
        long,
        global = true,
        env = "NUMERA_CORE_AUTH_TOKEN",
        hide_env_values = true
    )]
    pub(crate) auth_token: Option<AuthToken>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Inspect CLI health and browser readiness without launching a browser.
    Doctor,
    /// Print project links and authorized donation wallets without connecting to the daemon.
    Donate,
    Hello,
    Capabilities {
        #[arg(long)]
        query: PathBuf,
    },
    /// Plan, install, repair, or uninstall managed component descriptors.
    Install(InstallCmd),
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
    /// Run a stdio JSON-RPC 2.0 MCP server (2026-07-28 + 2025-11-25, 35 tools).
    Mcp {
        /// Name of the environment variable holding the daemon bearer credential.
        #[arg(long)]
        credential_env: Option<String>,
    },
    #[command(subcommand)]
    Cache(Cache),
    #[command(subcommand)]
    Device(Device),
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

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub(crate) struct InstallCmd {
    #[command(subcommand)]
    pub(crate) action: Option<InstallAction>,
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(crate) component: Vec<InstallComponent>,
    #[arg(long)]
    pub(crate) install_dir: Option<PathBuf>,
    #[arg(long)]
    pub(crate) data_root: Option<PathBuf>,
    #[arg(long)]
    pub(crate) portable: bool,
    #[arg(long)]
    pub(crate) offline_bundle: Option<PathBuf>,
    #[arg(long)]
    pub(crate) plan_only: bool,
}

#[derive(Debug, Subcommand)]
pub(crate) enum InstallAction {
    /// Plan selected component descriptors without modifying disk.
    Plan {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum CacheCategoryArg {
    #[value(name = "staged_old_packages")]
    StagedOldPackages,
    #[value(name = "stale_downloads")]
    StaleDownloads,
    #[value(name = "temp_scratch")]
    TempScratch,
    #[value(name = "old_logs")]
    OldLogs,
    #[value(name = "orphaned_snapshots")]
    OrphanedSnapshots,
}

impl From<CacheCategoryArg> for CacheCategory {
    fn from(value: CacheCategoryArg) -> Self {
        match value {
            CacheCategoryArg::StagedOldPackages => Self::StagedOldPackages,
            CacheCategoryArg::StaleDownloads => Self::StaleDownloads,
            CacheCategoryArg::TempScratch => Self::TempScratch,
            CacheCategoryArg::OldLogs => Self::OldLogs,
            CacheCategoryArg::OrphanedSnapshots => Self::OrphanedSnapshots,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DeviceEngineArg {
    Chromium,
    Firefox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DeviceOrientationArg {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DeviceStrictnessArg {
    Strict,
    #[value(name = "testing_only")]
    TestingOnly,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Device {
    /// List available OS and mobile simulation presets (offline).
    List {
        /// Filter by OS family (`windows`, `linux`, `macos`, `android`, `ios`).
        #[arg(long)]
        os: Option<String>,
    },
    /// Resolve one simulation preset against an engine build and orientation (offline).
    Inspect {
        preset_id: String,
        #[arg(long, value_enum, default_value = "chromium")]
        engine: DeviceEngineArg,
        #[arg(long, value_enum)]
        orientation: Option<DeviceOrientationArg>,
        #[arg(long, value_enum, default_value = "testing_only")]
        strictness: DeviceStrictnessArg,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum Cache {
    /// Inspect reclaimable cache bytes across safe allowlisted categories.
    Inspect,
    /// Purge selected allowlisted cache categories without touching active profiles.
    Purge {
        #[arg(long, value_enum)]
        category: Vec<CacheCategoryArg>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum Daemon {
    /// Start the multi-call daemon entrypoint (`__daemon`) in the background.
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
    /// Run the multi-call daemon entrypoint (`__daemon`) in the foreground.
    Run {
        #[arg(long, value_name = "ABSOLUTE_PATH")]
        data_root: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum Engines {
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
pub(crate) enum Profile {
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
pub(crate) enum Launch {
    Plan {
        #[arg(long)]
        snapshot: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum AttachMode {
    Observe,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum StopPolicy {
    Graceful,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Session {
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
pub(crate) enum Events {
    Subscribe {
        stream_id: String,
        #[arg(long)]
        after_sequence: Option<u64>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum Automation {
    Attach {
        #[arg(long)]
        request: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum Operation {
    Get { operation_id: String },
    Cancel { operation_id: String },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum Component {
    Core,
    Chromium,
    Firefox,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum AutoStable {
    On,
    Off,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Updates {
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
pub(crate) enum UpdatesPolicy {
    Set {
        #[arg(long)]
        component: Component,
        #[arg(long)]
        auto_stable: AutoStable,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Theme {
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
pub(crate) enum Diagnostics {
    Collect {
        #[arg(long)]
        sanitized: bool,
    },
}

impl Command {
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Doctor => "doctor",
            Self::Donate => "donate",
            Self::Hello => "hello",
            Self::Capabilities { .. } => "capabilities",
            Self::Install(InstallCmd {
                action: Some(InstallAction::Plan { .. }),
                ..
            }) => "install plan",
            Self::Install(InstallCmd {
                action: Some(InstallAction::Repair { .. }),
                ..
            }) => "install repair",
            Self::Install(InstallCmd {
                action: Some(InstallAction::Uninstall { .. }),
                ..
            }) => "install uninstall",
            Self::Install(InstallCmd { action: None, .. }) => "install",
            Self::Repair { .. } => "repair",
            Self::Uninstall { .. } => "uninstall",
            Self::MediaInventory { .. } => "media-inventory",
            Self::Mcp { .. } => "mcp",
            Self::Cache(Cache::Inspect) => "cache inspect",
            Self::Cache(Cache::Purge { .. }) => "cache purge",
            Self::Device(Device::List { .. }) => "device list",
            Self::Device(Device::Inspect { .. }) => "device inspect",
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
pub(crate) struct CommandFailure {
    pub(crate) code: ErrorCode,
    pub(crate) command: &'static str,
    pub(crate) message: String,
}
