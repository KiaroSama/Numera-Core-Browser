//! Rust workspace orchestration and verification tasks for Numera Core Browser.

mod acceptance;
mod benchmark;
mod build;
mod conformance;
mod contracts;
mod device_catalog;
mod evidence;
mod firefox_manifests;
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
    let extract_dir = sources_dir.join(format!("src-{}", pin.upstream_version));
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

    match mode {
        BuildModeArg::AcquireAndVerify => {
            fs::create_dir_all(&stage_dir)
                .map_err(|err| format!("failed to create {}: {err}", stage_dir.display()))?;
            let meta_path = stage_dir.join("source-provenance.json");
            let provenance = serde_json::json!({
                "upstream_version": pin.upstream_version,
                "git_revision": pin.git_revision,
                "tarball_sha256": digests.sha256,
                "tarball_sha512": digests.sha512,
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
                source_tarball_sha256: Some(digests.sha256),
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
            let linux = target == BuildTarget::LinuxX8664;
            if linux {
                for (script, args) in [
                    ("tools/clang/scripts/update.py", &[][..]),
                    ("tools/rust/update_rust.py", &[][..]),
                    (
                        "build/linux/sysroot_scripts/install-sysroot.py",
                        &["--arch=amd64"][..],
                    ),
                ] {
                    if !extract_dir.join(script).is_file() {
                        return Err(format!("Chromium is missing bootstrap script {script}"));
                    }
                    eprintln!("Provisioning Chromium toolchain: {script}");
                    let status = Command::new("python3")
                        .arg(script)
                        .args(args)
                        .current_dir(&extract_dir)
                        .status()
                        .map_err(|err| format!("failed to start {script}: {err}"))?;
                    if !status.success() {
                        return Err(format!("{script} failed with status {status}"));
                    }
                }
                let node_dir = extract_dir.join("third_party/node/linux");
                if !node_dir.join("node-linux-x64/bin/node").is_file() {
                    fs::create_dir_all(&node_dir).map_err(|err| {
                        format!("failed to create Chromium Node directory: {err}")
                    })?;
                    eprintln!("Provisioning pinned Chromium Node runtime");
                    let status = Command::new("python3")
                        .args(["-I", "-c", concat!(
                            "import hashlib, io, tarfile, urllib.request\n",
                            "url = 'https://storage.googleapis.com/chromium-nodejs/744e6926ffdd4a4fb2080ae2b9ce4575490261e7?generation=1767604834866657'\n",
                            "with urllib.request.urlopen(url, timeout=120) as response:\n",
                            "    data = response.read(53566971)\n",
                            "if len(data) != 53566970 or hashlib.sha256(data).hexdigest() != 'bdea62a6857735d62165ec97242d79a693564c72d551890c4d009d2355abf14c':\n",
                            "    raise SystemExit('Pinned Chromium Node artifact failed verification')\n",
                            "with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:\n",
                            "    archive.extractall(filter='data')\n",
                        )])
                        .current_dir(&node_dir)
                        .status()
                        .map_err(|err| format!("failed to start Chromium Node setup: {err}"))?;
                    if !status.success() || !node_dir.join("node-linux-x64/bin/node").is_file() {
                        return Err(format!(
                            "Chromium Node setup did not produce the pinned executable ({status})"
                        ));
                    }
                }
            }
            let output_root = if linux {
                extract_dir.as_path()
            } else {
                work_dir
            };
            let out_release = output_root.join("out").join("Release");
            fs::create_dir_all(&out_release)
                .map_err(|err| format!("failed to create {}: {err}", out_release.display()))?;
            let mut gn_lines = Vec::new();
            for (k, v) in &cfg.gn_args {
                let rendered = match v {
                    crate::build::GnArgValue::Bool(b) => b.to_string(),
                    crate::build::GnArgValue::Int(i) => i.to_string(),
                    crate::build::GnArgValue::Str(s) => format!("\"{}\"", s.replace('"', "\\\"")),
                };
                gn_lines.push(format!("{k} = {rendered}"));
            }
            fs::write(
                out_release.join("args.gn"),
                format!("{}\n", gn_lines.join("\n")),
            )
            .map_err(|err| format!("failed to write args.gn: {err}"))?;

            if linux {
                let cpython_bin = extract_dir.join("third_party/cpython3/host/bin");
                fs::create_dir_all(&cpython_bin).map_err(|err| {
                    format!("failed to create Chromium cpython3 directory: {err}")
                })?;
                let cpython_link = cpython_bin.join("python3");
                if !cpython_link.exists() {
                    let link_status = Command::new("ln")
                        .args(["-sf", "/usr/bin/python3"])
                        .arg(&cpython_link)
                        .status()
                        .map_err(|err| format!("failed to symlink cpython3 host python3: {err}"))?;
                    if !link_status.success() {
                        return Err(format!(
                            "failed to symlink cpython3 host python3: status {link_status}"
                        ));
                    }
                }
                if let Some(dawn_go) = std::env::var_os("NUMERA_CHROMIUM_DAWN_GO") {
                    let dawn_golang = extract_dir.join("third_party/dawn/tools/golang");
                    fs::create_dir_all(&dawn_golang).map_err(|err| {
                        format!("failed to create Chromium Dawn golang directory: {err}")
                    })?;
                    let dawn_link = dawn_golang.join("linux-amd64");
                    let link_status = Command::new("ln")
                        .arg("-sfn")
                        .arg(&dawn_go)
                        .arg(&dawn_link)
                        .status()
                        .map_err(|err| format!("failed to symlink Dawn Go toolchain: {err}"))?;
                    if !link_status.success() {
                        return Err(format!(
                            "failed to symlink Dawn Go toolchain: status {link_status}"
                        ));
                    }
                }
            }

            let gn = if linux {
                std::env::var_os("NUMERA_CHROMIUM_GN").unwrap_or_else(|| "gn".into())
            } else {
                "gn".into()
            };
            eprintln!("Generating Chromium build files with GN");
            let mut gn_cmd = Command::new(gn);
            gn_cmd.arg("gen");
            if linux {
                gn_cmd.arg("--script-executable=/usr/bin/python3");
            }
            let gn_status = gn_cmd
                .arg(&out_release)
                .current_dir(&extract_dir)
                .status()
                .map_err(|err| format!("failed to run gn gen: {err}"))?;
            if !gn_status.success() {
                return Err(format!("gn gen failed with status {gn_status}"));
            }
            let ninja_target = if linux && stage_index == 1 && stage_index < cfg.checkpoint_stages {
                "third_party/blink/renderer/platform/wtf:wtf"
            } else {
                "chrome"
            };
            eprintln!("Compiling Chromium target {ninja_target} with Ninja");
            let mut ninja = Command::new(if linux { "/usr/bin/ninja" } else { "ninja" });
            if linux {
                ninja.args(["-j", "4"]);
            }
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

            fs::create_dir_all(&stage_dir)
                .map_err(|err| format!("failed to create {}: {err}", stage_dir.display()))?;
            fs::write(
                stage_dir.join("stage-complete.txt"),
                format!("stage={stage_index}\n"),
            )
            .map_err(|err| format!("failed to write stage marker: {err}"))?;
            create_checkpoint(
                &stage_dir,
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
                    checkpoint_dirs.push(work_dir.join("checkpoints").join(format!("stage-{s}")));
                }
                let entrypoint_relpath = match target {
                    HostPlatform::WindowsX8664 => "runtime/chrome.exe".to_owned(),
                    HostPlatform::LinuxX8664 => "runtime/chrome".to_owned(),
                };
                let req = BuildRequest {
                    target,
                    input_key: input_key.clone(),
                    upstream_version: pin.upstream_version.clone(),
                    git_revision: pin.git_revision.clone(),
                    total_stages: cfg.checkpoint_stages,
                    checkpoint_dirs,
                    runtime_dir: out_release,
                    entrypoint_relpath,
                    source_lock_sha256: manifests.source_lock_sha256.clone(),
                    notice_paths: vec!["runtime/LICENSES.chromium.html".to_owned()],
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
                source_tarball_sha256: Some(digests.sha256),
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
            publish_dir,
            root_metadata,
            output_dir,
        } => tuf_release::generate_tuf_release(&version, &publish_dir, &root_metadata, &output_dir)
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
