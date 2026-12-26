//! Rust workspace orchestration and verification tasks for Numera Core Browser.

mod acceptance;
mod benchmark;
mod build;
mod conformance;
mod contracts;
mod device_catalog;
mod evidence;
mod firefox_manifests;
mod gcp_runner;
mod identity_inventory;
mod packaging_check;
mod release_channels;
mod tuf_release;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand, ValueEnum};
use core_domain::HostPlatform;
use jiff::Timestamp;
use serde::Serialize;

use crate::build::checkpoint::{create_checkpoint, verify_checkpoint};
use crate::build::package::{
    BuildRequest, assert_not_production_approved, build_engine, package_engine,
};
use crate::build::preflight::inspect_builder;
use crate::build::source::{acquire_sources, verify_tarball_digests};
use crate::build::{BuildTarget, compute_input_key, load_and_validate_chromium_manifests};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TargetArg {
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
enum BuildModeArg {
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
struct Cli {
    /// Override repository root directory (defaults to workspace manifest parent).
    #[arg(long)]
    repo_root: Option<PathBuf>,

    #[command(subcommand)]
    command: TaskCommand,
}

#[derive(Debug, Subcommand)]
enum TaskCommand {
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
}

#[derive(Debug, Serialize)]
struct StageExecutionReport {
    mode: &'static str,
    target: BuildTarget,
    upstream_version: String,
    git_revision: String,
    input_key: String,
    stage_index: u32,
    total_stages: u32,
    cold_bootstrap: bool,
    checkpoint_dir: String,
    source_tarball_sha256: Option<String>,
    package_manifest: Option<String>,
    timestamp_utc: String,
}

fn resolve_repo_root(override_root: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(root) = override_root {
        return Ok(root);
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .ok_or_else(|| "cannot resolve workspace root from CARGO_MANIFEST_DIR".to_owned())
}

fn emit_json<T: Serialize>(value: &T, output: Option<&Path>) -> Result<(), String> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|err| format!("failed to serialize report JSON: {err}"))?;
    if let Some(path) = output {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
        }
        fs::write(path, format!("{rendered}\n"))
            .map_err(|err| format!("failed to write {}: {err}", path.display()))?;
    }
    println!("{rendered}");
    Ok(())
}

fn run_engine_preflight(
    repo_root: &Path,
    target: BuildTarget,
    work_dir: Option<PathBuf>,
    output: Option<PathBuf>,
    before_cleanup_mib: Option<u64>,
) -> Result<(), String> {
    let manifests = load_and_validate_chromium_manifests(repo_root)?;
    let cfg = manifests
        .build_configs
        .get(&target)
        .ok_or_else(|| format!("missing Chromium build config for {target:?}"))?;
    let probe_dir = work_dir.unwrap_or_else(|| repo_root.to_path_buf());
    fs::create_dir_all(&probe_dir)
        .map_err(|err| format!("failed to ensure work_dir {}: {err}", probe_dir.display()))?;
    let mut report = inspect_builder(target, &probe_dir, cfg.min_free_disk_gib, cfg.min_ram_gib)?;
    if let Some(before_mib) = before_cleanup_mib {
        let measured_after = report.free_disk_before_cleanup_mib;
        report.free_disk_before_cleanup_mib = before_mib;
        report.free_disk_after_cleanup_mib = Some(measured_after);
    }
    emit_json(&report, output.as_deref())
}

