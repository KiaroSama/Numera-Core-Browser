//! Read-only inspections that do not launch a browser or open a graphics context.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use core_domain::{EngineFamily, GraphicsBackendKind, HostFacts, HostPlatform};
use serde::{Deserialize, Serialize};

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const DEVICE_SIMULATION_NOTE: &str = "Desktop simulation only. iPhone-like mode requires testing_only and does not provide Safari, WebKit, or a physical phone.";
/// Additive v0.6.0 clean-room identity parity surfaces exposed across CLI, MCP, and contracts.
pub const IDENTITY_PARITY_SURFACES: &[&str] = &[
    "http_client_hints",
    "webgl_params",
    "audio_profile",
    "media_codecs",
    "battery",
    "network_info",
    "match_media",
    "screen_orientation",
    "webrtc_public_ip",
    "client_rects_noise",
    "system_ui_font",
    "webauthn_uvpaa",
    "bluetooth_available",
    "storage_quota_mib",
    "line_break_style",
    "emoji_fallback_font",
    "headless_window_frame",
    "telemetry_disabled",
];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RuntimePresence {
    Present,
    NotInstalled,
}

impl RuntimePresence {
    const fn description(self) -> &'static str {
        match self {
            Self::Present => "runtime entrypoint found; launch and provenance not verified",
            Self::NotInstalled => "not installed",
        }
    }
}

#[derive(Debug, Serialize)]
struct EngineStatus {
    status: RuntimePresence,
}

impl EngineStatus {
    fn probe(
        exe_dir: Option<&Path>,
        fallback_dir: Option<&Path>,
        override_path: Option<OsString>,
        entrypoints: &[&str],
    ) -> Self {
        let path = override_path.map(PathBuf::from).or_else(|| {
            [exe_dir, fallback_dir]
                .into_iter()
                .flatten()
                .find_map(|dir| {
                    entrypoints
                        .iter()
                        .map(|entry| dir.join(format!("{entry}{}", env::consts::EXE_SUFFIX)))
                        .find(|candidate| runtime_entrypoint_present(candidate))
                })
        });
        let status = if path.as_deref().is_some_and(runtime_entrypoint_present) {
            RuntimePresence::Present
        } else {
            RuntimePresence::NotInstalled
        };
        Self { status }
    }
}

fn shared_app_data_dir() -> Option<PathBuf> {
    fn absolute_env(name: &str) -> Option<PathBuf> {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }
    let dir = if cfg!(windows) {
        absolute_env("LOCALAPPDATA").map(|path| path.join("NumeraCoreBrowser"))
    } else {
        absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|home| home.join(".local/share")))
            .map(|path| path.join("numera-core-browser"))
    }?;
    (!dir
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir)))
    .then_some(dir)
}

#[derive(Debug, Serialize)]
struct Engines {
    chromium: EngineStatus,
    firefox: EngineStatus,
}

