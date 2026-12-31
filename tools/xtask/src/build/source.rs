//! Verify the staged Chromium source archive before extracting it.

use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde::Serialize;
use sha2::{Digest, Sha256, Sha512};

use super::{PatchSeries, TargetSourcePin, lower_hex, read_repo_file};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct TarballDigests {
    pub sha256: String,
    pub sha512: String,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct SourceInventory {
    pub upstream_version: String,
    pub git_revision: String,
    pub tarball_url: String,
    pub source_dir: PathBuf,
    pub tarball_digests: TarballDigests,
}

/// The caller stages the archive from the validated source lock in an owned directory.
pub fn acquire_sources(
    pin: &TargetSourcePin,
    archive_path: &Path,
    extract_dir: &Path,
) -> Result<SourceInventory, String> {
    let (mut archive, tarball_digests) =
        verify_archive(archive_path, &pin.tarball_sha256, &pin.tarball_sha512)?;
    archive
        .rewind()
        .map_err(|error| format!("Cannot rewind verified Chromium archive: {error}"))?;
    fs::create_dir(extract_dir)
        .map_err(|error| format!("Cannot create fresh source directory: {error}"))?;
    let result = extract_archive(pin, archive, extract_dir);
    if let Err(error) = result {
        return Err(match fs::remove_dir_all(extract_dir) {
            Ok(()) => error,
            Err(cleanup) => {
                format!("{error}; could not remove the incomplete extraction: {cleanup}")
            }
        });
    }
    Ok(SourceInventory {
        upstream_version: pin.upstream_version.clone(),
        git_revision: pin.git_revision.clone(),
        tarball_url: pin.tarball_url.clone(),
        source_dir: extract_dir.to_path_buf(),
        tarball_digests,
    })
}

fn resolve_tar_binary() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        if let Some(path) = std::env::var_os("NUMERA_CORE_TAR_EXE").filter(|path| !path.is_empty())
        {
            return validate_tar_override(PathBuf::from(path));
        }
        // Git's GNU tar handles source fixture names that Windows bsdtar cannot read.
        let git_tar = PathBuf::from(r"C:\Program Files\Git\usr\bin\tar.exe");
        if git_tar.is_file() {
            return Ok(git_tar);
        }
    }
    Ok(PathBuf::from("tar"))
}

#[cfg(windows)]
fn validate_tar_override(path: PathBuf) -> Result<PathBuf, String> {
    use std::os::windows::fs::MetadataExt as _;

    const ALLOWED: [&str; 4] = ["tar", "tar.exe", "bsdtar.exe", "gtar"];
    if !path.is_absolute() {
        return Err("NUMERA_CORE_TAR_EXE must be an absolute path.".into());
    }
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return Err("NUMERA_CORE_TAR_EXE must name an allowlisted tar executable.".into());
    };
    if !ALLOWED.contains(&name.as_str()) {
        return Err(format!(
            "NUMERA_CORE_TAR_EXE filename '{name}' is not allowlisted."
        ));
    }
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("Cannot inspect NUMERA_CORE_TAR_EXE: {error}"))?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.file_attributes() & 0x400 != 0
    {
        return Err("NUMERA_CORE_TAR_EXE must point to a regular non-symlink file.".into());
    }
    Ok(path)
}

fn extract_archive(pin: &TargetSourcePin, archive: File, dest: &Path) -> Result<(), String> {
    let mut command = Command::new(resolve_tar_binary()?);
    #[cfg(windows)]
    command
        .args(["--no-same-owner", "--no-same-permissions"])
        .env("MSYS", "winsymlinks:native");
    // Use the verified file handle, not a second lookup of the archive path.
    let status = command
        .env_remove("TAR_OPTIONS")
        .env_remove("XZ_OPT")
        .env_remove("XZ_DEFAULTS")
        .current_dir(dest)
        .args(["-xJf", "-", "--strip-components=1"])
        .arg("--")
        .arg(format!("chromium-{}", pin.upstream_version))
        .stdin(Stdio::from(archive))
        .stdout(Stdio::null())
        .status()
        .map_err(|error| format!("Cannot run tar to extract Chromium: {error}"))?;
    if !status.success() {
        return Err(format!("Chromium extraction failed ({status})."));
    }
    for path in ["BUILD.gn", "DEPS", "LICENSE"] {
        if !fs::symlink_metadata(dest.join(path)).is_ok_and(|entry| entry.is_file()) {
            return Err(format!("Verified archive did not produce {path}."));
        }
    }
    Ok(())
}