fn download_tarball(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
    }
    let status = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--retry",
            "3",
            "--output",
        ])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|err| format!("failed to spawn curl for {url}: {err}"))?;
    if !status.success() {
        return Err(format!(
            "curl failed downloading {url} with status {status}"
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_engine_build(
    repo_root: &Path,
    target: BuildTarget,
    mode: BuildModeArg,
    stage_index: u32,
    cold_bootstrap: bool,
    work_dir: &Path,
    output: &Path,
    archive_path: Option<PathBuf>,
) -> Result<(), String> {
    let manifests = load_and_validate_chromium_manifests(repo_root)?;
    let pin = manifests
        .source_lock
        .targets
        .get(&target)
        .ok_or_else(|| format!("missing source lock entry for {target:?}"))?;
    let cfg = manifests
        .build_configs
        .get(&target)
        .ok_or_else(|| format!("missing build config entry for {target:?}"))?;
    let input_key = compute_input_key(
        &manifests,
        target,
        &manifests.source_lock.depot_tools.revision,
    )?;

    fs::create_dir_all(work_dir)
        .map_err(|err| format!("failed to create work_dir {}: {err}", work_dir.display()))?;

    let stage_dir = work_dir
        .join("checkpoints")
        .join(format!("stage-{stage_index}"));
    if !cold_bootstrap && stage_index > 1 {
        let prev_dir = work_dir
            .join("checkpoints")
            .join(format!("stage-{}", stage_index - 1));
        verify_checkpoint(&prev_dir, target, &input_key, stage_index - 1)?;
    }

    let sources_dir = work_dir.join("sources");
    let extract_dir = sources_dir.join(format!("src-{}", pin.upstream_version));
    let resuming_prepared = matches!(mode, BuildModeArg::StageBuild)
        && build::stage_runtime::can_resume_prepared_build(
            &extract_dir,
            target,
            &input_key,
            &pin.upstream_version,
            &pin.tarball_sha256,
        );

    let source_sha256 = if resuming_prepared {
        eprintln!(
            "Resuming verified Chromium build tree at {} (skipping extract, patch, toolchain, and gn gen)",
            extract_dir.display()
        );
        pin.tarball_sha256.clone()
    } else {
        let staged_archive = match archive_path {
            Some(path) => path,
            None => {
                let filename = format!("chromium-{}-lite.tar.xz", pin.upstream_version);
                let target_archive = sources_dir.join(filename);
                if !target_archive.is_file() {
                    download_tarball(&pin.tarball_url, &target_archive)?;
                }
                target_archive
            }
        };

        let digests =
            verify_tarball_digests(&staged_archive, &pin.tarball_sha256, &pin.tarball_sha512)?;
        if extract_dir.exists() {
            fs::remove_dir_all(&extract_dir).map_err(|err| {
                format!(
                    "failed to clear stale extraction {}: {err}",
                    extract_dir.display()
                )
            })?;
        }
        let _inventory = acquire_sources(pin, &staged_archive, &extract_dir)?;
        build::source::apply_patch_series(repo_root, &extract_dir, &manifests.patch_series)?;
        digests.sha256
    };

    match mode {
        BuildModeArg::AcquireAndVerify => {
            fs::create_dir_all(&stage_dir)
                .map_err(|err| format!("failed to create {}: {err}", stage_dir.display()))?;
            let meta_path = stage_dir.join("source-provenance.json");
            let provenance = serde_json::json!({
                "upstream_version": pin.upstream_version,
                "git_revision": pin.git_revision,
                "tarball_sha256": source_sha256,
                "tarball_sha512": pin.tarball_sha512,
                "input_key": input_key.as_str(),
            });
            fs::write(
                &meta_path,
                serde_json::to_vec_pretty(&provenance).map_err(|e| e.to_string())?,
            )
            .map_err(|err| format!("failed to write {}: {err}", meta_path.display()))?;
            create_checkpoint(
                &stage_dir,
                target,
                &input_key,
                stage_index,
                cfg.checkpoint_stages,
                cold_bootstrap,
            )?;
            let report = StageExecutionReport {
                mode: "acquire-and-verify",
                target,
                upstream_version: pin.upstream_version.clone(),
                git_revision: pin.git_revision.clone(),
                input_key: input_key.as_str().to_owned(),
                stage_index,
                total_stages: cfg.checkpoint_stages,
                cold_bootstrap,
                checkpoint_dir: stage_dir.display().to_string(),
                source_tarball_sha256: Some(source_sha256),
                package_manifest: None,
                timestamp_utc: Timestamp::now().to_string(),
            };
            emit_json(&report, Some(output))
        }
        BuildModeArg::StageBuild => {
            let preflight =
                inspect_builder(target, work_dir, cfg.min_free_disk_gib, cfg.min_ram_gib)?;
            if !preflight.feasible {
                return Err(format!(
                    "stage-build blocked by host preflight: {}",
                    preflight.blockers.join("; ")
                ));
            }
            let out_release = extract_dir.join("out").join("Release");
            let linux = target == BuildTarget::LinuxX8664;
            if !resuming_prepared {
                build::chromium_toolchain::provision_chromium_toolchain(target, &extract_dir)?;
                fs::create_dir_all(&out_release)
                    .map_err(|err| format!("failed to create {}: {err}", out_release.display()))?;
                let mut gn_lines = Vec::new();
                for (k, v) in &cfg.gn_args {
                    let rendered = match v {
                        crate::build::GnArgValue::Bool(b) => b.to_string(),
                        crate::build::GnArgValue::Int(i) => i.to_string(),
                        crate::build::GnArgValue::Str(s) => {
                            format!("\"{}\"", s.replace('"', "\\\""))
                        }
                    };
                    gn_lines.push(format!("{k} = {rendered}"));
                }
                if let Some(wrapper) = resolve_cc_wrapper()? {
                    let escaped = wrapper
                        .display()
                        .to_string()
                        .replace('\\', "/")
                        .replace('"', "\\\"");
                    eprintln!("Enabling Chromium compiler cache wrapper: {escaped}");
                    gn_lines.push(format!("cc_wrapper = \"{escaped}\""));
                }
                fs::write(
                    out_release.join("args.gn"),
                    format!("{}\n", gn_lines.join("\n")),
                )
                .map_err(|err| format!("failed to write args.gn: {err}"))?;

                let gn = build::chromium_toolchain::resolve_gn_program();
                eprintln!("Generating Chromium build files with GN");
                let mut gn_cmd = Command::new(gn);
                gn_cmd.arg("gen");
                let python_exec = build::chromium_toolchain::resolve_python_program(target);
                if linux || Path::new(&python_exec).is_absolute() {
                    let mut flag = std::ffi::OsString::from("--script-executable=");
                    flag.push(&python_exec);
                    gn_cmd.arg(flag);
                }
                let gn_status = gn_cmd
                    .arg(&out_release)
                    .current_dir(&extract_dir)
                    .status()
                    .map_err(|err| format!("failed to run gn gen: {err}"))?;
                if !gn_status.success() {
                    return Err(format!("gn gen failed with status {gn_status}"));
                }
                build::stage_runtime::write_prepared_marker(
                    &extract_dir,
                    &build::stage_runtime::PreparedBuildMarker {
                        input_key: input_key.as_str().to_owned(),
                        upstream_version: pin.upstream_version.clone(),
                        target,
                        tarball_sha256: source_sha256.clone(),
                    },
                )?;
            }
            let ninja_target = if linux && stage_index == 1 && stage_index < cfg.checkpoint_stages {
                "third_party/blink/renderer/platform/wtf:wtf"
            } else {
                "chrome"
            };
            let ninja_jobs = build::stage_runtime::resolve_ninja_jobs(target);
            eprintln!("Compiling Chromium target {ninja_target} with Ninja (-j {ninja_jobs})");
            let ninja_prog = build::chromium_toolchain::resolve_ninja_program(target);
            let mut ninja = Command::new(ninja_prog);
            ninja.args(["-j", &ninja_jobs.to_string()]);
            let ninja_status = ninja
                .arg("-C")
                .arg(&out_release)
                .arg(ninja_target)
                .current_dir(&extract_dir)
                .status()
                .map_err(|err| format!("failed to run ninja: {err}"))?;
            if !ninja_status.success() {
                return Err(format!(
                    "ninja {ninja_target} build failed with status {ninja_status}"
                ));
            }

            let checkpoints_root = work_dir.join("checkpoints");
            build::stage_runtime::write_stage_checkpoints(
                &checkpoints_root,
                target,
                &input_key,
                stage_index,
                cfg.checkpoint_stages,
                cold_bootstrap,
            )?;

            let mut package_manifest_path = None;
            if stage_index == cfg.checkpoint_stages {
                let mut checkpoint_dirs = Vec::new();
                for s in 1..=cfg.checkpoint_stages {
                    checkpoint_dirs.push(checkpoints_root.join(format!("stage-{s}")));
                }
                let runtime_stage_dir = work_dir.join("runtime-stage");
                let staged = build::stage_runtime::stage_chromium_runtime(
                    target,
                    &out_release,
                    &extract_dir,
                    &runtime_stage_dir,
                )?;
                let req = BuildRequest {
                    target,
                    input_key: input_key.clone(),
                    upstream_version: pin.upstream_version.clone(),
                    git_revision: pin.git_revision.clone(),
                    total_stages: cfg.checkpoint_stages,
                    checkpoint_dirs,
                    runtime_dir: staged.stage_dir,
                    entrypoint_relpath: staged.entrypoint_relpath,
                    source_lock_sha256: manifests.source_lock_sha256.clone(),
                    notice_paths: vec![staged.notice_relpath],
                };
                let ev = build_engine(&req)?;
                let pkg_dir = work_dir.join("package");
                let pkg = package_engine(&ev, &pkg_dir)?;
                if assert_not_production_approved(&pkg).is_ok() {
                    return Err(
                        "unsigned development package unexpectedly passed production guard"
                            .to_owned(),
                    );
                }
                package_manifest_path =
                    Some(pkg_dir.join("package-manifest.json").display().to_string());
            }

            let report = StageExecutionReport {
                mode: "stage-build",
                target,
                upstream_version: pin.upstream_version.clone(),
                git_revision: pin.git_revision.clone(),
                input_key: input_key.as_str().to_owned(),
                stage_index,
                total_stages: cfg.checkpoint_stages,
                cold_bootstrap,
                checkpoint_dir: stage_dir.display().to_string(),
                source_tarball_sha256: Some(source_sha256),
                package_manifest: package_manifest_path,
                timestamp_utc: Timestamp::now().to_string(),
            };
            emit_json(&report, Some(output))
        }
    }
}

fn run_native_smoke(repo_root: &Path, package_dir: &Path) -> Result<(), String> {
    let manifest_path = package_dir.join("package-manifest.json");
    if !manifest_path.is_file() {
        return Err(format!(
            "package manifest missing at {}",
            manifest_path.display()
        ));
    }
    let status = Command::new("cargo")
        .args([
            "test",
            "--locked",
            "-p",
            "core-acceptance",
            "--test",
            "chromium_smoke",
            "--",
            "--nocapture",
        ])
        .env("NUMERA_CHROMIUM_PACKAGE_DIR", package_dir)
        .current_dir(repo_root)
        .status()
        .map_err(|err| format!("failed to run cargo test chromium_smoke: {err}"))?;
    if !status.success() {
        return Err(format!("native-smoke failed with status {status}"));
    }
    Ok(())
}

fn resolve_cc_wrapper() -> Result<Option<PathBuf>, String> {
    let Some(raw) = std::env::var_os("NUMERA_CC_WRAPPER").filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    validate_cc_wrapper_path(PathBuf::from(raw)).map(Some)
}

fn validate_cc_wrapper_path(path: PathBuf) -> Result<PathBuf, String> {
    const ALLOWED: [&str; 4] = ["sccache", "sccache.exe", "ccache", "ccache.exe"];
    if !path.is_absolute() {
        return Err("NUMERA_CC_WRAPPER must be an absolute path.".into());
    }
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return Err("NUMERA_CC_WRAPPER must name an allowlisted compiler cache binary.".into());
    };
    if !ALLOWED.contains(&name.as_str()) {
        return Err(format!(
            "NUMERA_CC_WRAPPER filename '{name}' is not allowlisted."
        ));
    }
    let meta = fs::symlink_metadata(&path)
        .map_err(|err| format!("Cannot inspect NUMERA_CC_WRAPPER: {err}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("NUMERA_CC_WRAPPER must point to a regular non-symlink file.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("NUMERA_CC_WRAPPER must not be a reparse point.".into());
        }
    }
    Ok(path)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let repo_root = match resolve_repo_root(cli.repo_root) {
        Ok(root) => root,
        Err(err) => {
            eprintln!("[ERROR] xtask: {err}");
            return ExitCode::from(5);
        }
    };

    let outcome = match cli.command {
        TaskCommand::ContractsCheck { update_schemas } => {
            contracts::run_contracts_check(&repo_root, update_schemas)
                .and_then(|record| emit_json(&record, None))
        }
        TaskCommand::ConformanceBundle { write } => {
            let bundle = if write {
                conformance::write_bundle(&repo_root)
            } else {
                conformance::verify_bundle(&repo_root)
            };
            bundle.and_then(|bundle| emit_json(&bundle, None))
        }
        TaskCommand::EnginePreflight {
            target,
            work_dir,
            output,
            free_disk_before_cleanup_mib,
        } => run_engine_preflight(
            &repo_root,
            target.into(),
            work_dir,
            output,
            free_disk_before_cleanup_mib,
        ),
        TaskCommand::EngineBuild {
            target,
            mode,
            stage_index,
            cold_bootstrap,
            work_dir,
            output,
            archive_path,
        } => run_engine_build(
            &repo_root,
            target.into(),
            mode,
            stage_index,
            cold_bootstrap,
            &work_dir,
            &output,
            archive_path,
        ),
        TaskCommand::NativeSmoke { package_dir } => run_native_smoke(&repo_root, &package_dir),
        TaskCommand::AcceptanceCheck { output } => acceptance::verify_acceptance_matrix(&repo_root)
            .and_then(|summary| emit_json(&summary, output.as_deref())),
        TaskCommand::Benchmark {
            measure_control_plane,
            output,
            engine,
            engine_binary,
            unmodified_binary,
        } => {
            let report =
                if engine.is_none() && engine_binary.is_none() && unmodified_binary.is_none() {
                    benchmark::run_benchmarks(&repo_root, measure_control_plane)
                } else {
                    benchmark::run_benchmarks_with_engines(
                        &repo_root,
                        measure_control_plane,
                        engine.as_deref(),
                        engine_binary.as_deref(),
                        unmodified_binary.as_deref(),
                    )
                };
            report.and_then(|report| emit_json(&report, output.as_deref()))
        }
        TaskCommand::TufRelease {
            version,
            metadata_version,
            publish_dir,
            root_metadata,
            output_dir,
        } => tuf_release::generate_tuf_release(
            &version,
            metadata_version,
            &publish_dir,
            &root_metadata,
            &output_dir,
        )
        .and_then(|summary| emit_json(&summary, None)),
        TaskCommand::TufVerify {
            root_metadata,
            metadata_dir,
            artifacts_dir,
        } => {
            tuf_release::verify_tuf_release(&root_metadata, &metadata_dir, artifacts_dir.as_deref())
                .and_then(|summary| emit_json(&summary, None))
        }
    };

    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[ERROR] xtask: {err}");
            ExitCode::from(5)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::validate_cc_wrapper_path;
    use std::path::PathBuf;

    #[test]
    fn validates_cc_wrapper_allowlist_and_regular_file() -> Result<(), Box<dyn std::error::Error>> {
        assert!(validate_cc_wrapper_path(PathBuf::from("sccache")).is_err());
        let temp = tempfile::tempdir()?;
        let bad = temp.path().join("evil.exe");
        std::fs::write(&bad, b"stub")?;
        assert!(validate_cc_wrapper_path(bad).is_err());

        for name in ["sccache", "sccache.exe", "ccache", "ccache.exe"] {
            let good = temp.path().join(name);
            std::fs::write(&good, b"stub")?;
            assert_eq!(validate_cc_wrapper_path(good.clone())?, good);
        }
        Ok(())
    }
}
