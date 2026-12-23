//! Offline local command implementations shared between the CLI and MCP server.

use std::path::{Path, PathBuf};

use core_contracts::CoreError;
use core_domain::ErrorCode;
use serde::Serialize;
use serde_json::Value;

use crate::commands::live::Failure;
use crate::commands::types::{Command, InstallAction, InstallCmd};
use crate::install::{self, InstallComponent};

/// Outcome of attempting a local offline command before falling back to the daemon.
pub(crate) enum LocalDispatch {
    Handled(Result<Value, Failure>),
    Remote(Box<Command>),
}

/// Attempt to execute a local offline command. Returns `LocalDispatch::Remote(command)` if it needs the daemon.
pub(crate) fn try_dispatch(command: Command) -> LocalDispatch {
    let result = match command {
        Command::Install(InstallCmd {
            action:
                Some(InstallAction::Plan {
                    component,
                    install_dir,
                    data_root,
                    portable,
                    offline_bundle,
                }),
            ..
        }) => run_install_plan(&component, install_dir, data_root, portable, offline_bundle),
        Command::Install(InstallCmd {
            action:
                Some(InstallAction::Repair {
                    install_dir,
                    data_root,
                    offline_bundle,
                }),
            ..
        })
        | Command::Repair {
            install_dir,
            data_root,
            offline_bundle,
        } => run_install_repair(&install_dir, &data_root, offline_bundle.as_deref()),
        Command::Install(InstallCmd {
            action:
                Some(InstallAction::Uninstall {
                    install_dir,
                    data_root,
                    purge_data,
                }),
            ..
        })
        | Command::Uninstall {
            install_dir,
            data_root,
            purge_data,
        } => run_install_uninstall(&install_dir, &data_root, purge_data),
        Command::Install(InstallCmd {
            action: None,
            component,
            install_dir,
            data_root,
            portable,
            offline_bundle,
            plan_only,
        }) => {
            let Some(install_dir) = install_dir else {
                return LocalDispatch::Handled(Err(Failure::invalid(
                    "The --install-dir option is required.",
                )));
            };
            run_install(
                &component,
                install_dir,
                data_root,
                portable,
                offline_bundle,
                plan_only,
            )
        }
        Command::MediaInventory { extension } => run_media_inventory(extension.as_deref()),
        other => return LocalDispatch::Remote(Box::new(other)),
    };
    LocalDispatch::Handled(result)
}

pub(crate) fn run_install_plan(
    component: &[InstallComponent],
    install_dir: PathBuf,
    data_root: Option<PathBuf>,
    portable: bool,
    offline_bundle: Option<PathBuf>,
) -> Result<Value, Failure> {
    encode_result(install::build_install_plan(
        component,
        install_dir,
        data_root,
        portable,
        offline_bundle,
    ))
}

pub(crate) fn run_install(
    component: &[InstallComponent],
    install_dir: PathBuf,
    data_root: Option<PathBuf>,
    portable: bool,
    offline_bundle: Option<PathBuf>,
    plan_only: bool,
) -> Result<Value, Failure> {
    let plan =
        install::build_install_plan(component, install_dir, data_root, portable, offline_bundle)
            .map_err(map_install_error)?;
    if plan_only {
        encode_value(plan)
    } else {
        encode_result(install::execute_install(&plan))
    }
}

pub(crate) fn run_install_repair(
    install_dir: &Path,
    data_root: &Path,
    offline_bundle: Option<&Path>,
) -> Result<Value, Failure> {
    encode_result(install::repair_install(
        install_dir,
        data_root,
        offline_bundle,
    ))
}

pub(crate) fn run_install_uninstall(
    install_dir: &Path,
    data_root: &Path,
    purge_data: bool,
) -> Result<Value, Failure> {
    encode_result(install::uninstall_install(
        install_dir,
        data_root,
        purge_data,
    ))
}

pub(crate) fn run_media_inventory(extension: Option<&Path>) -> Result<Value, Failure> {
    match extension {
        Some(path) => encode_result(install::inspect_extension_provenance(path)),
        None => encode_value(install::media_codec_inventory()),
    }
}

fn encode_result<T: Serialize>(result: Result<T, CoreError>) -> Result<Value, Failure> {
    encode_value(result.map_err(map_install_error)?)
}

fn encode_value<T: Serialize>(value: T) -> Result<Value, Failure> {
    serde_json::to_value(value).map_err(|_| Failure {
        code: ErrorCode::OutcomeUnknown,
        message: "Could not encode the installation result.",
    })
}

fn map_install_error(error: CoreError) -> Failure {
    Failure {
        code: error.code,
        message: match error.code {
            ErrorCode::InvalidConfiguration => "The installation request or its paths are invalid.",
            ErrorCode::MissingPackage => "A required installation file is missing.",
            ErrorCode::SignatureFailed => {
                "An installation file did not match its expected SHA-256 inventory."
            }
            ErrorCode::UnsupportedCapability => "The extension format is unsupported.",
            _ => "The installation operation could not be completed.",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_install_and_media_helpers_handle_valid_and_error_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let install_dir = temp.path().join("inst");
        let data_root = temp.path().join("data");

        assert!(
            run_install_plan(
                &[InstallComponent::Cli],
                install_dir.clone(),
                Some(data_root.clone()),
                true,
                None,
            )
            .is_ok()
        );
        assert!(
            run_install(
                &[InstallComponent::Cli],
                install_dir.clone(),
                Some(data_root.clone()),
                true,
                None,
                true,
            )
            .is_ok()
        );
        assert!(run_install_repair(&install_dir, &data_root, None).is_err());
        assert!(run_install_uninstall(&install_dir, &data_root, false).is_err());
        assert!(run_media_inventory(None).is_ok());
        assert!(run_media_inventory(Some(&temp.path().join("missing.crx"))).is_err());

        for code in [
            ErrorCode::InvalidConfiguration,
            ErrorCode::MissingPackage,
            ErrorCode::SignatureFailed,
            ErrorCode::UnsupportedCapability,
            ErrorCode::OutcomeUnknown,
        ] {
            let mapped = map_install_error(CoreError {
                code,
                message: "err".to_owned(),
                retry_hint: core_domain::RetryHint::Never,
                operation_id: None,
                safe_details: std::collections::BTreeMap::new(),
            });
            assert_eq!(mapped.code, code);
        }
        Ok(())
    }
}
