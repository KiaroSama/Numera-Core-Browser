//! Standalone engine lookup, IPC worker runner, and profile/snapshot helpers for core-gui.

use std::path::PathBuf;

use core_contracts::{CoreError, LaunchSnapshot, SessionView};
use core_domain::{EngineFamily, ErrorCode, ProfileId, RequestId, SessionLifecycle};

use crate::{ProfileRow, state::error};

pub(crate) fn apply_device_preset_args(
    cmd: &mut std::process::Command,
    engine: EngineFamily,
    device: &crate::state::DeviceSimState,
) {
    let orient = if device.portrait {
        core_identity::DeviceOrientation::Portrait
    } else {
        core_identity::DeviceOrientation::Landscape
    };
    let host =
        core_domain::HostPlatform::current().unwrap_or(core_domain::HostPlatform::WindowsX8664);
    let Ok(catalog) = core_identity::builtin_catalog() else {
        return;
    };
    let Ok(id) = core_identity::DevicePresetId::parse(&device.preset_id) else {
        return;
    };
    let engine_version = match engine {
        EngineFamily::Chromium => "159.0.8154.34",
        EngineFamily::Firefox => "161.0",
    };
    let build = core_identity::EngineBuild {
        engine_family: engine,
        engine_version: engine_version.into(),
        host_platform: host,
    };
    let Ok(resolved) = core_identity::resolve_device_with_overrides(
        &catalog,
        &id,
        &build,
        core_identity::DeviceStrictness::TestingOnly,
        Some(orient),
        None,
    ) else {
        return;
    };
    let profile = crate::persona::persona_profile(device.os_family, &id, engine_version);
    let is_desktop = resolved.device_mode == core_domain::DeviceMode::Desktop;
    let crlf = usize::from(device.os_family == crate::state::OsFamilyFilter::Windows);
    match engine {
        EngineFamily::Chromium => {
            // Isolate quick-launch profile so Chromium never reads stale global User Data icons.
            let safe_preset: String = id
                .as_str()
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .collect();
            if !safe_preset.is_empty() {
                let quick_root = crate::prefs::app_data_dir().join("quick-profiles");
                let dir_name = format!("chromium-{safe_preset}");
                let dir = quick_root.join(&dir_name);
                if !dir_name.contains("..")
                    && !dir_name.contains('/')
                    && !dir_name.contains('\\')
                    && dir.parent() == Some(quick_root.as_path())
                {
                    let _ = std::fs::create_dir_all(&dir);
                    cmd.arg(format!("--user-data-dir={}", dir.display()));
                }
            }
            // A3 / #27: Desktop profiles launch maximized; mobile presets keep real mobile viewport.
            if is_desktop {
                cmd.arg("--start-maximized");
            } else {
                cmd.arg(format!(
                    "--window-size={},{}",
                    resolved.geometry.viewport_width, resolved.geometry.viewport_height
                ));
                cmd.arg("--touch-events=enabled");
            }
            cmd.arg(format!("--user-agent={}", profile.chromium_ua));
            cmd.arg(format!("--numera-ua-platform={}", profile.ua_platform));
            cmd.arg(format!(
                "--numera-ua-platform-version={}",
                profile.ua_platform_version
            ));
            cmd.arg(format!(
                "--numera-ua-architecture={}",
                profile.ua_architecture
            ));
            cmd.arg(format!("--numera-ua-bitness={}", profile.ua_bitness));
            cmd.arg(format!(
                "--numera-ua-wow64={}",
                usize::from(profile.ua_wow64)
            ));
            cmd.arg(format!(
                "--numera-ua-mobile={}",
                usize::from(resolved.user_agent_mobile)
            ));
            if let Some(model) = resolved.ua_ch_model.as_deref() {
                cmd.arg(format!("--numera-ua-model={model}"));
            }
            cmd.arg(format!(
                "--numera-navigator-platform={}",
                resolved.navigator_platform
            ));
            cmd.arg(format!(
                "--numera-navigator-vendor={}",
                profile.navigator_vendor
            ));
            cmd.arg(format!(
                "--numera-hardware-concurrency={}",
                profile.hardware_concurrency
            ));
            cmd.arg(format!(
                "--numera-device-memory={}",
                profile.device_memory_gb
            ));
            cmd.arg(format!(
                "--numera-screen-width={}",
                resolved.geometry.screen_width
            ));
            cmd.arg(format!(
                "--numera-screen-height={}",
                resolved.geometry.screen_height
            ));
            cmd.arg(format!(
                "--numera-screen-avail-width={}",
                resolved.geometry.avail_width
            ));
            cmd.arg(format!(
                "--numera-screen-avail-height={}",
                resolved.geometry.avail_height
            ));
            cmd.arg(format!(
                "--numera-max-touch-points={}",
                resolved.interaction.max_touch_points
            ));
            cmd.arg(format!(
                "--numera-media-pointer={}",
                resolved.interaction.pointer.as_css_keyword()
            ));
            cmd.arg(format!(
                "--numera-media-hover={}",
                resolved.interaction.hover.as_css_keyword()
            ));
            cmd.arg(format!(
                "--numera-media-color-gamut={}",
                profile.color_gamut
            ));
            cmd.arg(format!(
                "--numera-media-dynamic-range={}",
                profile.dynamic_range
            ));
            cmd.arg(format!(
                "--numera-screen-orientation-type={}",
                resolved.orientation.screen_orientation_type()
            ));
            cmd.arg(format!(
                "--numera-screen-orientation-angle={}",
                resolved.orientation.screen_orientation_angle()
            ));
            cmd.arg(format!(
                "--numera-screen-dpr={:.2}",
                resolved.geometry.device_pixel_ratio
            ));
            cmd.arg(format!(
                "--force-device-scale-factor={:.2}",
                resolved.geometry.device_pixel_ratio
            ));
            cmd.arg(format!("--numera-webgl-vendor={}", profile.webgl_vendor));
            cmd.arg(format!(
                "--numera-webgl-renderer={}",
                profile.webgl_renderer
            ));
            cmd.arg(format!("--numera-webgpu-vendor={}", profile.webgpu_vendor));
            cmd.arg(format!(
                "--numera-webgpu-architecture={}",
                profile.webgpu_architecture
            ));
            cmd.arg(format!(
                "--numera-webgpu-description={}",
                profile.webgpu_description
            ));
            cmd.arg(format!(
                "--numera-system-ui-font={}",
                profile.system_ui_font
            ));
            cmd.arg(format!(
                "--numera-font-allowlist={}",
                profile.font_allowlist
            ));
            cmd.arg(format!("--numera-speech-voices={}", profile.speech_voices));
            cmd.arg(format!(
                "--numera-webauthn-uvpaa={}",
                usize::from(profile.webauthn_uvpaa)
            ));
            if let Some(p) = resolved.ua_ch_platform.as_deref() {
                cmd.arg(format!("--numera-sec-ch-ua-platform={p}"));
            }
            if resolved.user_agent_mobile {
                cmd.arg("--numera-sec-ch-ua-mobile=1");
            }
            cmd.arg(format!("--numera-line-break-crlf={crlf}"));
            cmd.arg("--no-first-run");
            cmd.arg("--no-default-browser-check");
            cmd.arg("--disable-background-networking");
            cmd.arg("--disable-domain-reliability");
            cmd.arg("--no-pings");
        }
        EngineFamily::Firefox => {
            let safe_preset: String = id
                .as_str()
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .collect();
            if safe_preset.is_empty() {
                return;
            }
            let base = std::env::temp_dir();
            let dir_name = format!("numera-ff-{}-{safe_preset}", std::process::id());
            if dir_name.contains("..") || dir_name.contains('/') || dir_name.contains('\\') {
                return;
            }
            let dir = base.join(&dir_name);
            if dir.parent() != Some(base.as_path()) {
                return;
            }
            let _ = std::fs::create_dir_all(&dir);
            let esc = |s: &str| -> String {
                s.chars()
                    .filter(|c| !matches!(c, '"' | '\\' | '\r' | '\n'))
                    .collect()
            };
            let pointer_cap = match resolved.interaction.pointer {
                core_identity::PointerAccuracy::None => 1,
                core_identity::PointerAccuracy::Coarse => 2,
                core_identity::PointerAccuracy::Fine => 4,
            };
            let hover_cap =
                i32::from(resolved.interaction.hover == core_identity::HoverCapability::Hover);
            let touch_enabled = i32::from(resolved.interaction.max_touch_points > 0);
            let prefs = format!(
                "user_pref(\"numera.identity.screen.width\", {});\n\
                 user_pref(\"numera.identity.screen.height\", {});\n\
                 user_pref(\"numera.identity.screen.availWidth\", {});\n\
                 user_pref(\"numera.identity.screen.availHeight\", {});\n\
                 user_pref(\"numera.identity.screen.dpr\", \"{:.2}\");\n\
                 user_pref(\"numera.identity.screen.orientationType\", \"{}\");\n\
                 user_pref(\"numera.identity.screen.orientationAngle\", {});\n\
                 user_pref(\"numera.identity.maxTouchPoints\", {});\n\
                 user_pref(\"numera.identity.hardwareConcurrency\", {});\n\
                 user_pref(\"numera.identity.webgl.vendor\", \"{}\");\n\
                 user_pref(\"numera.identity.webgl.renderer\", \"{}\");\n\
                 user_pref(\"numera.identity.font.systemUi\", \"{}\");\n\
                 user_pref(\"numera.identity.speech.voices\", \"{}\");\n\
                 user_pref(\"numera.identity.media.pointer\", \"{}\");\n\
                 user_pref(\"numera.identity.media.hover\", \"{}\");\n\
                 user_pref(\"numera.identity.media.colorGamut\", \"{}\");\n\
                 user_pref(\"numera.identity.media.dynamicRange\", \"{}\");\n\
                 user_pref(\"numera.identity.webauthn.uvpaa\", {});\n\
                 user_pref(\"numera.identity.lineBreak.crlf\", {});\n\
                 user_pref(\"general.useragent.override\", \"{}\");\n\
                 user_pref(\"general.platform.override\", \"{}\");\n\
                 user_pref(\"general.oscpu.override\", \"{}\");\n\
                 user_pref(\"dom.w3c_touch_events.enabled\", {});\n\
                 user_pref(\"ui.primaryPointerCapabilities\", {});\n\
                 user_pref(\"ui.allPointerCapabilities\", {});\n\
                 user_pref(\"ui.primaryHoverCapabilities\", {});\n\
                 user_pref(\"ui.allHoverCapabilities\", {});\n\
                 user_pref(\"layout.css.devPixelsPerPx\", \"{:.2}\");\n\
                 user_pref(\"toolkit.telemetry.reportingpolicy.firstRun\", false);\n\
                 user_pref(\"datareporting.healthreport.uploadEnabled\", false);\n\
                 user_pref(\"app.normandy.enabled\", false);\n",
                resolved.geometry.screen_width,
                resolved.geometry.screen_height,
                resolved.geometry.avail_width,
                resolved.geometry.avail_height,
                resolved.geometry.device_pixel_ratio,
                resolved.orientation.screen_orientation_type(),
                resolved.orientation.screen_orientation_angle(),
                resolved.interaction.max_touch_points,
                profile.hardware_concurrency,
                esc(profile.webgl_vendor),
                esc(profile.webgl_renderer),
                esc(profile.system_ui_font),
                esc(profile.speech_voices),
                resolved.interaction.pointer.as_css_keyword(),
                resolved.interaction.hover.as_css_keyword(),
                esc(profile.color_gamut),
                esc(profile.dynamic_range),
                i32::from(profile.webauthn_uvpaa),
                crlf,
                esc(&profile.firefox_ua),
                esc(&resolved.navigator_platform),
                esc(&profile.firefox_oscpu),
                touch_enabled,
                pointer_cap,
                pointer_cap,
                hover_cap,
                hover_cap,
                resolved.geometry.device_pixel_ratio,
            );
            let _ = std::fs::write(dir.join("user.js"), prefs);
            cmd.arg("-profile").arg(&dir);
            if is_desktop {
                // A3 / #27: Start Firefox desktop profiles maximized via xulstore.json.
                let xulstore = r#"{"chrome://browser/content/browser.xhtml":{"main-window":{"sizemode":"maximized"}}}"#;
                let _ = std::fs::write(dir.join("xulstore.json"), xulstore);
            } else {
                cmd.arg("-width")
                    .arg(resolved.geometry.viewport_width.to_string());
                cmd.arg("-height")
                    .arg(resolved.geometry.viewport_height.to_string());
            }
        }
    }
}

