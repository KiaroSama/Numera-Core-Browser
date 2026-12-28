//! Pure-Rust Linux CLI tarball, `.deb`, and AppImage packager.
#![forbid(unsafe_code)]

use std::{fs, path::Path, process::Command};

use serde::Serialize;

use super::{TempDirGuard, create_staging_dir, move_into_output, sha256_file, validate_version};

const CLI_NAME: &str = "Numera-Browser-core-cli";
const GUI_SRC_NAME: &str = "numera-core-gui";
const GUI_DEST_NAME: &str = "Numera core Browser";

#[derive(Debug, Serialize)]
struct LinuxPackageManifest {
    version: String,
    platform: String,
    signed: bool,
    deb: &'static str,
    appimage: &'static str,
    artifacts: Vec<String>,
}

/// Package Linux binaries into CLI `.tar.gz`, optional `.deb`, optional `.AppImage`, checksums, and manifest.
pub fn package_linux(
    repo_root: &Path,
    bin_dir: &Path,
    out_dir: &Path,
    version: &str,
    arch: &str,
) -> Result<String, String> {
    validate_version(version)?;
    let deb_arch = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        _ => return Err(format!("Expected --arch x86_64 or aarch64, got '{arch}'.")),
    };
    let bin = fs::canonicalize(bin_dir)
        .map_err(|err| format!("Bin directory {}: {err}", bin_dir.display()))?;
    for binary in [CLI_NAME, GUI_SRC_NAME] {
        let p = bin.join(binary);
        if !p.is_file() {
            return Err(format!("Missing executable: {}", p.display()));
        }
    }
    fs::create_dir_all(out_dir)
        .map_err(|err| format!("Output directory {}: {err}", out_dir.display()))?;
    let output = fs::canonicalize(out_dir)
        .map_err(|err| format!("Output directory {}: {err}", out_dir.display()))?;

    let work = create_staging_dir(&output)?;
    let _guard = TempDirGuard::new(work.clone());
    let cli_stage = work.join("cli");
    let results = work.join("results");
    fs::create_dir_all(&cli_stage).map_err(|err| format!("mkdir cli stage: {err}"))?;
    fs::create_dir_all(&results).map_err(|err| format!("mkdir results: {err}"))?;

    copy_with_mode(&bin.join(CLI_NAME), &cli_stage.join(CLI_NAME), 0o755)?;
    copy_with_mode(
        &repo_root.join("LICENSE"),
        &cli_stage.join("LICENSE"),
        0o644,
    )?;

    let cli_tar = format!("Numera-Browser-core-cli-linux-{arch}.tar.gz");
    let status = Command::new("tar")
        .args(["-czf"])
        .arg(results.join(&cli_tar))
        .arg("-C")
        .arg(&cli_stage)
        .args(["--", CLI_NAME, "LICENSE"])
        .status()
        .map_err(|err| format!("run tar: {err}"))?;
    if !status.success() {
        return Err("tar failed to create Linux CLI tarball.".to_owned());
    }
    let mut artifacts = vec![cli_tar];

    let deb_status = if command_exists("dpkg-deb") {
        let deb = work.join("deb");
        install_desktop_tree(repo_root, &bin, &deb)?;
        let debian_dir = deb.join("DEBIAN");
        fs::create_dir_all(&debian_dir).map_err(|err| format!("mkdir DEBIAN: {err}"))?;
        let control = format!(
            "Package: numera-core\nVersion: {version}\nArchitecture: {deb_arch}\nMaintainer: Numera Core Browser maintainers\nSection: web\nPriority: optional\nDescription: Numera Core Browser control plane and desktop launcher\n"
        );
        fs::write(debian_dir.join("control"), control)
            .map_err(|err| format!("write DEBIAN/control: {err}"))?;
        let deb_name = format!("numera-core_{version}_{deb_arch}.deb");
        let status = Command::new("dpkg-deb")
            .args(["--root-owner-group", "--build"])
            .arg(&deb)
            .arg(results.join(&deb_name))
            .status()
            .map_err(|err| format!("run dpkg-deb: {err}"))?;
        if !status.success() {
            return Err("dpkg-deb failed to build package.".to_owned());
        }
        artifacts.push(deb_name);
        "built"
    } else {
        "tool_unavailable"
    };

    let appimage_status = if command_exists("appimagetool") {
        let appdir = work.join("NumeraCoreBrowser.AppDir");
        install_desktop_tree(repo_root, &bin, &appdir)?;
        create_symlink(
            Path::new("usr/share/applications/numera-core.desktop"),
            &appdir.join("numera-core.desktop"),
        )?;
        create_symlink(
            Path::new("usr/share/icons/hicolor/256x256/apps/numera-core.png"),
            &appdir.join("numera-core.png"),
        )?;
        create_symlink(Path::new("numera-core.png"), &appdir.join(".DirIcon"))?;
        let apprun = "#!/usr/bin/env bash\nset -euo pipefail\nhere=$(cd -- \"$(dirname -- \"$0\")\" && pwd -P)\nexport PATH=\"$here/usr/bin:$PATH\"\nexec \"$here/usr/bin/Numera core Browser\" \"$@\"\n";
        let apprun_path = appdir.join("AppRun");
        fs::write(&apprun_path, apprun).map_err(|err| format!("write AppRun: {err}"))?;
        set_mode(&apprun_path, 0o755)?;
        let appimage = format!("NumeraCoreBrowser-{version}-{arch}.AppImage");
        let status = Command::new("appimagetool")
            .env("ARCH", arch)
            .arg(&appdir)
            .arg(results.join(&appimage))
            .status()
            .map_err(|err| format!("run appimagetool: {err}"))?;
        if !status.success() {
            return Err("appimagetool failed to build AppImage.".to_owned());
        }
        artifacts.push(appimage);
        "built"
    } else {
        "tool_unavailable"
    };

    let mut sums = Vec::with_capacity(artifacts.len());
    for name in &artifacts {
        let (_, sha256) = sha256_file(&results.join(name))?;
        sums.push(format!("{sha256}  {name}"));
    }
    fs::write(
        results.join("sha256sums.txt"),
        format!("{}\n", sums.join("\n")),
    )
    .map_err(|err| format!("write sha256sums.txt: {err}"))?;
    let manifest = LinuxPackageManifest {
        version: version.to_owned(),
        platform: format!("linux_{arch}"),
        signed: false,
        deb: deb_status,
        appimage: appimage_status,
        artifacts: artifacts.clone(),
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|err| format!("serialize: {err}"))?;
    fs::write(
        results.join("package-manifest.json"),
        format!("{manifest_json}\n"),
    )
    .map_err(|err| format!("write package-manifest.json: {err}"))?;

    for name in artifacts
        .iter()
        .map(String::as_str)
        .chain(["sha256sums.txt", "package-manifest.json"])
    {
        move_into_output(&results.join(name), &output.join(name))?;
    }
    Ok(format!("Unsigned Linux artifacts: {}", output.display()))
}

