//! Offline local command implementations shared between the CLI and MCP server.

use std::path::{Path, PathBuf};

use core_contracts::CoreError;
use core_domain::ErrorCode;
use serde::Serialize;
use serde_json::Value;

use crate::commands::live::Failure;
use crate::commands::types::{
    Command, Device, DeviceEngineArg, DeviceOrientationArg, DeviceStrictnessArg, InstallAction,
    InstallCmd,
};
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
        Command::Device(Device::List { os }) => run_device_list(os.as_deref()),
        Command::Device(Device::Inspect {
            preset_id,
            engine,
            orientation,
            strictness,
        }) => {
            let eng = match engine {
                DeviceEngineArg::Chromium => "chromium",
                DeviceEngineArg::Firefox => "firefox",
            };
            let orient = orientation.map(|o| match o {
                DeviceOrientationArg::Portrait => "portrait",
                DeviceOrientationArg::Landscape => "landscape",
            });
            let strict = match strictness {
                DeviceStrictnessArg::Strict => "strict",
                DeviceStrictnessArg::TestingOnly => "testing_only",
            };
            run_device_inspect(&preset_id, eng, orient, strict)
        }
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

pub(crate) fn run_device_list(os_filter: Option<&str>) -> Result<Value, Failure> {
    let catalog = core_identity::builtin_catalog().map_err(|_| Failure {
        code: ErrorCode::InvalidConfiguration,
        message: "Device catalog is unavailable.",
    })?;
    let presets: Vec<_> = match os_filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(os) => catalog.presets_by_os_family(os),
        None => catalog.presets.iter().collect(),
    };
    let rows: Vec<Value> = presets
        .into_iter()
        .map(|preset| {
            serde_json::json!({
                "preset_id": preset.preset_id,
                "display_name": preset.display_name,
                "os_family": core_identity::DeviceCatalog::preset_os_family(preset),
                "device_mode": preset.device_mode,
                "navigator_platform": preset.navigator_platform,
                "base_orientation": preset.base_orientation,
                "geometry": preset.geometry,
                "interaction": preset.interaction,
                "requires_testing_only": preset.requires_testing_only_on_desktop_engines,
                "os_fonts": core_identity::cohesive_os_fonts(
                    core_identity::DeviceCatalog::preset_os_family(preset)
                ),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "catalog_version": catalog.catalog_version,
        "count": rows.len(),
        "os_families": ["windows", "linux", "macos", "android", "ios"],
        "presets": rows,
    }))
}

pub(crate) fn run_device_inspect(
    preset_id: &str,
    engine: &str,
    orientation: Option<&str>,
    strictness: &str,
) -> Result<Value, Failure> {
    let catalog = core_identity::builtin_catalog().map_err(|_| Failure {
        code: ErrorCode::InvalidConfiguration,
        message: "Device catalog is unavailable.",
    })?;
    let id = core_identity::DevicePresetId::parse(preset_id)
        .map_err(|_| Failure::invalid("Invalid device preset_id."))?;
    let (engine_family, engine_version) = match engine.trim().to_ascii_lowercase().as_str() {
        "chromium" => (core_domain::EngineFamily::Chromium, "159.0.8154.34"),
        "firefox" => (core_domain::EngineFamily::Firefox, "161.0"),
        _ => return Err(Failure::invalid("engine must be 'chromium' or 'firefox'.")),
    };
    let host_platform =
        core_domain::HostPlatform::current().unwrap_or(core_domain::HostPlatform::WindowsX8664);
    let build = core_identity::EngineBuild {
        engine_family,
        engine_version: engine_version.to_owned(),
        host_platform,
    };
    let strict = match strictness.trim().to_ascii_lowercase().as_str() {
        "strict" => core_identity::DeviceStrictness::Strict,
        "testing_only" => core_identity::DeviceStrictness::TestingOnly,
        _ => {
            return Err(Failure::invalid(
                "strictness must be 'strict' or 'testing_only'.",
            ));
        }
    };
    let orient = match orientation
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") => None,
        Some("portrait") => Some(core_identity::DeviceOrientation::Portrait),
        Some("landscape") => Some(core_identity::DeviceOrientation::Landscape),
        Some(_) => {
            return Err(Failure::invalid(
                "orientation must be 'portrait' or 'landscape'.",
            ));
        }
    };
    let resolved =
        core_identity::resolve_device_with_overrides(&catalog, &id, &build, strict, orient, None)
            .map_err(|err| Failure {
            code: err.code,
            message: if err.code == ErrorCode::UnsupportedCapability {
                "iPhone-like simulation requires testing_only strictness on desktop engines."
            } else {
                "Could not resolve the requested device preset."
            },
        })?;
    encode_value(resolved)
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

    #[test]
    fn device_list_and_inspect_cover_all_os_families_and_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let all = run_device_list(None).map_err(|f| f.message)?;
        assert_eq!(all["count"], 8);
        for os in ["windows", "linux", "macos", "android", "ios"] {
            let filtered = run_device_list(Some(os)).map_err(|f| f.message)?;
            assert!(filtered["count"].as_u64().is_some_and(|n| n >= 1));
        }

        assert!(run_device_inspect("desktop-macos-1440p", "chromium", None, "strict").is_ok());
        assert!(
            run_device_inspect(
                "desktop-windows-1080p",
                "firefox",
                Some("landscape"),
                "testing_only"
            )
            .is_ok()
        );
        assert!(
            run_device_inspect(
                "iphone-16-pro-sim",
                "chromium",
                Some("portrait"),
                "testing_only"
            )
            .is_ok()
        );
        assert!(run_device_inspect("iphone-16-pro-sim", "chromium", None, "strict").is_err());
        assert!(run_device_inspect("bad preset", "chromium", None, "strict").is_err());
        assert!(run_device_inspect("desktop-windows-1080p", "safari", None, "strict").is_err());
        assert!(
            run_device_inspect(
                "desktop-windows-1080p",
                "chromium",
                Some("diagonal"),
                "strict"
            )
            .is_err()
        );
        assert!(run_device_inspect("desktop-windows-1080p", "chromium", None, "relaxed").is_err());
        Ok(())
    }
}
