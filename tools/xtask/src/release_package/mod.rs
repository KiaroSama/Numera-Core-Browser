//! Pure-Rust Windows & Linux release packaging replacing `.ps1`/`.sh` scripts.
#![forbid(unsafe_code)]

mod linux;
mod windows;
mod zip_writer;

pub use linux::package_linux;
pub use windows::package_windows;

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

/// Validate a strict `major.minor.patch` numeric version string.
pub fn validate_version(version: &str) -> Result<(), String> {
    let mut parts = version.split('.');
    let ok = parts.clone().count() == 3
        && parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Expected a numeric major.minor.patch version, got '{version}'."
        ))
    }
}

/// Compute lowercase hex SHA-256 and byte length for a file.
pub fn sha256_file(path: &Path) -> Result<(u64, String), String> {
    let mut file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|err| format!("{}: {err}", path.display()))?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if let Some(chunk) = buf.get(..read) {
            hasher.update(chunk);
        }
    }
    Ok((total, hex::encode(hasher.finalize())))
}

/// Create a unique private staging directory inside `output_dir`.
pub fn create_staging_dir(output_dir: &Path) -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = std::process::id();
    let dir = output_dir.join(format!(".numera-package-{pid}-{stamp}"));
    fs::create_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    Ok(dir)
}

/// Atomically move `src` to `dst` (same directory tree / volume), replacing any existing target on Linux.
pub fn move_into_output(src: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(src, dst)
        .map_err(|err| format!("Move {} -> {}: {err}", src.display(), dst.display()))
}

/// Clean up a staging directory best-effort when returning.
pub struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
