use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    process::Command,
};

use core_contracts::CoreError;
use core_domain::ErrorCode;
use serde::{Deserialize, Serialize};

use crate::{contains_line_break_or_control, core_error};

pub fn validate_firefox_profile_dir(profile_dir: &Path) -> Result<(), CoreError> {
    if !profile_dir.is_absolute()
        || profile_dir
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Firefox profile path must be absolute and contain no parent traversal.",
        ));
    }
    match fs::metadata(profile_dir) {
        Ok(metadata) if metadata.is_dir() => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        _ => {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Cannot inspect Firefox profile directory.",
            ));
        }
    }
    for marker in [
        "Local State",
        "First Run",
        "Default/Preferences",
        "Default/Network",
        "Default/Local Storage",
    ] {
        match fs::symlink_metadata(profile_dir.join(marker)) {
            Ok(_) => {
                return Err(core_error(
                    ErrorCode::IncompatibleProfileData,
                    "Firefox cannot use a profile directory containing Chromium data.",
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => {
                return Err(core_error(
                    ErrorCode::InvalidConfiguration,
                    "Cannot inspect profile format markers.",
                ));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirefoxLaunchSpec {
    pub executable: PathBuf,
    pub profile_dir: PathBuf,
    pub args: Vec<String>,
    pub env_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub startup_urls: Vec<String>,
}

pub fn build_firefox_launch_spec(
    executable: &Path,
    profile_dir: &Path,
    extra_env: &BTreeMap<String, String>,
) -> Result<FirefoxLaunchSpec, CoreError> {
    if !executable.is_absolute() {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Firefox executable path must be absolute.",
        ));
    }
    validate_firefox_profile_dir(profile_dir)?;
    let profile_arg = profile_dir
        .to_str()
        .filter(|value| !contains_line_break_or_control(value))
        .ok_or_else(|| {
            core_error(
                ErrorCode::InvalidConfiguration,
                "Firefox profile path cannot be represented as a launch argument.",
            )
        })?;
    let env_overrides = validate_firefox_env(extra_env)?;
    Ok(FirefoxLaunchSpec {
        executable: executable.into(),
        profile_dir: profile_dir.into(),
        args: vec!["-no-remote".into(), "-profile".into(), profile_arg.into()],
        env_overrides,
        startup_urls: Vec::new(),
    })
}

pub fn validate_firefox_env(
    extra_env: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, CoreError> {
    let mut env_overrides = BTreeMap::from([("MOZ_DISABLE_AUTO_SAFE_MODE".into(), "1".into())]);
    for (name, value) in extra_env {
        if !(name == "TZ" || name.eq_ignore_ascii_case("MOZ_DISABLE_AUTO_SAFE_MODE"))
            || contains_line_break_or_control(value)
        {
            return Err(core_error(
                ErrorCode::InvalidConfiguration,
                "Invalid or unsafe Firefox environment override.",
            ));
        }
        if name.eq_ignore_ascii_case("MOZ_DISABLE_AUTO_SAFE_MODE") {
            if value != "1" {
                return Err(core_error(
                    ErrorCode::InvalidConfiguration,
                    "Firefox automatic safe mode must stay disabled.",
                ));
            }
        } else {
            env_overrides.insert(name.clone(), value.clone());
        }
    }
    Ok(env_overrides)
}

pub fn build_firefox_command(spec: &FirefoxLaunchSpec) -> Result<Command, CoreError> {
    let checked =
        build_firefox_launch_spec(&spec.executable, &spec.profile_dir, &spec.env_overrides)?;
    if spec.args != checked.args
        || spec.startup_urls.len() > 16
        || spec.startup_urls.iter().any(|url| {
            url.len() > 2048
                || url.starts_with('-')
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
                || !(url == "about:blank"
                    || url.starts_with("http://")
                    || url.starts_with("https://"))
        })
    {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Invalid Firefox launch arguments or startup URLs.",
        ));
    }
    let mut command = Command::new(checked.executable);
    command.args(checked.args).envs(checked.env_overrides);
    for url in &spec.startup_urls {
        command.arg("-url").arg(url);
    }
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("MOZ_DISABLE_") && upper.ends_with("_SANDBOX") {
            command.env_remove(name);
        }
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_markers_reject_the_profile() -> Result<(), Box<dyn std::error::Error>> {
        for marker in ["Local State", "Default/Preferences"] {
            let dir = tempfile::tempdir()?;
            let file = dir.path().join(marker);
            fs::create_dir_all(file.parent().ok_or("Missing fixture directory")?)?;
            fs::write(file, b"{}")?;
            let code = validate_firefox_profile_dir(dir.path())
                .err()
                .map(|error| error.code);
            assert_eq!(code, Some(ErrorCode::IncompatibleProfileData));
        }
        Ok(())
    }

    #[test]
    fn clean_and_firefox_profiles_are_compatible() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        validate_firefox_profile_dir(dir.path())?;
        fs::write(dir.path().join("prefs.js"), b"// Firefox test profile\n")?;
        validate_firefox_profile_dir(dir.path())?;
        assert!(validate_firefox_profile_dir(Path::new("relative")).is_err());
        Ok(())
    }

    #[test]
    fn launch_uses_native_arguments_and_rejects_sandbox_disable()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let executable = dir.path().join("firefox");
        let profile = dir.path().join("profile space");
        let env = BTreeMap::from([("TZ".into(), "Etc/UTC".into())]);
        let spec = build_firefox_launch_spec(&executable, &profile, &env)?;
        assert_eq!(
            spec.args,
            [
                "-no-remote",
                "-profile",
                profile.to_str().ok_or("Invalid test path")?
            ]
        );
        assert_eq!(
            spec.env_overrides
                .get("MOZ_DISABLE_AUTO_SAFE_MODE")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            spec.env_overrides.get("TZ").map(String::as_str),
            Some("Etc/UTC")
        );
        let unsafe_env = BTreeMap::from([("moz_disable_content_sandbox".into(), "1".into())]);
        assert!(build_firefox_launch_spec(&executable, &profile, &unsafe_env).is_err());
        Ok(())
    }
}