fn install_desktop_tree(repo_root: &Path, bin: &Path, dest: &Path) -> Result<(), String> {
    let assets = repo_root.join("assets/branding");
    copy_with_mode(
        &bin.join(CLI_NAME),
        &dest.join("usr/bin").join(CLI_NAME),
        0o755,
    )?;
    copy_with_mode(
        &bin.join(GUI_SRC_NAME),
        &dest.join("usr/bin").join(GUI_DEST_NAME),
        0o755,
    )?;
    copy_with_mode(
        &repo_root.join("packaging/linux/numera-core.desktop"),
        &dest.join("usr/share/applications/numera-core.desktop"),
        0o644,
    )?;
    for size in [256, 512] {
        copy_with_mode(
            &assets.join(format!("numera-core-{size}.png")),
            &dest.join(format!(
                "usr/share/icons/hicolor/{size}x{size}/apps/numera-core.png"
            )),
            0o644,
        )?;
    }
    copy_with_mode(
        &assets.join("logo.svg"),
        &dest.join("usr/share/icons/hicolor/scalable/apps/numera-core.svg"),
        0o644,
    )?;
    copy_with_mode(
        &repo_root.join("LICENSE"),
        &dest.join("usr/share/doc/numera-core/LICENSE"),
        0o644,
    )?;
    Ok(())
}

fn copy_with_mode(src: &Path, dst: &Path, mode: u32) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    fs::copy(src, dst)
        .map_err(|err| format!("copy {} -> {}: {err}", src.display(), dst.display()))?;
    set_mode(dst, mode)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|err| format!("chmod {}: {err}", path.display()))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn create_symlink(original: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(original, link)
        .map_err(|err| format!("symlink {}: {err}", link.display()))
}

#[cfg(not(unix))]
fn create_symlink(_original: &Path, _link: &Path) -> Result<(), String> {
    Err("AppImage symlinks require a Unix host.".to_owned())
}

fn command_exists(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_linux_validates_version_and_arch() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        if let Some(dir) = dir {
            assert!(package_linux(dir.path(), dir.path(), dir.path(), "0.8", "x86_64").is_err());
            assert!(package_linux(dir.path(), dir.path(), dir.path(), "0.8.0", "i386").is_err());
            assert!(package_linux(dir.path(), dir.path(), dir.path(), "0.8.0", "x86_64").is_err());
        }
    }
}
