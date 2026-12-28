//! CLI argument definitions for `xtask`.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use core_domain::HostPlatform;

use crate::build::BuildTarget;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum TargetArg {
    #[value(name = "windows_x86_64")]
    WindowsX8664,
    #[value(name = "linux_x86_64")]
    LinuxX8664,
}

impl From<TargetArg> for BuildTarget {
    fn from(value: TargetArg) -> Self {
        match value {
            TargetArg::WindowsX8664 => HostPlatform::WindowsX8664,
            TargetArg::LinuxX8664 => HostPlatform::LinuxX8664,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BuildModeArg {
    #[value(name = "acquire-and-verify")]
    AcquireAndVerify,
    #[value(name = "stage-build")]
    StageBuild,
}

#[derive(Debug, Parser)]
#[command(
    name = "xtask",
    about = "Numera Core Browser workspace verification and build orchestration tasks"
)]
pub struct Cli {
    /// Override repository root directory (defaults to workspace manifest parent).
    #[arg(long)]
    pub repo_root: Option<PathBuf>,

    #[command(subcommand)]
    pub command: TaskCommand,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// Verify NCB-2 schemas, golden fixtures, theme tokens, engine manifests, and license inventory.
    ContractsCheck {
        /// Regenerate `contracts/ncb-2/schemas/*.json` from `core-contracts` before verifying.
        #[arg(long)]
        update_schemas: bool,
    },
    /// Verify the checked-in NCB-2 conformance bundle.
    ConformanceBundle {
        /// Regenerate the bundle from the current contract files.
        #[arg(long)]
        write: bool,
    },
    /// Measure host OS, CPU, RAM, disk, and toolchain readiness for a target engine build.
    EnginePreflight {
        #[arg(long, value_enum)]
        target: TargetArg,
        #[arg(long)]
        work_dir: Option<PathBuf>,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        free_disk_before_cleanup_mib: Option<u64>,
    },
    /// Execute bounded Chromium source acquisition, verification, checkpointing, or stage build.
    EngineBuild {
        #[arg(long, value_enum)]
        target: TargetArg,
        #[arg(long, value_enum, default_value = "acquire-and-verify")]
        mode: BuildModeArg,
        #[arg(long, default_value_t = 1)]
        stage_index: u32,
        #[arg(long)]
        cold_bootstrap: bool,
        #[arg(long)]
        work_dir: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        archive_path: Option<PathBuf>,
    },
    /// Run native relocated Chromium smoke acceptance against an extracted package directory.
    NativeSmoke {
        #[arg(long)]
        package_dir: PathBuf,
    },
    /// Validate docs/acceptance/matrix.json and docs/acceptance/report.md honesty and sync.
    AcceptanceCheck {
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Validate benchmark workloads and optionally measure the control plane or browser engines.
    Benchmark {
        #[arg(long)]
        measure_control_plane: bool,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        engine: Option<String>,
        #[arg(long)]
        engine_binary: Option<PathBuf>,
        #[arg(long)]
        unmodified_binary: Option<PathBuf>,
    },
    /// Sign release packages using the protected TUF role keys.
    TufRelease {
        #[arg(long)]
        version: String,
        #[arg(long, default_value_t = 1)]
        metadata_version: u64,
        #[arg(long)]
        publish_dir: PathBuf,
        #[arg(long)]
        root_metadata: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
    },
    /// Verify signed TUF metadata against a trusted root and optionally check package bytes.
    TufVerify {
        #[arg(long)]
        root_metadata: PathBuf,
        #[arg(long)]
        metadata_dir: PathBuf,
        #[arg(long)]
        artifacts_dir: Option<PathBuf>,
    },
    /// Package Windows release binaries (portable ZIP, WiX v4 MSI, standalone CLI, checksums, manifest).
    PackageWindows {
        #[arg(long)]
        bin_dir: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
        #[arg(long)]
        version: String,
        #[arg(long, default_value = "x64")]
        arch: String,
    },
    /// Package Linux release binaries (CLI tarball, optional DEB/AppImage, checksums, manifest).
    PackageLinux {
        #[arg(long)]
        bin_dir: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
        #[arg(long)]
        version: String,
        #[arg(long, default_value = "x86_64")]
        arch: String,
    },
}