pub fn apply_patch_series(
    repo_root: &Path,
    source_dir: &Path,
    series: &PatchSeries,
) -> Result<usize, String> {
    if series.entries.is_empty() {
        return Ok(0);
    }
    let root = repo_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut verified = Vec::new();
    for entry in &series.entries {
        let bytes = read_repo_file(&root, &entry.path)?;
        if hex::encode(Sha256::digest(&bytes)) != entry.sha256 {
            return Err(format!(
                "Patch {} does not match its SHA-256 digest.",
                entry.id
            ));
        }
        if !bytes.ends_with(
            b"
",
        ) {
            return Err(format!("Patch {} lacks a final LF.", entry.id));
        }
        verified.extend_from_slice(&bytes);
    }
    // Submit the verified bytes in one invocation. Git checks all hunks before writing.
    let mut git = Command::new("git")
        .current_dir(source_dir)
        .args([
            "-c",
            "core.autocrlf=false",
            "--git-dir=.numera-no-git",
            "apply",
            "--whitespace=nowarn",
            "-",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start Git to apply Chromium patches: {error}"))?;
    let written = git
        .stdin
        .take()
        .ok_or_else(|| "Git patch stdin is unavailable.".to_owned())
        .and_then(|mut stdin| {
            stdin
                .write_all(&verified)
                .map_err(|error| error.to_string())
        });
    let status = git
        .wait()
        .map_err(|error| format!("Cannot wait for Git patch application: {error}"))?;
    written?;
    if !status.success() {
        return Err(format!("Chromium patch application failed ({status})."));
    }
    Ok(series.entries.len())
}

/// Overlay approved Numera Chromium PNG/ICO/SVG branding assets onto an extracted Chromium tree.
pub fn stage_chromium_branding_icons(repo_root: &Path, source_dir: &Path) -> Result<usize, String> {
    let branding_dir = repo_root.join("engines/chromium/branding");
    let mappings: &[(&str, &str)] = &[
        ("chromium.ico", "chrome/app/theme/chromium/win/chromium.ico"),
        ("Logo.png", "chrome/app/theme/chromium/win/tiles/Logo.png"),
        (
            "SmallLogo.png",
            "chrome/app/theme/chromium/win/tiles/SmallLogo.png",
        ),
        (
            "product_logo.svg",
            "chrome/app/theme/chromium/product_logo.svg",
        ),
        (
            "product_logo_16.png",
            "chrome/app/theme/chromium/product_logo_16.png",
        ),
        (
            "product_logo_16.png",
            "chrome/app/theme/default_100_percent/chromium/product_logo_16.png",
        ),
        (
            "product_logo_32.png",
            "chrome/app/theme/default_100_percent/chromium/product_logo_32.png",
        ),
        (
            "product_logo_32.png",
            "chrome/app/theme/default_200_percent/chromium/product_logo_16.png",
        ),
        (
            "product_logo_64.png",
            "chrome/app/theme/default_200_percent/chromium/product_logo_32.png",
        ),
        (
            "product_logo_32.png",
            "chrome/app/theme/chromium/product_logo_32.png",
        ),
        (
            "product_logo_16.png",
            "chrome/app/theme/chromium/linux/product_logo_16.png",
        ),
        (
            "product_logo_32.png",
            "chrome/app/theme/chromium/linux/product_logo_32.png",
        ),
        (
            "chromium.ico",
            "chrome/app/theme/chromium/win/app_list.ico",
        ),
        (
            "chromium.ico",
            "chrome/app/theme/chromium/win/chromium_sxs.ico",
        ),
        (
            "product_logo_24.png",
            "chrome/app/theme/chromium/product_logo_24.png",
        ),
        (
            "product_logo_24.png",
            "chrome/app/theme/chromium/linux/product_logo_24.png",
        ),
        (
            "product_logo_48.png",
            "chrome/app/theme/chromium/product_logo_48.png",
        ),
        (
            "product_logo_48.png",
            "chrome/app/theme/chromium/linux/product_logo_48.png",
        ),
        (
            "product_logo_64.png",
            "chrome/app/theme/chromium/product_logo_64.png",
        ),
        (
            "product_logo_64.png",
            "chrome/app/theme/chromium/linux/product_logo_64.png",
        ),
        (
            "product_logo_128.png",
            "chrome/app/theme/chromium/product_logo_128.png",
        ),
        (
            "product_logo_128.png",
            "chrome/app/theme/chromium/linux/product_logo_128.png",
        ),
        (
            "product_logo_256.png",
            "chrome/app/theme/chromium/product_logo_256.png",
        ),
        (
            "product_logo_256.png",
            "chrome/app/theme/chromium/linux/product_logo_256.png",
        ),
    ];
    let mut copied = 0usize;
    for (src_name, dest_rel) in mappings {
        let src = branding_dir.join(src_name);
        if !src.is_file() {
            return Err(format!(
                "Missing Numera Chromium branding asset: {}",
                src.display()
            ));
        }
        let dest = source_dir.join(dest_rel);
        if let Some(parent) = dest.parent()
            && parent.is_dir()
        {
            fs::copy(&src, &dest)
                .map_err(|error| format!("Cannot copy branding icon {dest_rel}: {error}"))?;
            copied += 1;
        }
    }
    // Overwrite any additional product_logo_16*/32* variants inside default_{100,200}_percent/chromium.
    for (dir_rel, logo_16, logo_32) in [
        (
            "chrome/app/theme/default_100_percent/chromium",
            "product_logo_16.png",
            "product_logo_32.png",
        ),
        (
            "chrome/app/theme/default_200_percent/chromium",
            "product_logo_32.png",
            "product_logo_64.png",
        ),
    ] {
        let dir = source_dir.join(dir_rel);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let replacement = if name.starts_with("product_logo_16") && name.ends_with(".png") {
                    Some(logo_16)
                } else if name.starts_with("product_logo_32") && name.ends_with(".png") {
                    Some(logo_32)
                } else {
                    None
                };
                if let Some(src_name) = replacement {
                    let src = branding_dir.join(src_name);
                    if src.is_file() {
                        fs::copy(&src, &path).map_err(|error| {
                            format!("Cannot copy branding variant {name}: {error}")
                        })?;
                        copied += 1;
                    }
                }
            }
        }
    }
    Ok(copied)
}

