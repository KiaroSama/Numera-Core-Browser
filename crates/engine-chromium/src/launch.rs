use std::{ffi::OsString, path::PathBuf, process::Command};

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};

#[derive(Debug, Clone)]
pub enum WorkerRuntime {
    ChromiumBinary(PathBuf),
    ControlledTestWorker,
}

#[derive(Debug, Clone)]
pub struct ChromiumLaunchSpec {
    pub runtime: WorkerRuntime,
    pub user_data_dir: PathBuf,
    pub disk_cache_dir: PathBuf,
    pub startup_urls: Vec<String>,
    pub extra_args: Vec<String>,
}

#[derive(Debug)]
pub struct ChromiumLauncher;

impl ChromiumLauncher {
    /// Build a command without spawning the browser or changing its sandbox.
    pub fn build_command(spec: &ChromiumLaunchSpec) -> Result<Command, CoreError> {
        let WorkerRuntime::ChromiumBinary(executable) = &spec.runtime else {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Test workers do not use a browser command.",
            ));
        };
        let executable = executable
            .canonicalize()
            .ok()
            .filter(|path| path.is_file())
            .ok_or_else(|| {
                error(
                    ErrorCode::MissingPackage,
                    "Chromium executable is missing or unreadable.",
                )
            })?;
        if !spec.user_data_dir.is_absolute() || !spec.disk_cache_dir.is_absolute() {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Chromium needs absolute profile and cache paths.",
            ));
        }
        validate_startup_urls(&spec.startup_urls)?;
        validate_chromium_extra_args(&spec.extra_args)?;
        let mut data = OsString::from("--user-data-dir=");
        data.push(&spec.user_data_dir);
        let mut cache = OsString::from("--disk-cache-dir=");
        cache.push(&spec.disk_cache_dir);
        let mut command = Command::new(executable);
        command
            .arg(data)
            .arg(cache)
            .args(["--no-first-run", "--no-default-browser-check"])
            .args(&spec.extra_args);
        if !spec.startup_urls.is_empty() {
            command.arg("--").args(&spec.startup_urls);
        }
        Ok(command)
    }
}

pub fn validate_startup_urls(urls: &[String]) -> Result<(), CoreError> {
    if urls.len() > 16
        || urls.iter().any(|url| {
            url.len() > 2048
                || url.starts_with('-')
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
                || !(url == "about:blank"
                    || url.starts_with("http://")
                    || url.starts_with("https://"))
        })
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Invalid Chromium startup URL or URL count.",
        ));
    }
    Ok(())
}

pub fn validate_chromium_extra_args(args: &[String]) -> Result<(), CoreError> {
    if args.len() > 32
        || args.iter().any(|arg| {
            if arg.chars().any(char::is_control) {
                return true;
            }
            let Some((flag, value)) = arg.split_once('=') else {
                return true;
            };
            value.is_empty()
                || match flag {
                    "--lang" | "--window-size" | "--force-device-scale-factor" | "--user-agent" => {
                        false
                    }
                    "--touch-events" => value != "enabled",
                    "--proxy-server" => !value
                        .strip_prefix("http://127.0.0.1:")
                        .is_some_and(|port| port.parse::<std::num::NonZeroU16>().is_ok()),
                    "--host-resolver-rules" => value != "MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
                    "--proxy-bypass-list" => {
                        let mut rules = value.split(';');
                        rules.next() != Some("<-loopback>")
                            || rules.any(|rule| {
                                rule.is_empty()
                                    || !rule.bytes().all(|byte| {
                                        byte.is_ascii_alphanumeric()
                                            || matches!(byte, b'.' | b'-' | b':' | b'[' | b']')
                                    })
                            })
                    }
                    _ => true,
                }
        })
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Invalid or unsupported Chromium launch switch.",
        ));
    }
    Ok(())
}

fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(runtime: WorkerRuntime) -> ChromiumLaunchSpec {
        ChromiumLaunchSpec {
            runtime,
            user_data_dir: std::env::temp_dir().join("data with spaces"),
            disk_cache_dir: std::env::temp_dir().join("کش آزمایشی"),
            startup_urls: vec!["https://example.invalid/".into()],
            extra_args: Vec::new(),
        }
    }

    #[test]
    fn command_preserves_chromium_sandbox() -> Result<(), Box<dyn std::error::Error>> {
        let mut config = spec(WorkerRuntime::ChromiumBinary(std::env::current_exe()?));
        config.extra_args.push("--lang=en-GB".into());
        let command = ChromiumLauncher::build_command(&config)?;
        let args: Vec<_> = command.get_args().collect();
        assert!(
            args.iter()
                .any(|arg| arg.to_string_lossy().starts_with("--user-data-dir="))
        );
        assert!(
            args.iter()
                .any(|arg| arg.to_string_lossy().starts_with("--disk-cache-dir="))
        );
        assert!(args.contains(&std::ffi::OsStr::new("--no-first-run")));
        assert!(args.contains(&std::ffi::OsStr::new("--no-default-browser-check")));
        assert!(!args.contains(&std::ffi::OsStr::new("--no-sandbox")));
        assert!(args.windows(2).any(|pair| {
            pair == [
                std::ffi::OsStr::new("--lang=en-GB"),
                std::ffi::OsStr::new("--"),
            ]
        }));
        assert_eq!(
            args.last(),
            Some(&std::ffi::OsStr::new("https://example.invalid/"))
        );
        Ok(())
    }

    #[test]
    fn rejects_missing_executable_and_switch_like_url() -> Result<(), Box<dyn std::error::Error>> {
        let exe = std::env::current_exe()?;
        let not_found = exe.join("not-an-executable");
        let config = spec(WorkerRuntime::ChromiumBinary(not_found));
        assert!(ChromiumLauncher::build_command(&config).is_err());
        let mut config = spec(WorkerRuntime::ChromiumBinary(exe));
        config.startup_urls.push("--no-sandbox".into());
        assert!(ChromiumLauncher::build_command(&config).is_err());
        Ok(())
    }
}