fn cached_exe_dir() -> Option<&'static std::path::Path> {
    static EXE_DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    EXE_DIR
        .get_or_init(|| std::env::current_exe().ok()?.parent().map(PathBuf::from))
        .as_deref()
}

pub(crate) fn find_installed_engine_binary(engine: EngineFamily) -> Option<PathBuf> {
    let env_key = match engine {
        EngineFamily::Chromium => "NUMERA_CORE_CHROMIUM_BIN",
        EngineFamily::Firefox => "NUMERA_CORE_FIREFOX_BIN",
    };
    let allowed_names: &[&str] = match (engine, cfg!(windows)) {
        (EngineFamily::Chromium, true) => &["chrome.exe", "numera-chromium.exe"],
        (EngineFamily::Chromium, false) => &["chrome", "numera-chromium"],
        (EngineFamily::Firefox, true) => &["firefox.exe", "numera-firefox.exe"],
        (EngineFamily::Firefox, false) => &["firefox", "numera-firefox"],
    };
    if let Some(raw) = std::env::var_os(env_key) {
        let candidate = PathBuf::from(raw);
        if candidate.is_absolute()
            && let Ok(canon) = candidate.canonicalize()
            && canon.is_file()
            && canon
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| {
                    allowed_names
                        .iter()
                        .any(|allowed| name.eq_ignore_ascii_case(allowed))
                })
        {
            return Some(canon);
        }
    }
    let candidates: &[&str] = match (engine, cfg!(windows)) {
        (EngineFamily::Chromium, true) => &[
            "engines/chromium/chrome.exe",
            "engines/chromium/runtime/chrome.exe",
            "engines/chromium/numera-chromium.exe",
        ],
        (EngineFamily::Chromium, false) => &[
            "engines/chromium/chrome",
            "engines/chromium/runtime/chrome",
            "engines/chromium/numera-chromium",
        ],
        (EngineFamily::Firefox, true) => &[
            "engines/firefox/firefox.exe",
            "engines/firefox/firefox/firefox.exe",
            "engines/firefox/runtime/firefox.exe",
            "engines/firefox/numera-firefox.exe",
        ],
        (EngineFamily::Firefox, false) => &[
            "engines/firefox/firefox",
            "engines/firefox/firefox/firefox",
            "engines/firefox/runtime/firefox",
            "engines/firefox/numera-firefox",
        ],
    };
    if let Some(exe_dir) = cached_exe_dir()
        && let Some(found) = candidates
            .iter()
            .map(|rel| exe_dir.join(rel))
            .find(|path| path.is_file())
    {
        return Some(found);
    }
    let shared_dir = crate::prefs::app_data_dir();
    candidates
        .iter()
        .map(|rel| shared_dir.join(rel))
        .find(|path| path.is_file())
}

