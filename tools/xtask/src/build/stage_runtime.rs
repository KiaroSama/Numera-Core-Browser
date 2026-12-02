//! Filtered Chromium runtime staging, Ninja job scaling, and single-shot checkpoint synthesis.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    BuildInputKey, BuildTarget,
    checkpoint::{create_checkpoint, validate_relative_path},
};

/// Build intermediate directories inside `out/Release` that are never staged for runtime packaging.
pub const EXCLUDED_DIRS: &[&str] = &[
    "obj",
    "gen",
    "clang_x64",
    "thinlto-cache",
    "pyproto",
    "newlib_pnacl",
    "glibc_x64",
    "irt_x64",
];

const ALLOWED_SUBDIRS: &[&str] = &["locales", "MEIPreload", "resources", "swiftshader"];
const NOTICE_FILENAME: &str = "LICENSES.chromium.html";

/// Provision pinned Chromium 158.0.8127.88 Linux GCS dependencies omitted from `-lite.tar.xz`.
///
/// Installs `third_party/llvm-libclang` (required by V8 `gen/v8/metagen/layouts.json`)
/// and `third_party/node/node_modules` (WebUI build toolchain) with exact byte-size and
/// SHA-256 verification from Chromium `158.0.8127.88` `DEPS`.
pub fn provision_linux_gcs_deps(extract_dir: &Path) -> Result<(), String> {
    let libclang_dir = extract_dir.join("third_party/llvm-libclang");
    let cindex = libclang_dir.join("bindings/python/clang/cindex.py");
    if !cindex.is_file() {
        fs::create_dir_all(&libclang_dir)
            .map_err(|err| format!("failed to create {}: {err}", libclang_dir.display()))?;
        eprintln!("Provisioning pinned Chromium llvm-libclang (DEPS 158.0.8127.88)");
        let status = Command::new("python3")
            .args([
                "-I",
                "-c",
                concat!(
                    "import hashlib, io, tarfile, urllib.request\n",
                    "url = 'https://storage.googleapis.com/chromium-browser-clang/Linux_x64/rust-libclang-8a9dd7abdf013ec10cfeaaa3685feba18ef1c90c-1-llvmorg-24-init-14453-ge063be79.tar.xz?generation=1792086677820729'\n",
                    "with urllib.request.urlopen(url, timeout=180) as response:\n",
                    "    data = response.read(23017533)\n",
                    "if len(data) != 23017532 or hashlib.sha256(data).hexdigest() != '505dfa0b8c6c7abb332437c83e1ba169595e53aa8eef8f0aa1ea7adce4576835':\n",
                    "    raise SystemExit('Pinned Chromium llvm-libclang archive failed verification')\n",
                    "with tarfile.open(fileobj=io.BytesIO(data), mode='r:xz') as archive:\n",
                    "    archive.extractall(filter='data')\n",
                ),
            ])
            .current_dir(&libclang_dir)
            .status()
            .map_err(|err| format!("failed to start Chromium llvm-libclang setup: {err}"))?;
        if !status.success() || !cindex.is_file() {
            return Err(format!(
                "Chromium llvm-libclang setup did not produce {} ({status})",
                cindex.display()
            ));
        }
    }

    let node_dir = extract_dir.join("third_party/node");
    let node_modules = node_dir.join("node_modules");
    if !node_modules.join("typescript").is_dir() {
        fs::create_dir_all(&node_dir)
            .map_err(|err| format!("failed to create {}: {err}", node_dir.display()))?;
        eprintln!("Provisioning pinned Chromium WebUI node_modules (DEPS 158.0.8127.88)");
        let status = Command::new("python3")
            .args([
                "-I",
                "-c",
                concat!(
                    "import hashlib, io, os, tarfile, urllib.request\n",
                    "url = 'https://storage.googleapis.com/chromium-nodejs/8b170cc9b6a9725b4082b7b2255ca797bc80ea5f?generation=1792004641957491'\n",
                    "with urllib.request.urlopen(url, timeout=180) as response:\n",
                    "    data = response.read(11436047)\n",
                    "if len(data) != 11436046 or hashlib.sha256(data).hexdigest() != '5b5e38c58094ee898b1eceb29df7d3a2a2e6b07add6a05b4c554eef0dfb56465':\n",
                    "    raise SystemExit('Pinned Chromium node_modules archive failed verification')\n",
                    "with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:\n",
                    "    names = [m.name.lstrip('./') for m in archive.getmembers() if m.name]\n",
                    "    target = '.' if any(n == 'node_modules' or n.startswith('node_modules/') for n in names) else 'node_modules'\n",
                    "    os.makedirs(target, exist_ok=True)\n",
                    "    archive.extractall(path=target, filter='data')\n",
                ),
            ])
            .current_dir(&node_dir)
            .status()
            .map_err(|err| format!("failed to start Chromium node_modules setup: {err}"))?;
        if !status.success() || !node_modules.is_dir() {
            return Err(format!(
                "Chromium node_modules setup did not populate {} ({status})",
                node_modules.display()
            ));
        }
    }
    Ok(())
}

