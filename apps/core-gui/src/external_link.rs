//! Allowlisted external link validation and safe OS default-browser launch (zero shell invocation).

use std::process::{Command, Stdio};

use core_contracts::CoreError;
use core_domain::ErrorCode;

use crate::state::error;

const ALLOWED_PREFIX: &str = "https://github.com/KiaroSama/Numera-Core-Browser";

/// Accept only HTTPS URLs pointing to the official project repository.
pub fn validate_external_url(url: &str) -> Result<&str, CoreError> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with(ALLOWED_PREFIX)
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Blocked unsupported external link.",
        ));
    }
    if let Some(rest) = trimmed.strip_prefix(ALLOWED_PREFIX)
        && !rest.is_empty()
        && !matches!(rest.as_bytes().first(), Some(b'/' | b'#' | b'?'))
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Blocked external link outside the project repository.",
        ));
    }
    Ok(trimmed)
}

/// Launch an allowlisted URL in the operating system's default browser using direct argv.
pub fn open_external_url(url: &str) -> Result<(), CoreError> {
    let safe_url = validate_external_url(url)?;
    #[cfg(windows)]
    let mut cmd = {
        let rundll = std::path::Path::new(r"C:\Windows\System32\rundll32.exe");
        let sys_exe = if rundll.is_file() {
            rundll.to_path_buf()
        } else {
            let sys_root = std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .filter(|p| {
                    p.is_absolute()
                        && !p
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir))
                })
                .ok_or_else(|| {
                    error(
                        ErrorCode::UnsupportedCapability,
                        "Windows system directory is unavailable.",
                    )
                })?;
            let candidate = sys_root.join("System32").join("rundll32.exe");
            candidate.canonicalize().map_err(|_| {
                error(
                    ErrorCode::UnsupportedCapability,
                    "Windows URL handler is unavailable.",
                )
            })?
        };
        let mut c = Command::new(sys_exe);
        c.args(["url.dll,FileProtocolHandler", safe_url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/open");
        c.arg(safe_url);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(safe_url);
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| {
            error(
                ErrorCode::UnsupportedCapability,
                "Could not open the link in your default browser.",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_repo_links_and_blocks_injection() {
        assert!(validate_external_url("https://github.com/KiaroSama/Numera-Core-Browser").is_ok());
        assert!(
            validate_external_url("https://github.com/KiaroSama/Numera-Core-Browser#readme")
                .is_ok()
        );
        assert!(
            validate_external_url("https://github.com/KiaroSama/Numera-Core-Browser/releases")
                .is_ok()
        );
        assert!(validate_external_url("https://evil.example/phish").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(
            validate_external_url("https://github.com/KiaroSama/Numera-Core-Browser-fake").is_err()
        );
        assert!(
            validate_external_url("https://github.com/KiaroSama/Numera-Core-Browser\n&calc")
                .is_err()
        );
        assert!(open_external_url("https://evil.example/phish").is_err());
        assert!(open_external_url("javascript:alert(1)").is_err());
    }
}