pub(crate) fn profile_row(profile_id: ProfileId, engine_family: EngineFamily) -> ProfileRow {
    ProfileRow {
        display_name: profile_id.to_string(),
        profile_id,
        engine_family,
        device_preset_id: String::new(),
        data_dir: PathBuf::new(),
        website_appearance: core_domain::WebsiteAppearance::FollowProfileDefault,
        identity_seed_commitment: String::new(),
        active_session: false,
    }
}

pub(crate) fn is_active_session(lifecycle: SessionLifecycle) -> bool {
    matches!(
        lifecycle,
        SessionLifecycle::Admitted | SessionLifecycle::Starting | SessionLifecycle::Running
    )
}

pub(crate) fn profile_activity_from_response(
    profile_id: &ProfileId,
    value: serde_json::Value,
) -> Result<bool, CoreError> {
    let invalid = || {
        error(
            ErrorCode::ProtocolMismatch,
            "The daemon returned an invalid profile session list.",
        )
    };
    let sessions: Vec<SessionView> = serde_json::from_value(value).map_err(|_| invalid())?;
    let mut seen = std::collections::BTreeSet::new();
    let mut active = false;
    for session in sessions {
        if &session.profile_id != profile_id || !seen.insert(session.session_id) {
            return Err(invalid());
        }
        if matches!(
            session.lifecycle,
            SessionLifecycle::Stopping | SessionLifecycle::RecoveryRequired
        ) {
            return Err(error(
                ErrorCode::RecoveryRequired,
                "The profile's current session state is uncertain.",
            ));
        }
        if is_active_session(session.lifecycle) {
            if active {
                return Err(error(
                    ErrorCode::OwnershipConflict,
                    "More than one active session is bound to that profile.",
                ));
            }
            active = true;
        }
    }
    Ok(active)
}