/// Summary of a staged Chromium runtime ready for `build_engine` / `package_engine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedChromiumRuntime {
    pub stage_dir: PathBuf,
    pub entrypoint_relpath: String,
    pub notice_relpath: String,
    pub staged_files: usize,
}

/// Resolve Ninja parallelism (`-j`) from `NUMERA_NINJA_JOBS` or host logical CPUs.
pub fn resolve_ninja_jobs(target: BuildTarget) -> usize {
    if let Ok(raw) = std::env::var("NUMERA_NINJA_JOBS")
        && let Ok(parsed) = raw.trim().parse::<usize>()
        && (1..=64).contains(&parsed)
    {
        return parsed;
    }
    let cpus = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(4);
    default_ninja_jobs(target, cpus)
}

/// Clamp logical CPU count to a safe Ninja job budget per target platform.
pub fn default_ninja_jobs(target: BuildTarget, available_cpus: usize) -> usize {
    match target {
        BuildTarget::LinuxX8664 => available_cpus.clamp(4, 28),
        BuildTarget::WindowsX8664 => available_cpus.clamp(4, 16),
    }
}

/// Create verified checkpoint manifests for either a single stage or a single-shot full build.
///
/// When `cold_bootstrap && stage_index == total_stages && total_stages > 1`, every stage
/// `1..=total_stages` is recorded with `cold_bootstrap = (stage == 1)` so `build_engine`
/// can verify the full checkpoint chain produced by one high-core builder run.
pub fn write_stage_checkpoints(
    checkpoints_root: &Path,
    target: BuildTarget,
    input_key: &BuildInputKey,
    stage_index: u32,
    total_stages: u32,
    cold_bootstrap: bool,
) -> Result<(), String> {
    if cold_bootstrap && stage_index == total_stages && total_stages > 1 {
        for stage in 1..=total_stages {
            let dir = checkpoints_root.join(format!("stage-{stage}"));
            reset_dir(&dir)?;
            fs::write(
                dir.join("stage-complete.txt"),
                format!("stage={stage}\nfull_single_shot=true\n"),
            )
            .map_err(|err| format!("failed to write stage marker: {err}"))?;
            create_checkpoint(&dir, target, input_key, stage, total_stages, stage == 1)?;
        }
        return Ok(());
    }

    let dir = checkpoints_root.join(format!("stage-{stage_index}"));
    reset_dir(&dir)?;
    fs::write(
        dir.join("stage-complete.txt"),
        format!("stage={stage_index}\n"),
    )
    .map_err(|err| format!("failed to write stage marker: {err}"))?;
    create_checkpoint(
        &dir,
        target,
        input_key,
        stage_index,
        total_stages,
        cold_bootstrap,
    )?;
    Ok(())
}

