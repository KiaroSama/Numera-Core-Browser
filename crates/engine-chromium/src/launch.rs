use std::{collections::BTreeMap, ffi::OsString, path::PathBuf, process::Command};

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
    pub env_overrides: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct ChromiumLauncher;

/// Baseline privacy-hardening flags aligned with Ungoogled-Chromium (never weakens sandbox).
pub const PRIVACY_HARDENING_FLAGS: &[&str] = &[
    "--disable-background-networking",
    "--disable-domain-reliability",
    "--metrics-recording-only",
];

const PRIVACY_DISABLED_FEATURES: &[&str] = &["FedCm", "IntranetRedirectDetector"];

fn merge_disable_features(extra_args: &[String]) -> (Vec<String>, String) {
    let mut features: Vec<String> = Vec::new();
    let mut rest = Vec::with_capacity(extra_args.len());
    for arg in extra_args {
        if let Some(value) = arg.strip_prefix("--disable-features=") {
            for item in value.split(',') {
                let trimmed = item.trim();
                if !trimmed.is_empty() && !features.iter().any(|f| f == trimmed) {
                    features.push(trimmed.to_owned());
                }
            }
        } else {
            rest.push(arg.clone());
        }
    }
    for feature in PRIVACY_DISABLED_FEATURES {
        if !features.iter().any(|f| f == feature) {
            features.push((*feature).to_owned());
        }
    }
    (rest, format!("--disable-features={}", features.join(",")))
}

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
        validate_chromium_env(&spec.env_overrides)?;
        let (filtered_args, disable_features_flag) = merge_disable_features(&spec.extra_args);
        let mut data = OsString::from("--user-data-dir=");
        data.push(&spec.user_data_dir);
        let mut cache = OsString::from("--disk-cache-dir=");
        cache.push(&spec.disk_cache_dir);
        let mut command = Command::new(executable);
        command
            .arg(data)
            .arg(cache)
            .args(["--no-first-run", "--no-default-browser-check"])
            .args(PRIVACY_HARDENING_FLAGS)
            .arg(disable_features_flag)
            .args(&filtered_args)
            .envs(&spec.env_overrides);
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
    if args.len() > 96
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
                    "--force-webrtc-ip-handling-policy" => !matches!(
                        value,
                        "default" | "default_public_interface_only" | "disable_non_proxied_udp"
                    ),
                    _ if flag.strip_prefix("--numera-").is_some_and(|name| {
                        !name.is_empty()
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    }) =>
                    {
                        value.contains(['\u{2028}', '\u{2029}'])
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

/// Allows only `TZ` and `NUMERA_*` keys; rejects loader/sandbox variables and unsafe text.
pub fn validate_chromium_env(env: &BTreeMap<String, String>) -> Result<(), CoreError> {
    let bad = env.len() > 64
        || env.iter().any(|(key, value)| {
            let key_ok = key == "TZ"
                || key.strip_prefix("NUMERA_").is_some_and(|rest| {
                    !rest.is_empty()
                        && rest
                            .bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                });
            !key_ok
                || value.len() > 8192
                || value.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        });
    if bad {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Invalid or unsupported Chromium environment override.",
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
            env_overrides: BTreeMap::new(),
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
        assert!(args.contains(&std::ffi::OsStr::new("--disable-background-networking")));
        assert!(args.contains(&std::ffi::OsStr::new("--disable-domain-reliability")));
        assert!(args.contains(&std::ffi::OsStr::new("--metrics-recording-only")));
        assert!(args.contains(&std::ffi::OsStr::new(
            "--disable-features=FedCm,IntranetRedirectDetector"
        )));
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

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn allows_wave_switches_and_still_rejects_unsafe_ones() {
        assert!(
            validate_chromium_extra_args(&strings(&[
                "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                "--numera-timezone=Europe/London",
                "--numera-ua-wow64=0",
                "--numera-font-allowlist=Arial,Noto Sans",
            ]))
            .is_ok()
        );
        for bad in [
            "--no-sandbox=1",
            "--disable-gpu=1",
            "--disable-web-security=1",
            "--force-webrtc-ip-handling-policy=bogus",
            "--numera-=x",
            "--numera-Bad=x",
            "--numera-x=",
            "--numera-x=a\nb",
            "--numera-x=a\u{2028}b",
            "--numera-x",
        ] {
            assert!(
                validate_chromium_extra_args(&strings(&[bad])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn env_allows_only_tz_and_numera_keys() {
        let ok = BTreeMap::from([
            ("TZ".to_owned(), "UTC".to_owned()),
            ("NUMERA_GEO_LAT".to_owned(), "1.5".to_owned()),
        ]);
        assert!(validate_chromium_env(&ok).is_ok());
        assert!(validate_chromium_env(&BTreeMap::new()).is_ok());
        for (key, value) in [
            ("", "x"),
            ("NUMERA_", "x"),
            ("numera_x", "x"),
            ("NUMERA_X-Y", "x"),
            ("LD_PRELOAD", "x"),
            ("DYLD_INSERT_LIBRARIES", "x"),
            ("CHROME_DEVEL_SANDBOX", "x"),
            ("PATH", "x"),
            ("TZ", "a\nb"),
            ("TZ", "a\0b"),
            ("NUMERA_X", "a\u{2029}"),
        ] {
            let env = BTreeMap::from([(key.to_owned(), value.to_owned())]);
            assert!(validate_chromium_env(&env).is_err(), "{key}={value:?}");
        }
    }

    #[test]
    fn command_applies_validated_env_and_rejects_bad_env() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut config = spec(WorkerRuntime::ChromiumBinary(std::env::current_exe()?));
        config.env_overrides.insert("TZ".into(), "UTC".into());
        let command = ChromiumLauncher::build_command(&config)?;
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs.iter().any(|(k, v)| {
            *k == std::ffi::OsStr::new("TZ") && *v == Some(std::ffi::OsStr::new("UTC"))
        }));
        config.env_overrides.insert("LD_PRELOAD".into(), "x".into());
        assert!(ChromiumLauncher::build_command(&config).is_err());
        Ok(())
    }
}