impl Engines {
    #[cfg(test)]
    fn probe(exe_dir: Option<&Path>, lookup: impl Fn(&'static str) -> Option<OsString>) -> Self {
        Self::probe_with_fallback(exe_dir, None, lookup)
    }

    fn probe_with_fallback(
        exe_dir: Option<&Path>,
        fallback_dir: Option<&Path>,
        lookup: impl Fn(&'static str) -> Option<OsString>,
    ) -> Self {
        Self {
            chromium: EngineStatus::probe(
                exe_dir,
                fallback_dir,
                lookup("NUMERA_CORE_CHROMIUM_EXE"),
                &["engines/chromium/runtime/chrome", "engines/chromium/chrome"],
            ),
            firefox: EngineStatus::probe(
                exe_dir,
                fallback_dir,
                lookup("NUMERA_CORE_FIREFOX_EXE"),
                &[
                    "engines/firefox/runtime/firefox",
                    "engines/firefox/firefox/firefox",
                    "engines/firefox/firefox",
                ],
            ),
        }
    }

    const fn browser_readiness(&self) -> &'static str {
        use RuntimePresence::{NotInstalled, Present};
        match (self.chromium.status, self.firefox.status) {
            (Present, Present) => "ready",
            (Present, NotInstalled) | (NotInstalled, Present) => "partial",
            (NotInstalled, NotInstalled) => "not_ready",
        }
    }
}

fn runtime_entrypoint_present(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && (metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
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
    pub identity_parity_surfaces: &'static [&'static str],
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
        writeln!(
            sink,
            "Browser: {}",
            self.browser_readiness.replace('_', " ")
        )?;
        writeln!(
            sink,
            "Chromium: {}",
            self.engines.chromium.status.description()
        )?;
        writeln!(
            sink,
            "Firefox: {}",
            self.engines.firefox.status.description()
        )?;
        writeln!(
            sink,
            "Device catalog: {} ({} presets). {}",
            self.device_catalog_version
                .as_deref()
                .map_or("unavailable", |version| version),
            self.device_preset_count,
            self.device_simulation_note
        )?;
        writeln!(
            sink,
            "Identity parity surfaces: {}",
            self.identity_parity_surfaces.join(", ")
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

/// Inspect host hints, engine entrypoints, and the optional package directory without launching a browser.
#[must_use]
pub fn inspect(package_root: Option<&Path>) -> DoctorReport {
    let executable = env::current_exe().ok();
    let shared_dir = shared_app_data_dir();
    let engines = Engines::probe_with_fallback(
        executable.as_deref().and_then(Path::parent),
        shared_dir.as_deref(),
        env::var_os,
    );
    let (device_catalog_version, device_preset_count) = match core_identity::builtin_catalog() {
        Ok(catalog) => (Some(catalog.catalog_version), catalog.presets.len()),
        Err(_) => (None, 0),
    };
    DoctorReport {
        device_catalog_version,
        device_preset_count,
        device_simulation_note: DEVICE_SIMULATION_NOTE.to_owned(),
        identity_parity_surfaces: IDENTITY_PARITY_SURFACES,
        cli_status: "ok",
        browser_readiness: engines.browser_readiness(),
        host: HostFacts {
            os: env::consts::OS.into(),
            arch: env::consts::ARCH.into(),
            supported_platform: HostPlatform::current(),
            display_available: display_hint(),
            graphics_backend: GraphicsBackendKind::HeadlessUnprobed,
            graphics_notes: graphics_notes(),
        },
        package_root: package_root.map_or(PackageRootStatus::NotProvided, inspect_package_root),
        engines,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_fixture(path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, b"test-only runtime entrypoint")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    #[test]
    fn adjacent_runtime_readiness_counts_detected_engines() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let probe = || Engines::probe(Some(root.path()), |_| None);
        assert_eq!(probe().browser_readiness(), "not_ready");

        let firefox = root.path().join(format!(
            "engines/firefox/runtime/firefox{}",
            env::consts::EXE_SUFFIX
        ));
        runtime_fixture(&firefox)?;
        let engines = probe();
        assert_eq!(engines.firefox.status, RuntimePresence::Present);
        assert_eq!(engines.chromium.status, RuntimePresence::NotInstalled);
        assert_eq!(engines.browser_readiness(), "partial");

        runtime_fixture(&root.path().join(format!(
            "engines/chromium/runtime/chrome{}",
            env::consts::EXE_SUFFIX
        )))?;
        assert_eq!(probe().browser_readiness(), "ready");

        fs::remove_file(firefox)?;
        let engines = probe();
        assert_eq!(engines.chromium.status, RuntimePresence::Present);
        assert_eq!(engines.firefox.status, RuntimePresence::NotInstalled);
        assert_eq!(engines.browser_readiness(), "partial");
        Ok(())
    }

    #[test]
    fn explicit_overrides_are_probed_per_engine() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let chromium = root
            .path()
            .join(format!("custom Chromium{}", env::consts::EXE_SUFFIX));
        let firefox = root
            .path()
            .join(format!("custom Firefox{}", env::consts::EXE_SUFFIX));
        let probe = || {
            Engines::probe(None, |name| match name {
                "NUMERA_CORE_CHROMIUM_EXE" => Some(chromium.as_os_str().to_owned()),
                "NUMERA_CORE_FIREFOX_EXE" => Some(firefox.as_os_str().to_owned()),
                _ => None,
            })
        };

        runtime_fixture(&chromium)?;
        let engines = probe();
        assert_eq!(engines.chromium.status, RuntimePresence::Present);
        assert_eq!(engines.firefox.status, RuntimePresence::NotInstalled);
        assert_eq!(engines.browser_readiness(), "partial");

        runtime_fixture(&firefox)?;
        assert_eq!(probe().browser_readiness(), "ready");
        Ok(())
    }

    #[test]
    fn invalid_override_does_not_fall_back_to_an_adjacent_file() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        runtime_fixture(&root.path().join(format!(
            "engines/chromium/runtime/chrome{}",
            env::consts::EXE_SUFFIX
        )))?;
        let engines = Engines::probe(Some(root.path()), |name| {
            (name == "NUMERA_CORE_CHROMIUM_EXE").then(|| root.path().as_os_str().to_owned())
        });
        assert_eq!(engines.chromium.status, RuntimePresence::NotInstalled);
        assert_eq!(engines.browser_readiness(), "not_ready");
        Ok(())
    }

    #[test]
    fn probe_falls_back_to_shared_app_data_dir() -> io::Result<()> {
        let exe_root = tempfile::tempdir()?;
        let shared_root = tempfile::tempdir()?;
        runtime_fixture(&shared_root.path().join(format!(
            "engines/chromium/runtime/chrome{}",
            env::consts::EXE_SUFFIX
        )))?;
        runtime_fixture(&shared_root.path().join(format!(
            "engines/firefox/firefox/firefox{}",
            env::consts::EXE_SUFFIX
        )))?;
        let engines =
            Engines::probe_with_fallback(Some(exe_root.path()), Some(shared_root.path()), |_| None);
        assert_eq!(engines.chromium.status, RuntimePresence::Present);
        assert_eq!(engines.firefox.status, RuntimePresence::Present);
        assert_eq!(engines.browser_readiness(), "ready");
        Ok(())
    }

    #[test]
    fn inspect_and_write_text_cover_package_root_states() -> io::Result<()> {
        let report = inspect(None);
        assert_eq!(report.cli_status, "ok");
        assert!(report.package_warning().is_none());
        let mut buf = Vec::new();
        report.write_text(&mut buf)?;
        let text = String::from_utf8_lossy(&buf);
        assert!(text.contains("CLI: ok"));
        assert!(text.contains("Package root: not provided"));

        let missing_tmp = tempfile::tempdir()?;
        let missing = missing_tmp.path().join("does-not-exist");
        let missing_report = inspect(Some(&missing));
        assert!(missing_report.package_warning().is_some());

        let empty = tempfile::tempdir()?;
        assert_eq!(
            inspect_package_root(empty.path()),
            PackageRootStatus::Absent
        );

        let bad_manifest = tempfile::tempdir()?;
        fs::write(bad_manifest.path().join("manifest.json"), b"{bad")?;
        assert_eq!(
            inspect_package_root(bad_manifest.path()),
            PackageRootStatus::Malformed
        );

        let good_manifest = tempfile::tempdir()?;
        fs::write(
            good_manifest.path().join("manifest.json"),
            br#"{"engine_family":"chromium","package_id":"pkg-1","upstream_version":"158.0"}"#,
        )?;
        assert_eq!(
            inspect_package_root(good_manifest.path()),
            PackageRootStatus::Unverified
        );
        let good_report = inspect(Some(good_manifest.path()));
        assert!(good_report.package_warning().is_none());

        let file_tmp = tempfile::tempdir()?;
        let file_root = file_tmp.path().join("not-a-dir");
        fs::write(&file_root, b"x")?;
        assert_eq!(
            inspect_package_root(&file_root),
            PackageRootStatus::Malformed
        );

        let _ = shared_app_data_dir();
        Ok(())
    }
}