/// Stage deployable Chromium runtime files from `out_release` into a clean `stage_dir`.
///
/// Excludes build intermediates (`obj/`, `gen/`, `clang_x64/`, `thinlto-cache/`, object/ninja
/// files), materializes regular files (no symlinks), and guarantees `LICENSES.chromium.html`.
pub fn stage_chromium_runtime(
    target: BuildTarget,
    out_release: &Path,
    source_dir: &Path,
    stage_dir: &Path,
) -> Result<StagedChromiumRuntime, String> {
    let entrypoint_name = match target {
        BuildTarget::LinuxX8664 => "chrome",
        BuildTarget::WindowsX8664 => "chrome.exe",
    };
    let entrypoint_src = out_release.join(entrypoint_name);
    let entrypoint_ok = fs::metadata(&entrypoint_src)
        .map(|meta| meta.is_file())
        .unwrap_or(false);
    if !entrypoint_ok {
        return Err(format!(
            "Compiled Chromium entrypoint is missing at {}",
            entrypoint_src.display()
        ));
    }

    reset_dir(stage_dir)?;
    let mut staged_files = 0usize;
    let mut seen_root = BTreeSet::new();

    let entries = fs::read_dir(out_release)
        .map_err(|err| format!("failed to list {}: {err}", out_release.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read build output entry: {err}"))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || validate_relative_path(&name).is_err() {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            if is_excluded_dir(&name) || !is_allowed_subdir(&name) {
                continue;
            }
            if !seen_root.insert(name.to_ascii_lowercase()) {
                continue;
            }
            staged_files += stage_subdir(&path, &stage_dir.join(&name))?;
        } else if meta.is_file() && should_stage_root_file(target, &name) {
            if !seen_root.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let dest = stage_dir.join(&name);
            fs::copy(&path, &dest).map_err(|err| {
                format!(
                    "failed to stage runtime file {} -> {}: {err}",
                    path.display(),
                    dest.display()
                )
            })?;
            staged_files += 1;
        }
    }

    let notice_dest = stage_dir.join(NOTICE_FILENAME);
    if !notice_dest.is_file() {
        let html = render_chromium_notice_html(source_dir);
        fs::write(&notice_dest, html.as_bytes())
            .map_err(|err| format!("failed to write {}: {err}", notice_dest.display()))?;
        staged_files += 1;
    }

    Ok(StagedChromiumRuntime {
        stage_dir: stage_dir.to_path_buf(),
        entrypoint_relpath: format!("runtime/{entrypoint_name}"),
        notice_relpath: format!("runtime/{NOTICE_FILENAME}"),
        staged_files,
    })
}

fn reset_dir(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        fs::remove_dir_all(dir)
            .map_err(|err| format!("failed to clear {}: {err}", dir.display()))?;
    }
    fs::create_dir_all(dir).map_err(|err| format!("failed to create {}: {err}", dir.display()))
}

fn is_excluded_dir(name: &str) -> bool {
    EXCLUDED_DIRS
        .iter()
        .any(|dir| dir.eq_ignore_ascii_case(name))
}

fn is_allowed_subdir(name: &str) -> bool {
    ALLOWED_SUBDIRS
        .iter()
        .any(|dir| dir.eq_ignore_ascii_case(name))
}

fn stage_subdir(src_dir: &Path, dst_dir: &Path) -> Result<usize, String> {
    let entries = fs::read_dir(src_dir)
        .map_err(|err| format!("failed to list {}: {err}", src_dir.display()))?;
    let mut staged = 0usize;
    let mut seen = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read runtime subdir entry: {err}"))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || validate_relative_path(&name).is_err() {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        if meta.is_dir() {
            if is_excluded_dir(&name) {
                continue;
            }
            staged += stage_subdir(&path, &dst_dir.join(&name))?;
        } else if meta.is_file() && !is_excluded_artifact(&name) {
            fs::create_dir_all(dst_dir)
                .map_err(|err| format!("failed to create {}: {err}", dst_dir.display()))?;
            let dest = dst_dir.join(&name);
            fs::copy(&path, &dest).map_err(|err| {
                format!(
                    "failed to copy {} -> {}: {err}",
                    path.display(),
                    dest.display()
                )
            })?;
            staged += 1;
        }
    }
    Ok(staged)
}