pub(crate) fn default_snapshot(
    profile: &ProfileId,
    engine: EngineFamily,
) -> Result<LaunchSnapshot, CoreError> {
    let material = profile.as_str().replace('-', "");
    serde_json::from_value(serde_json::json!({
        "profile_id": profile, "launch_id": RequestId::new_v4(), "idempotency_key": RequestId::new_v4(), "authority_ref": "local",
        "engine": engine, "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": {"schema_revision": 1, "seed": material.repeat(2), "strict": false}, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.1.0", "mode": "system"}, "website_appearance": "follow_profile_default",
        "resource_grant": profile, "network_policy": "direct", "lifetime_policy": "retain_until_explicit_stop"
    })).map_err(|_| error(ErrorCode::InvalidConfiguration, "Cannot construct launch settings for this profile."))
}

pub(crate) fn unavailable(message: &str) -> CoreError {
    error(ErrorCode::UnsupportedCapability, message)
}

pub(crate) fn run_worker<F>(job: F) -> Result<serde_json::Value, CoreError>
where
    F: FnOnce() -> Result<serde_json::Value, Box<CoreError>> + Send + 'static,
{
    let worker = std::thread::Builder::new().spawn(job).map_err(|_| {
        error(
            ErrorCode::InsufficientResources,
            "Cannot start the daemon IPC worker thread.",
        )
    })?;
    worker
        .join()
        .map_err(|_| {
            error(
                ErrorCode::RecoveryRequired,
                "The daemon IPC worker thread terminated unexpectedly.",
            )
        })?
        .map_err(|err| *err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_profile_activity_refuses_ambiguous_or_malformed_session_lists() -> Result<(), CoreError> {
        let id = ProfileId::new_v4();
        let row = |profile_id: &ProfileId, lifecycle| SessionView {
            session_id: core_domain::SessionId::new_v4(),
            profile_id: profile_id.clone(),
            lifecycle,
            package_digest: core_domain::PackageDigest::from_bytes(b"synthetic fixture"),
        };
        let response = |sessions: Vec<SessionView>| serde_json::json!(sessions);
        for lifecycle in [
            SessionLifecycle::Admitted,
            SessionLifecycle::Starting,
            SessionLifecycle::Running,
        ] {
            let observed = profile_activity_from_response(
                &id,
                response(vec![
                    row(&id, lifecycle),
                    row(&id, SessionLifecycle::Stopped),
                ]),
            )?;
            assert!(observed);
        }
        assert!(!profile_activity_from_response(&id, response(Vec::new()))?);
        let observed = profile_activity_from_response(
            &id,
            response(vec![
                row(&id, SessionLifecycle::Stopped),
                row(&id, SessionLifecycle::Failed),
            ]),
        )?;
        assert!(!observed);
        let active = row(&id, SessionLifecycle::Running);
        for malformed in [
            serde_json::json!({"sessions": []}),
            response(vec![row(&ProfileId::new_v4(), SessionLifecycle::Stopped)]),
            response(vec![active.clone(), active.clone()]),
            response(vec![active.clone(), row(&id, SessionLifecycle::Running)]),
            response(vec![row(&id, SessionLifecycle::Stopping)]),
            response(vec![row(&id, SessionLifecycle::RecoveryRequired)]),
        ] {
            assert!(profile_activity_from_response(&id, malformed).is_err());
        }
        Ok(())
    }

    #[test]
    fn helpers_build_profile_row_snapshots_and_unavailable_errors() -> Result<(), CoreError> {
        let id = ProfileId::new_v4();
        let row = profile_row(id.clone(), EngineFamily::Firefox);
        assert_eq!(row.profile_id, id);
        assert_eq!(row.engine_family, EngineFamily::Firefox);
        assert!(!row.active_session);

        let chromium_snap = default_snapshot(&id, EngineFamily::Chromium)?;
        assert_eq!(chromium_snap.engine, EngineFamily::Chromium);
        let firefox_snap = default_snapshot(&id, EngineFamily::Firefox)?;
        assert_eq!(firefox_snap.engine, EngineFamily::Firefox);

        let err = unavailable("not ready");
        assert_eq!(err.code, ErrorCode::UnsupportedCapability);
        assert_eq!(err.message, "not ready");

        let _ = find_installed_engine_binary(EngineFamily::Chromium);
        let _ = find_installed_engine_binary(EngineFamily::Firefox);
        Ok(())
    }

    #[test]
    fn run_worker_returns_ok_error_and_catches_panic() -> Result<(), CoreError> {
        let ok = run_worker(|| Ok(serde_json::json!({ "ok": true })))?;
        assert_eq!(ok, serde_json::json!({ "ok": true }));

        assert_eq!(
            run_worker(|| Err(Box::new(unavailable("boom"))))
                .err()
                .map(|err| err.code),
            Some(ErrorCode::UnsupportedCapability)
        );

        assert_eq!(
            run_worker(|| std::panic::resume_unwind(Box::new("worker panic")))
                .err()
                .map(|err| err.code),
            Some(ErrorCode::RecoveryRequired)
        );
        Ok(())
    }

    #[test]
    fn apply_device_preset_args_emits_chromium_and_firefox_switches() {
        let cases = [
            (
                crate::state::OsFamilyFilter::Windows,
                "desktop-windows-1080p",
                false,
                "--numera-line-break-crlf=1",
            ),
            (
                crate::state::OsFamilyFilter::Linux,
                "desktop-linux-1080p",
                false,
                "--numera-line-break-crlf=0",
            ),
            (
                crate::state::OsFamilyFilter::Macos,
                "desktop-macos-1440p",
                false,
                "--numera-line-break-crlf=0",
            ),
            (
                crate::state::OsFamilyFilter::Android,
                "android-pixel-9",
                true,
                "--numera-sec-ch-ua-mobile=1",
            ),
            (
                crate::state::OsFamilyFilter::Ios,
                "iphone-16-pro-sim",
                true,
                "--numera-sec-ch-ua-mobile=1",
            ),
        ];
        for (os, preset_id, portrait, expected_flag) in cases {
            let state = crate::state::DeviceSimState {
                os_family: os,
                preset_id: preset_id.into(),
                portrait,
            };
            let mut cr = std::process::Command::new("chrome");
            apply_device_preset_args(&mut cr, EngineFamily::Chromium, &state);
            let cr_args: Vec<String> = cr
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert!(
                cr_args.iter().any(|a| a == expected_flag),
                "missing {expected_flag} in {cr_args:?}"
            );
            assert!(
                cr_args
                    .iter()
                    .any(|a| a.starts_with("--user-data-dir=") && a.contains("quick-profiles")),
                "missing isolated --user-data-dir in {cr_args:?}"
            );
            assert!(
                cr_args
                    .iter()
                    .any(|a| a == "--disable-background-networking")
            );
            if matches!(
                os,
                crate::state::OsFamilyFilter::Windows
                    | crate::state::OsFamilyFilter::Linux
                    | crate::state::OsFamilyFilter::Macos
            ) {
                assert!(
                    cr_args.iter().any(|a| a == "--start-maximized"),
                    "missing --start-maximized for desktop {os:?} in {cr_args:?}"
                );
            } else {
                assert!(
                    cr_args.iter().any(|a| a.starts_with("--window-size=")),
                    "missing --window-size for mobile {os:?} in {cr_args:?}"
                );
                assert!(
                    cr_args.iter().any(|a| a == "--touch-events=enabled"),
                    "missing --touch-events=enabled for mobile {os:?} in {cr_args:?}"
                );
            }
            if matches!(
                os,
                crate::state::OsFamilyFilter::Macos | crate::state::OsFamilyFilter::Ios
            ) {
                assert!(
                    cr_args
                        .iter()
                        .any(|a| a == "--numera-navigator-vendor=Apple Computer, Inc.")
                );
                assert!(cr_args.iter().any(|a| a == "--numera-webgpu-vendor=apple"));
                assert!(
                    cr_args
                        .iter()
                        .any(|a| a == "--numera-system-ui-font=-apple-system")
                );
            }

            let mut ff = std::process::Command::new("firefox");
            apply_device_preset_args(&mut ff, EngineFamily::Firefox, &state);
            let ff_args: Vec<String> = ff
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let profile_pos = ff_args.iter().position(|a| a == "-profile");
            assert!(profile_pos.is_some());
            if let Some(dir_arg) = profile_pos.and_then(|i| ff_args.get(i + 1)) {
                let base = std::env::temp_dir();
                let dir = PathBuf::from(dir_arg);
                if dir.parent() == Some(base.as_path())
                    && dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("numera-ff-") && !n.contains(".."))
                {
                    let prefs = std::fs::read_to_string(dir.join("user.js")).unwrap_or_default();
                    assert!(prefs.contains("numera.identity.lineBreak.crlf"));
                    if matches!(
                        os,
                        crate::state::OsFamilyFilter::Windows
                            | crate::state::OsFamilyFilter::Linux
                            | crate::state::OsFamilyFilter::Macos
                    ) {
                        let xul =
                            std::fs::read_to_string(dir.join("xulstore.json")).unwrap_or_default();
                        assert!(
                            xul.contains(r#""sizemode":"maximized""#),
                            "missing maximized xulstore for desktop {os:?}"
                        );
                    }
                    let _ = std::fs::remove_dir_all(&dir);
                }
            }
        }

        // Invalid preset ID is ignored without emitting flags.
        let bad = crate::state::DeviceSimState {
            os_family: crate::state::OsFamilyFilter::Windows,
            preset_id: "../escape".into(),
            portrait: false,
        };
        let mut cr_bad = std::process::Command::new("chrome");
        apply_device_preset_args(&mut cr_bad, EngineFamily::Chromium, &bad);
        assert_eq!(cr_bad.get_args().count(), 0);
    }
}
