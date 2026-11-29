//! Read-only inspections that do not launch a browser or open a graphics context.
#![forbid(unsafe_code)]

use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use core_domain::{EngineFamily, GraphicsBackendKind, HostFacts, HostPlatform};
use serde::{Deserialize, Serialize};

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const DEVICE_SIMULATION_NOTE: &str = "Desktop simulation only. iPhone-like mode requires testing_only and does not provide Safari, WebKit, or a physical phone.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PackageRootStatus {
    NotProvided,
    Absent,
    Unreadable,
    Malformed,
    Unverified,
}

impl PackageRootStatus {
    const fn description(self) -> &'static str {
        match self {
            Self::NotProvided => "not provided",
            Self::Absent => "no package found",
            Self::Unreadable => "package could not be read",
            Self::Malformed => "expected a directory with a valid manifest.json header",
            Self::Unverified => "manifest header found; package not verified",
        }
    }
}

#[derive(Debug, Serialize)]
struct EngineStatus {
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct Engines {
    chromium: EngineStatus,
    firefox: EngineStatus,
}

/// A successful inspection does not imply an installed or runnable engine.
#[derive(Debug, Serialize)]
pub struct DoctorReport {
    cli_status: &'static str,
    browser_readiness: &'static str,
    host: HostFacts,
    package_root: PackageRootStatus,
    engines: Engines,
    pub device_catalog_version: Option<String>,
    pub device_preset_count: usize,
    pub device_simulation_note: String,
}

impl DoctorReport {
    pub(crate) fn write_text(&self, sink: &mut dyn Write) -> io::Result<()> {
        writeln!(sink, "CLI: {}", self.cli_status)?;
        writeln!(sink, "Host: {} ({})", self.host.os, self.host.arch)?;
        writeln!(
            sink,
            "Display session hint: {}",
            if self.host.display_available {
                "present"
            } else {
                "not detected"
            }
        )?;
        writeln!(sink, "Graphics: {}", self.host.graphics_notes)?;
        writeln!(sink, "Package root: {}", self.package_root.description())?;
        writeln!(sink, "Browser: not ready")?;
        writeln!(sink, "Chromium: not installed")?;
        writeln!(sink, "Firefox: not installed")?;
        writeln!(
            sink,
            "Device catalog: {} ({} presets). {}",
            self.device_catalog_version
                .as_deref()
                .map_or("unavailable", |version| version),
            self.device_preset_count,
            self.device_simulation_note
        )
    }

    pub(crate) fn package_warning(&self) -> Option<&'static str> {
        match self.package_root {
            PackageRootStatus::Absent
            | PackageRootStatus::Unreadable
            | PackageRootStatus::Malformed => Some(self.package_root.description()),
            PackageRootStatus::NotProvided | PackageRootStatus::Unverified => None,
        }
    }
}

/// Inspect host hints and the optional package directory without trusting its contents.
#[must_use]
pub fn inspect(package_root: Option<&Path>) -> DoctorReport {
    let (device_catalog_version, device_preset_count) = match core_identity::builtin_catalog() {
        Ok(catalog) => (Some(catalog.catalog_version), catalog.presets.len()),
        Err(_) => (None, 0),
    };
    DoctorReport {
        device_catalog_version,
        device_preset_count,
        device_simulation_note: DEVICE_SIMULATION_NOTE.to_owned(),
        cli_status: "ok",
        browser_readiness: "not_ready",
        host: HostFacts {
            os: env::consts::OS.into(),
            arch: env::consts::ARCH.into(),
            supported_platform: HostPlatform::current(),
            display_available: display_hint(),
            graphics_backend: GraphicsBackendKind::HeadlessUnprobed,
            graphics_notes: graphics_notes(),
        },
        package_root: package_root.map_or(PackageRootStatus::NotProvided, inspect_package_root),
        engines: Engines {
            chromium: EngineStatus {
                status: "not_installed",
            },
            firefox: EngineStatus {
                status: "not_installed",
            },
        },
    }
}

fn display_hint() -> bool {
    #[cfg(target_os = "linux")]
    {
        ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
    }
    #[cfg(target_os = "windows")]
    {
        // shortcut: SESSIONNAME is a hint; use a safe OS display API when native probing is available.
        env::var("SESSIONNAME").is_ok_and(|name| {
            name.eq_ignore_ascii_case("console")
                || name
                    .get(..4)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rdp-"))
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

fn graphics_notes() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        let vendors: std::collections::BTreeSet<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix("card"))
                    .is_some_and(|number| {
                        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
                    })
            })
            .filter_map(|entry| fs::read_to_string(entry.path().join("device/vendor")).ok())
            .filter_map(|entry| {
                let vendor = entry.trim();
                (vendor.len() == 6
                    && vendor
                        .strip_prefix("0x")
                        .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit())))
                .then(|| vendor.to_ascii_lowercase())
            })
            .collect();
        if !vendors.is_empty() {
            return format!(
                "DRM vendor IDs: {}; acceleration not probed.",
                vendors.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
    }
    "Graphics acceleration not probed.".into()
}

// Only the header is inspected in G01. It is never promoted to a VerifiedPackage.
#[derive(Deserialize)]
struct PackageHeader {
    #[serde(rename = "engine_family")]
    _engine_family: EngineFamily,
    package_id: String,
    upstream_version: String,
}

fn inspect_package_root(root: &Path) -> PackageRootStatus {
    use PackageRootStatus::{Absent, Malformed, Unreadable, Unverified};

    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Malformed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Absent,
        Err(_) => return Unreadable,
    }
    if fs::read_dir(root).is_err() {
        return Unreadable;
    }
    let manifest = root.join("manifest.json");
    match fs::symlink_metadata(&manifest) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_MANIFEST_BYTES => {}
        Ok(_) => return Malformed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Absent,
        Err(_) => return Unreadable,
    }
    let mut bytes = Vec::new();
    if File::open(manifest)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .is_err()
    {
        return Unreadable;
    }
    if bytes.len() as u64 <= MAX_MANIFEST_BYTES
        && serde_json::from_slice::<PackageHeader>(&bytes).is_ok_and(|header| {
            !header.package_id.trim().is_empty() && !header.upstream_version.trim().is_empty()
        })
    {
        Unverified
    } else {
        Malformed
    }
}