fn is_excluded_artifact(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "args.gn"
            | "build.ninja"
            | "build.ninja.d"
            | "build.ninja.stamp"
            | "toolchain.ninja"
            | "compile_commands.json"
    ) || [
        ".o",
        ".obj",
        ".a",
        ".lib",
        ".d",
        ".stamp",
        ".ninja",
        ".ninja_deps",
        ".ninja_log",
        ".gn",
        ".gni",
        ".pdb",
        ".ilk",
        ".exp",
        ".rsp",
        ".py",
        ".pyc",
        ".map",
        ".toc",
        ".runtime_deps",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn should_stage_root_file(target: BuildTarget, name: &str) -> bool {
    if is_excluded_artifact(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "chrome"
            | "chrome.exe"
            | "chrome_crashpad_handler"
            | "chrome_crashpad_handler.exe"
            | "chrome_sandbox"
            | "chrome_proxy.exe"
            | "chrome_pwa_launcher.exe"
            | "elevation_service.exe"
            | "notification_helper.exe"
            | "icudtl.dat"
            | "v8_context_snapshot.bin"
            | "snapshot_blob.bin"
            | "vk_swiftshader_icd.json"
            | "licenses.chromium.html"
            | "product_logo_48.png"
    ) {
        return true;
    }
    if lower.ends_with(".pak")
        || lower.ends_with(".bin")
        || lower.ends_with(".dat")
        || lower.ends_with(".manifest")
        || lower.ends_with(".ico")
        || (lower.ends_with(".json") && lower.contains("icd"))
    {
        return true;
    }
    match target {
        BuildTarget::LinuxX8664 => lower.ends_with(".so") || lower.contains(".so."),
        BuildTarget::WindowsX8664 => lower.ends_with(".dll"),
    }
}

fn render_chromium_notice_html(source_dir: &Path) -> String {
    let license_body = fs::read_to_string(source_dir.join("LICENSE")).unwrap_or_else(|_| {
        "Chromium source license notice (BSD-3-Clause). See upstream Chromium LICENSE file."
            .to_owned()
    });
    let escaped = license_body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Chromium Licenses</title>\n</head>\n<body>\n<h1>Chromium Source License</h1>\n<pre>{escaped}</pre>\n</body>\n</html>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::package::{BuildRequest, build_engine, package_engine};

    #[test]
    fn ninja_jobs_scales_and_clamps_by_target() {
        assert_eq!(default_ninja_jobs(BuildTarget::LinuxX8664, 2), 4);
        assert_eq!(default_ninja_jobs(BuildTarget::LinuxX8664, 16), 16);
        assert_eq!(default_ninja_jobs(BuildTarget::LinuxX8664, 32), 28);
        assert_eq!(default_ninja_jobs(BuildTarget::WindowsX8664, 2), 4);
        assert_eq!(default_ninja_jobs(BuildTarget::WindowsX8664, 16), 16);
        assert_eq!(default_ninja_jobs(BuildTarget::WindowsX8664, 32), 16);
    }

    #[test]
    fn stages_deployable_runtime_excludes_intermediates_and_packages_single_shot()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let out_release = tmp.path().join("out/Release");
        let source_dir = tmp.path().join("src");
        let stage_dir = tmp.path().join("runtime-stage");
        let checkpoints_root = tmp.path().join("checkpoints");
        let pkg_dir = tmp.path().join("package");

        fs::create_dir_all(out_release.join("locales"))?;
        fs::create_dir_all(out_release.join("obj/chrome"))?;
        fs::create_dir_all(out_release.join("gen/blink"))?;
        fs::create_dir_all(out_release.join("clang_x64"))?;
        fs::create_dir_all(out_release.join("thinlto-cache"))?;
        fs::create_dir_all(&source_dir)?;

        fs::write(
            source_dir.join("LICENSE"),
            b"Copyright Chromium <BSD-3-Clause> & Authors\n",
        )?;
        fs::write(out_release.join("chrome"), b"ELF-mock-chrome")?;
        fs::write(out_release.join("chrome_crashpad_handler"), b"ELF-crashpad")?;
        fs::write(out_release.join("icudtl.dat"), b"icu")?;
        fs::write(out_release.join("resources.pak"), b"pak")?;
        fs::write(out_release.join("libEGL.so"), b"egl")?;
        fs::write(out_release.join("libvulkan.so.1"), b"vulkan")?;
        fs::write(out_release.join("vk_swiftshader_icd.json"), b"{}")?;
        fs::write(out_release.join("locales/en-US.pak"), b"en-US")?;

        // Build intermediates that MUST be excluded.
        fs::write(out_release.join("obj/chrome/main.o"), b"obj")?;
        fs::write(out_release.join("gen/blink/bindings.h"), b"gen")?;
        fs::write(out_release.join("clang_x64/protoc"), b"host-tool")?;
        fs::write(out_release.join("thinlto-cache/llvmcache-1"), b"lto")?;
        fs::write(out_release.join("args.gn"), b"is_debug = false\n")?;
        fs::write(out_release.join("build.ninja"), b"rule cc\n")?;
        fs::write(out_release.join("foo.stamp"), b"stamp")?;
        fs::write(out_release.join("compile_commands.json"), b"[]")?;

        let staged = stage_chromium_runtime(
            BuildTarget::LinuxX8664,
            &out_release,
            &source_dir,
            &stage_dir,
        )?;
        assert_eq!(staged.entrypoint_relpath, "runtime/chrome");
        assert_eq!(staged.notice_relpath, "runtime/LICENSES.chromium.html");
        assert!(stage_dir.join("chrome").is_file());
        assert!(stage_dir.join("chrome_crashpad_handler").is_file());
        assert!(stage_dir.join("libEGL.so").is_file());
        assert!(stage_dir.join("libvulkan.so.1").is_file());
        assert!(stage_dir.join("locales/en-US.pak").is_file());
        let notice = fs::read_to_string(stage_dir.join("LICENSES.chromium.html"))?;
        assert!(notice.contains("&lt;BSD-3-Clause&gt; &amp; Authors"));
        assert!(!stage_dir.join("obj").exists());
        assert!(!stage_dir.join("gen").exists());
        assert!(!stage_dir.join("clang_x64").exists());
        assert!(!stage_dir.join("thinlto-cache").exists());
        assert!(!stage_dir.join("args.gn").exists());
        assert!(!stage_dir.join("build.ninja").exists());
        assert!(!stage_dir.join("foo.stamp").exists());
        assert!(!stage_dir.join("compile_commands.json").exists());

        let input_key = BuildInputKey(format!("sha256:{}", "a".repeat(64)));
        write_stage_checkpoints(
            &checkpoints_root,
            BuildTarget::LinuxX8664,
            &input_key,
            2,
            2,
            true,
        )?;
        let req = BuildRequest {
            target: BuildTarget::LinuxX8664,
            input_key,
            upstream_version: "158.0.8127.88".to_owned(),
            git_revision: "b".repeat(40),
            total_stages: 2,
            checkpoint_dirs: vec![
                checkpoints_root.join("stage-1"),
                checkpoints_root.join("stage-2"),
            ],
            runtime_dir: staged.stage_dir,
            entrypoint_relpath: staged.entrypoint_relpath,
            source_lock_sha256: "c".repeat(64),
            notice_paths: vec![staged.notice_relpath],
        };
        let evidence = build_engine(&req)?;
        let pkg = package_engine(&evidence, &pkg_dir)?;
        assert!(pkg_dir.join("package-manifest.json").is_file());
        assert!(pkg.runtime_files.contains_key("runtime/chrome"));
        assert!(
            pkg.runtime_files
                .contains_key("runtime/LICENSES.chromium.html")
        );
        assert!(pkg.runtime_files.contains_key("runtime/locales/en-US.pak"));
        assert!(!pkg.runtime_files.keys().any(|k| k.contains("/obj/")));
        Ok(())
    }
}
