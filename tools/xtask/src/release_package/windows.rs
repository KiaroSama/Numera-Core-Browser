//! Pure-Rust Windows MSI, portable ZIP, and standalone CLI packager.
#![forbid(unsafe_code)]

use std::{fs, path::Path};

use serde::Serialize;

use super::{
    TempDirGuard, create_staging_dir, move_into_output, sha256_file, validate_version,
    zip_writer::write_zip_archive,
};

const GUI_STAGED_NAME: &str = "Numera core Browser.exe";
const CLI_NAME: &str = "Numera-Browser-core-cli.exe";
const UNINSTALL_NAME: &str = "uninstall.exe";

#[derive(Debug, Serialize)]
struct WindowsArtifactEntry {
    name: String,
    length: u64,
    sha256: String,
}

#[derive(Debug, Serialize)]
struct WindowsPackageManifest {
    schema_version: u32,
    version: String,
    target: &'static str,
    signed: bool,
    artifacts: Vec<WindowsArtifactEntry>,
}

/// Strip Windows extended-length verbatim path prefixes (`\\?\` / `\\?\UNC\`) that .NET/WiX URIs reject.
fn plain_path_arg(path: &Path) -> String {
    let raw = path.display().to_string();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        stripped.to_owned()
    } else {
        raw
    }
}