pub fn verify_tarball_digests(
    path: &Path,
    expected_sha256: &str,
    expected_sha512: &str,
) -> Result<TarballDigests, String> {
    verify_archive(path, expected_sha256, expected_sha512).map(|(_, digests)| digests)
}

fn verify_archive(
    path: &Path,
    expected_sha256: &str,
    expected_sha512: &str,
) -> Result<(File, TarballDigests), String> {
    if !lower_hex(expected_sha256, 64) || !lower_hex(expected_sha512, 128) {
        return Err("Source pin must have canonical SHA-256 and SHA-512 digests.".into());
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect source archive: {error}"))?;
    if !metadata.is_file() {
        return Err("Source archive must be a regular file.".into());
    }
    let mut archive =
        File::open(path).map_err(|error| format!("Cannot open source archive: {error}"))?;
    let digests = digest_archive(&mut archive)
        .map_err(|error| format!("Cannot read source archive: {error}"))?;
    if digests.sha256 != expected_sha256 || digests.sha512 != expected_sha512 {
        drop(archive);
        let mismatch = "Chromium archive failed SHA-256 or SHA-512 verification";
        fs::remove_file(path).map_err(|error| {
            format!("{mismatch}; could not delete the untrusted archive: {error}")
        })?;
        return Err(format!("{mismatch}; deleted the untrusted archive."));
    }
    Ok((archive, digests))
}

fn digest_archive(input: &mut File) -> std::io::Result<TarballDigests> {
    let (mut sha256, mut sha512) = (Sha256::new(), Sha512::new());
    let mut buffer = [0; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes += read as u64;
        sha256.update(&buffer[..read]);
        sha512.update(&buffer[..read]);
    }
    Ok(TarballDigests {
        sha256: hex::encode(sha256.finalize()),
        sha512: hex::encode(sha512.finalize()),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const SHA512: &str = concat!(
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
        "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );

    #[test]
    fn applies_verified_patch_and_rejects_digest_mismatch() -> Result<(), Box<dyn std::error::Error>>
    {
        let repo = tempfile::tempdir()?;
        let source = tempfile::tempdir()?;
        let patch = b"--- a/example.cc
+++ b/example.cc
@@ -1 +1 @@
-before
+after
";
        fs::write(repo.path().join("fixture.patch"), patch)?;
        let file = source.path().join("example.cc");
        fs::write(
            &file, "before
",
        )?;
        let mut series = PatchSeries {
            schema_version: 1,
            engine_family: core_domain::EngineFamily::Chromium,
            entries: vec![crate::build::PatchEntry {
                id: "fixture".into(),
                path: "fixture.patch".into(),
                sha256: "0".repeat(64),
                upstream_version: "158.0.8127.88".into(),
                license: "BSD-3-Clause".into(),
                rationale: "Checks patch integrity.".into(),
                affected_surface: "example.cc".into(),
                regression_fixture: "example.cc".into(),
                rebase_condition: "When the fixture changes.".into(),
            }],
        };
        assert!(apply_patch_series(repo.path(), source.path(), &series).is_err());
        assert_eq!(
            fs::read_to_string(&file)?,
            "before
"
        );
        series.entries[0].sha256 = hex::encode(Sha256::digest(patch));
        assert_eq!(apply_patch_series(repo.path(), source.path(), &series)?, 1);
        assert_eq!(
            fs::read_to_string(file)?,
            "after
"
        );
        Ok(())
    }

    #[test]
    fn extracts_only_the_verified_source_tree() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("staged source.tar.xz");
        let extracted = temp.path().join("extracted source");
        let top = "chromium-123.4.5.6";
        fs::create_dir(temp.path().join(top))?;
        for file in ["BUILD.gn", "DEPS", "LICENSE"] {
            fs::write(temp.path().join(top).join(file), file)?;
        }
        fs::write(temp.path().join("unrelated"), "outside the Chromium tree")?;
        let status = Command::new(resolve_tar_binary()?)
            .args(["-cJf", "-"])
            .args([top, "unrelated"])
            .current_dir(temp.path())
            .stdin(Stdio::null())
            .stdout(File::create(&archive)?)
            .status()?;
        assert!(status.success(), "fixture creation failed: {status}");
        let bytes = fs::read(&archive)?;
        let pin = TargetSourcePin {
            upstream_version: "123.4.5.6".into(),
            milestone: 123,
            branch_position: 1,
            git_revision: "a".repeat(40),
            tarball_url: format!(
                "https://commondatastorage.googleapis.com/chromium-browser-official/{top}-lite.tar.xz"
            ),
            tarball_sha256: hex::encode(Sha256::digest(&bytes)),
            tarball_sha512: hex::encode(Sha512::digest(&bytes)),
            build_config_path: "engines/chromium/build/linux.toml".into(),
            component_revisions: Default::default(),
        };
        let inventory = acquire_sources(&pin, &archive, &extracted)?;
        assert_eq!(inventory.source_dir, extracted);
        assert_eq!(fs::read_to_string(extracted.join("BUILD.gn"))?, "BUILD.gn");
        assert!(!extracted.join("unrelated").exists());
        assert!(acquire_sources(&pin, &archive, &extracted).is_err());
        assert!(extracted.join("BUILD.gn").is_file());
        Ok(())
    }

    #[test]
    fn verifies_both_hashes_without_removing_valid_source() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("source.tar.xz");
        std::fs::write(&archive, b"abc")?;
        let digests = verify_tarball_digests(&archive, SHA256, SHA512)?;
        assert_eq!(digests.sha256, SHA256);
        assert_eq!(digests.sha512, SHA512);
        assert_eq!(digests.bytes, 3);
        assert!(archive.is_file());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn rejects_invalid_tar_override_paths() -> Result<(), Box<dyn std::error::Error>> {
        assert!(validate_tar_override(PathBuf::from("tar.exe")).is_err());
        let temp = tempfile::tempdir()?;
        let bad_name = temp.path().join("cmd.exe");
        fs::write(&bad_name, b"fixture")?;
        assert!(validate_tar_override(bad_name).is_err());
        let good = temp.path().join("tar.exe");
        fs::write(&good, b"fixture")?;
        assert_eq!(validate_tar_override(good.clone())?, good);
        Ok(())
    }

    #[test]
    fn mismatch_in_either_hash_removes_untrusted_source() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("source.tar.xz");
        let wrong256 = "0".repeat(64);
        let wrong512 = "0".repeat(128);
        for (expected256, expected512) in [(&wrong256[..], SHA512), (SHA256, &wrong512[..])] {
            std::fs::write(&archive, b"abc")?;
            assert!(verify_tarball_digests(&archive, expected256, expected512).is_err());
            assert!(!archive.exists());
        }
        Ok(())
    }
}
