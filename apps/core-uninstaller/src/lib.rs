#![forbid(unsafe_code)]

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UninstallPlan {
    pub product_code: Option<String>,
    pub install_dir: Option<PathBuf>,
    pub data_root: Option<PathBuf>,
    pub purge_data: bool,
    pub quiet: bool,
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MsiCommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallerOutcome {
    pub msi_command: Option<MsiCommandSpec>,
    pub removed_install_dir: bool,
    pub data_preserved: bool,
    pub data_purged: bool,
    pub dry_run: bool,
}

pub fn validate_product_code(code: &str) -> Result<String, CoreError> {
    let guid = code
        .strip_prefix('{')
        .and_then(|inner| inner.strip_suffix('}'))
        .unwrap_or(code);
    if guid.len() != 36
        || guid.bytes().enumerate().any(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b != b'-'
            } else {
                !b.is_ascii_hexdigit()
            }
        })
    {
        return Err(invalid("Invalid MSI product code."));
    }
    Ok(format!("{{{}}}", guid.to_ascii_uppercase()))
}

pub fn build_msiexec_command(plan: &UninstallPlan) -> Result<Option<MsiCommandSpec>, CoreError> {
    plan.product_code
        .as_deref()
        .map(|code| {
            Ok(MsiCommandSpec {
                program: "msiexec.exe".into(),
                args: vec![
                    "/x".into(),
                    validate_product_code(code)?,
                    if plan.quiet { "/qn" } else { "/qb" }.into(),
                ],
            })
        })
        .transpose()
}

pub fn execute_uninstall_plan(plan: &UninstallPlan) -> Result<UninstallerOutcome, CoreError> {
    let msi_command = build_msiexec_command(plan)?;
    if plan.purge_data && plan.data_root.is_none() {
        return Err(invalid("Purging data requires an explicit data root."));
    }
    let install = plan
        .install_dir
        .as_deref()
        .map(removable_dir)
        .transpose()?
        .flatten();
    let data = plan
        .data_root
        .as_deref()
        .map(removable_dir)
        .transpose()?
        .flatten();
    if let (Some(install), Some(data)) = (&install, &data)
        && (inside(install, data) || inside(data, install))
    {
        return Err(invalid("Install and data directories must not overlap."));
    }
    if let Some(install) = &install {
        for protected in ["data", "profiles"] {
            if install.join(protected).symlink_metadata().is_ok() {
                return Err(invalid(
                    "The installation contains profile data; refusing recursive removal.",
                ));
            }
        }
    }
    let mut outcome = UninstallerOutcome {
        msi_command,
        removed_install_dir: false,
        data_preserved: true,
        data_purged: false,
        dry_run: plan.dry_run,
    };
    if !plan.dry_run {
        if let Some(install) = &install {
            remove(install)?;
            outcome.removed_install_dir = true;
        }
        if plan.purge_data
            && let Some(data) = &data
        {
            remove(data)?;
            outcome.data_purged = true;
            outcome.data_preserved = false;
        }
    }
    Ok(outcome)
}

fn inside(path: &Path, parent: &Path) -> bool {
    #[cfg(windows)]
    let (path, parent) = (
        PathBuf::from(path.to_string_lossy().to_lowercase()),
        PathBuf::from(parent.to_string_lossy().to_lowercase()),
    );
    path.starts_with(parent)
}

fn removable_dir(path: &Path) -> Result<Option<PathBuf>, CoreError> {
    if path.parent().is_none()
        || !path.is_absolute()
        || path.components().any(|part| part == Component::ParentDir)
        || path
            .to_string_lossy()
            .split(['/', '\\'])
            .any(|segment| segment == "..")
    {
        return Err(invalid(
            "Use an absolute, non-root directory without parent traversal.",
        ));
    }
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.file_type().is_dir() => {}
        _ => {
            return Err(invalid(
                "The uninstall directory is inaccessible or is not a regular directory.",
            ));
        }
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| invalid("Could not resolve the uninstall directory."))?;
    if canonical.parent().is_none() {
        return Err(invalid("Refusing to remove a filesystem root."));
    }
    Ok(Some(canonical))
}

fn remove(path: &Path) -> Result<(), CoreError> {
    fs::remove_dir_all(path).map_err(|_| {
        error(
            ErrorCode::RecoveryRequired,
            "Directory removal did not finish. Inspect the installation before retrying.",
        )
    })
}
fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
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
