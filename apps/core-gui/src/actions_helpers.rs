//! Standalone engine lookup, IPC worker runner, and profile/snapshot helpers for core-gui.

use std::path::PathBuf;

use core_contracts::{CoreError, LaunchSnapshot};
use core_domain::{EngineFamily, ErrorCode, ProfileId, RequestId};

use crate::{ProfileRow, state::error};

pub(crate) fn find_installed_engine_binary(engine: EngineFamily) -> Option<PathBuf> {
    let env_key = match engine {
        EngineFamily::Chromium => "NUMERA_CORE_CHROMIUM_BIN",
        EngineFamily::Firefox => "NUMERA_CORE_FIREFOX_BIN",
    };
    if let Some(path) = std::env::var_os(env_key).map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let candidates: &[&str] = match (engine, cfg!(windows)) {
        (EngineFamily::Chromium, true) => &[
            "engines/chromium/chrome.exe",
            "engines/chromium/numera-chromium.exe",
        ],
        (EngineFamily::Chromium, false) => &[
            "engines/chromium/chrome",
            "engines/chromium/numera-chromium",
        ],
        (EngineFamily::Firefox, true) => &[
            "engines/firefox/firefox.exe",
            "engines/firefox/numera-firefox.exe",
        ],
        (EngineFamily::Firefox, false) => {
            &["engines/firefox/firefox", "engines/firefox/numera-firefox"]
        }
    };
    candidates
        .iter()
        .map(|rel| exe_dir.join(rel))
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

pub(crate) fn default_snapshot(
    profile: &ProfileId,
    engine: EngineFamily,
) -> Result<LaunchSnapshot, CoreError> {
    let material = profile.as_str().replace('-', "");
    serde_json::from_value(serde_json::json!({
        "profile_id": profile, "launch_id": RequestId::new_v4(), "idempotency_key": RequestId::new_v4(), "authority_ref": "local",
        "engine": engine, "build_policy": "approved_stable", "device_mode": "desktop", "required_capabilities": [],
        "identity": {"schema_revision": 1, "seed": material.repeat(2), "strict": false}, "startup_urls": [], "extension_refs": [],
        "chrome_theme": {"token_revision": "1.0.0", "mode": "system"}, "website_appearance": "follow_profile_default",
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
}