/// Package Windows binaries into portable ZIP, WiX v4 MSI, standalone CLI, checksums, and manifest.
pub fn package_windows(
    repo_root: &Path,
    bin_dir: &Path,
    output_dir: &Path,
    version: &str,
    arch: &str,
) -> Result<String, String> {
    validate_version(version)?;
    let target = match arch {
        "x64" => "windows_x86_64",
        "arm64" => "windows_aarch64",
        _ => return Err(format!("Expected --arch x64 or arm64, got '{arch}'.")),
    };
    let bin = fs::canonicalize(bin_dir)
        .map_err(|err| format!("Bin directory {}: {err}", bin_dir.display()))?;
    fs::create_dir_all(output_dir)
        .map_err(|err| format!("Output directory {}: {err}", output_dir.display()))?;
    let output = fs::canonicalize(output_dir)
        .map_err(|err| format!("Output directory {}: {err}", output_dir.display()))?;
    if output == bin {
        return Err("OutputDir must differ from BinDir.".to_owned());
    }

    let gui_source = if bin.join("numera-core-gui.exe").is_file() {
        "numera-core-gui.exe"
    } else if bin.join(GUI_STAGED_NAME).is_file() {
        GUI_STAGED_NAME
    } else {
        return Err(format!(
            "Missing Windows binary: numera-core-gui.exe (or {GUI_STAGED_NAME})"
        ));
    };
    for req in [gui_source, CLI_NAME, UNINSTALL_NAME] {
        if !bin.join(req).is_file() {
            return Err(format!("Missing Windows binary: {req}"));
        }
    }

    let base = format!("numera-core-{version}-windows-{arch}");
    let zip_name = format!("{base}-portable.zip");
    let msi_name = format!("{base}.msi");
    let cli_standalone = format!("Numera-Browser-core-cli-{version}-windows-{arch}.exe");
    for name in [
        zip_name.as_str(),
        msi_name.as_str(),
        cli_standalone.as_str(),
        "sha256sums.txt",
        "package-manifest.json",
    ] {
        if output.join(name).exists() {
            return Err(format!("Output already exists: {name}"));
        }
    }

    let wxs_path = repo_root.join("packaging/windows/numera-core.wxs");
    let branding_dir = repo_root.join("assets/branding");
    if !wxs_path.is_file() {
        return Err(format!("Missing WiX definition: {}", wxs_path.display()));
    }

    let work = create_staging_dir(&output)?;
    let _guard = TempDirGuard::new(work.clone());
    let msi_stage = work.join("msi-stage");
    fs::create_dir_all(&msi_stage).map_err(|err| format!("create msi-stage: {err}"))?;

    let gui_staged = msi_stage.join(GUI_STAGED_NAME);
    let cli_staged = msi_stage.join(CLI_NAME);
    let uninst_staged = msi_stage.join(UNINSTALL_NAME);
    fs::copy(bin.join(gui_source), &gui_staged).map_err(|err| format!("copy GUI: {err}"))?;
    fs::copy(bin.join(CLI_NAME), &cli_staged).map_err(|err| format!("copy CLI: {err}"))?;
    fs::copy(bin.join(UNINSTALL_NAME), &uninst_staged)
        .map_err(|err| format!("copy uninstaller: {err}"))?;

    // Portable ZIP contains only the two runtime executables; uninstall.exe ships inside the MSI.
    let zip_path = work.join(&zip_name);
    write_zip_archive(
        &zip_path,
        &[(&gui_staged, GUI_STAGED_NAME), (&cli_staged, CLI_NAME)],
    )?;

    let msi_path = work.join(&msi_name);
    let status = std::process::Command::new("wix")
        .arg("build")
        .arg(plain_path_arg(&wxs_path))
        .arg("-arch")
        .arg(arch)
        .arg("-d")
        .arg(format!("StageDir={}", plain_path_arg(&msi_stage)))
        .arg("-d")
        .arg(format!("BrandingDir={}", plain_path_arg(&branding_dir)))
        .arg("-d")
        .arg(format!("PackageVersion={version}"))
        .arg("-o")
        .arg(plain_path_arg(&msi_path))
        .status()
        .map_err(|err| format!("Cannot run wix (is WiX v4 installed?): {err}"))?;
    if !status.success() || !msi_path.is_file() {
        return Err("WiX did not produce a Windows installer.".to_owned());
    }

    fs::copy(&cli_staged, work.join(&cli_standalone))
        .map_err(|err| format!("copy standalone CLI: {err}"))?;

    let artifact_names = [zip_name, msi_name, cli_standalone];
    let mut entries = Vec::with_capacity(artifact_names.len());
    let mut sums = Vec::with_capacity(artifact_names.len());
    for name in &artifact_names {
        let (length, sha256) = sha256_file(&work.join(name))?;
        sums.push(format!("{sha256}  {name}"));
        entries.push(WindowsArtifactEntry {
            name: name.clone(),
            length,
            sha256,
        });
    }
    fs::write(
        work.join("sha256sums.txt"),
        format!("{}\n", sums.join("\n")),
    )
    .map_err(|err| format!("write sha256sums.txt: {err}"))?;
    let manifest = WindowsPackageManifest {
        schema_version: 1,
        version: version.to_owned(),
        target,
        signed: false,
        artifacts: entries,
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|err| format!("serialize: {err}"))?;
    fs::write(
        work.join("package-manifest.json"),
        format!("{manifest_json}\n"),
    )
    .map_err(|err| format!("write package-manifest.json: {err}"))?;

    for name in artifact_names
        .iter()
        .map(String::as_str)
        .chain(["sha256sums.txt", "package-manifest.json"])
    {
        move_into_output(&work.join(name), &output.join(name))?;
    }
    Ok(format!("Unsigned Windows artifacts: {}", output.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_path_arg_strips_windows_verbatim_prefixes() {
        assert_eq!(
            plain_path_arg(Path::new(r"\\?\D:\a\repo\numera.msi")),
            r"D:\a\repo\numera.msi"
        );
        assert_eq!(
            plain_path_arg(Path::new(r"\\?\UNC\server\share\numera.msi")),
            r"\\server\share\numera.msi"
        );
        assert_eq!(
            plain_path_arg(Path::new("/tmp/numera.msi")),
            "/tmp/numera.msi"
        );
    }

    #[test]
    fn package_windows_rejects_bad_args_and_same_dir() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            assert!(package_windows(dir.path(), dir.path(), dir.path(), "bad", "x64").is_err());
            assert!(package_windows(dir.path(), dir.path(), dir.path(), "0.8.0", "x86").is_err());
            assert!(package_windows(dir.path(), dir.path(), dir.path(), "0.8.0", "x64").is_err());
            let out = dir.path().join("out");
            assert!(package_windows(dir.path(), dir.path(), &out, "0.8.0", "x64").is_err());
        }
    }
}
