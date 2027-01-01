//! Tauri v2 desktop entrypoint for Numera Core Browser.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::{
    ffi::OsString,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Duration,
};

use core_client::{CredentialRef, LocalEndpoint};
use core_domain::ChromeThemeMode;
use core_gui::{
    CORE_VERSION, CoreClientActions, LauncherActions, LauncherApp, LauncherMessage,
    managed_daemon::start_managed_daemon,
    prefs::{detect_host_dark_mode, load_prefs_from, prefs_path},
    tauri_commands::{self, DesktopState, reveal_main_window},
    tauri_dto::snapshot_from,
    theme::ResolvedChromeMode,
};
use tauri::{Emitter, Manager};

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    Run {
        endpoint: Option<String>,
        token: Option<String>,
        audit_mode: bool,
    },
}

fn parse_cli_args<I: IntoIterator<Item = String>>(args: I) -> CliAction {
    let mut endpoint = None;
    let mut token = None;
    let mut audit_mode = false;
    let mut iter = args.into_iter().peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => return CliAction::Help,
            "--version" | "-V" => return CliAction::Version,
            "--audit-cycle" => audit_mode = true,
            "--endpoint" | "--token" => {
                // Preserve explicit missing/blank values: they must not
                // fall back to another daemon or an environment credential.
                let value = if iter.peek().is_some_and(|v| !v.starts_with('-')) {
                    iter.next().unwrap_or_default()
                } else {
                    String::new()
                };
                if arg == "--endpoint" {
                    endpoint = Some(value);
                } else {
                    token = Some(value);
                }
            }
            _ if arg.starts_with("--endpoint=") => {
                endpoint = arg.strip_prefix("--endpoint=").map(str::to_owned);
            }
            _ if arg.starts_with("--token=") => {
                token = arg.strip_prefix("--token=").map(str::to_owned);
            }
            _ => {}
        }
    }
    CliAction::Run {
        endpoint,
        token,
        audit_mode,
    }
}

/// Resolve only absent settings through fallback; explicit malformed values
/// are kept disconnected rather than causing a managed daemon to be started.
#[derive(Debug)]
struct DaemonStartup {
    explicit: bool,
    endpoint: Option<LocalEndpoint>,
    credential: Option<CredentialRef>,
}

fn daemon_startup(
    cli_endpoint: Option<String>,
    cli_token: Option<String>,
    env_endpoint: Option<OsString>,
    env_token: Option<OsString>,
) -> DaemonStartup {
    let explicit = cli_endpoint.is_some()
        || cli_token.is_some()
        || env_endpoint.is_some()
        || env_token.is_some();
    let endpoint = cli_endpoint
        .or_else(|| env_endpoint.map(|value| value.into_string().unwrap_or_default()));
    let token = cli_token.or_else(|| env_token.map(|value| value.into_string().unwrap_or_default()));
    let endpoint = match endpoint {
        None => Some(LocalEndpoint::default_for_user()),
        Some(value) if value.trim().is_empty() => None,
        Some(value) => Some(LocalEndpoint::new(value)),
    };
    DaemonStartup {
        explicit,
        endpoint,
        credential: token.and_then(|value| CredentialRef::new(value).ok()),
    }
}

fn refresh_configured_daemon(app: &mut LauncherApp, actions: &mut impl LauncherActions) {
    // The existing refresh owns profile/session reconciliation and records the
    // error status. Only a successful refresh sets daemon_connected.
    let _ = app.apply_message_with_actions(LauncherMessage::RefreshFromDaemon, actions);
}

fn initial_window_appearance(
    mode: ResolvedChromeMode,
) -> (&'static str, tauri::window::Color, tauri::Theme) {
    match mode {
        ResolvedChromeMode::Dark => (
            "dark",
            tauri::window::Color(22, 23, 34, 255),
            tauri::Theme::Dark,
        ),
        ResolvedChromeMode::Light => (
            "light",
            tauri::window::Color(244, 245, 249, 255),
            tauri::Theme::Light,
        ),
    }
}

fn init_app_state(
    host_dark: bool,
    prefs_file: Option<&std::path::Path>,
    audit_mode: bool,
) -> Result<LauncherApp, core_contracts::CoreError> {
    let mut app_state = LauncherApp::new(Vec::new(), host_dark)?;
    if let Some(path) = prefs_file {
        let saved = load_prefs_from(path);
        app_state.apply_preferences(&saved);
    }
    if audit_mode {
        app_state.enable_audit_mode();
        let _ = app_state.sync_theme(ChromeThemeMode::System);
    }
    Ok(app_state)
}

fn main() {
    let (endpoint, token, audit_mode) = match parse_cli_args(
        std::env::args_os()
            .skip(1)
            .map(|value| value.into_string().unwrap_or_default()),
    ) {
        CliAction::Help => {
            println!(
                "Numera Core Browser {CORE_VERSION}\n\n\
                 Usage: numera-core-gui [--endpoint VALUE] [--token VALUE] [--audit-cycle]"
            );
            return;
        }
        CliAction::Version => {
            println!("{CORE_VERSION}");
            return;
        }
        CliAction::Run {
            endpoint,
            token,
            audit_mode,
        } => (endpoint, token, audit_mode),
    };

    let host_dark = detect_host_dark_mode();
    let prefs_file = if audit_mode { None } else { Some(prefs_path()) };
    let app_state = match init_app_state(host_dark, prefs_file.as_deref(), audit_mode) {
        Ok(app) => app,
        Err(err) => {
            eprintln!("Startup error: {}", err.message);
            return;
        }
    };
    let (initial_theme_str, initial_bg, initial_tauri_theme) =
        initial_window_appearance(app_state.palette().resolved_mode);

    let startup = daemon_startup(
        endpoint,
        token,
        std::env::var_os("NUMERA_CORE_ENDPOINT"),
        std::env::var_os("NUMERA_CORE_AUTH_TOKEN"),
    );
    let external_daemon = startup.explicit;
    let actions = CoreClientActions::new(startup.endpoint, startup.credential)
        .with_local_fallback(true);
    let shared = DesktopState {
        app: Mutex::new(app_state),
        actions: Mutex::new(actions),
        prefs_file,
        audit_mode,
        revealed: Arc::new(AtomicBool::new(false)),
        daemon: Mutex::new(None),
    };

    let init_script = format!("window.__NUMERA_INITIAL_THEME__ = '{initial_theme_str}';");
    let builder = tauri::Builder::default()
        .manage(shared)
        .invoke_handler(tauri_commands::build_invoke_handler())
        .setup(move |app| {
            let handle = app.handle().clone();
            if let Some(win) = handle.get_webview_window("main") {
                let _ = win.set_theme(Some(initial_tauri_theme));
                let _ = win.set_background_color(Some(initial_bg));
                let _ = win.eval(&init_script);
            }
            // Fallback reveal timer guarantees the window never stays hidden.
            let reveal_handle = handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                reveal_main_window(&reveal_handle);
            });
            // A caller-provided daemon is never replaced with an owned managed
            // process. Reuse the normal authenticated refresh on a worker; its
            // app/actions locks can delay snapshot IPC until the requests finish.
            if external_daemon {
                let daemon_handle = handle.clone();
                std::thread::spawn(move || {
                    if let Some(state) = daemon_handle.try_state::<DesktopState>()
                        && let Ok(mut app_guard) = state.app.lock()
                        && let Ok(mut actions_guard) = state.actions.lock()
                    {
                        refresh_configured_daemon(&mut app_guard, &mut *actions_guard);
                        let snap = snapshot_from(&app_guard);
                        drop(actions_guard);
                        drop(app_guard);
                        let _ = daemon_handle.emit("numera-state", snap);
                    }
                });
            } else {
                // Keep the existing managed daemon startup and ownership path.
                let daemon_handle = handle.clone();
                std::thread::spawn(move || {
                    if let Some(daemon) = start_managed_daemon()
                        && let Some(state) = daemon_handle.try_state::<DesktopState>()
                    {
                        if let Ok(mut act) = state.actions.lock() {
                            act.attach_managed_daemon(
                                daemon.endpoint.clone(),
                                daemon.token.clone(),
                            );
                        }
                        let snap = if let Ok(mut app_guard) = state.app.lock() {
                            app_guard.set_daemon_connected(true);
                            Some(snapshot_from(&app_guard))
                        } else {
                            None
                        };
                        if let Ok(mut slot) = state.daemon.lock() {
                            *slot = Some(daemon);
                        }
                        if let Some(snap) = snap {
                            let _ = daemon_handle.emit("numera-state", snap);
                        }
                    }
                });
            }
            Ok(())
        });

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            app.run(|app_handle, event| {
                if let tauri::RunEvent::Exit = event
                    && let Some(state) = app_handle.try_state::<DesktopState>()
                    && let Ok(mut guard) = state.daemon.lock()
                {
                    *guard = None;
                }
            });
        }
        Err(err) => {
            eprintln!("Tauri runtime error: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn cli_args_parse_flags_and_defaults() {
        let help = parse_cli_args(["--help".into()]);
        assert_eq!(help, CliAction::Help);
        assert_eq!(parse_cli_args(["-h".into()]), CliAction::Help);
        assert_eq!(parse_cli_args(["--version".into()]), CliAction::Version);
        assert_eq!(parse_cli_args(["-V".into()]), CliAction::Version);
        let run = parse_cli_args([
            "--endpoint".into(),
            "pipe-a".into(),
            "--token".into(),
            "tok-b".into(),
            "--audit-cycle".into(),
        ]);
        assert_eq!(
            run,
            CliAction::Run {
                endpoint: Some("pipe-a".into()),
                token: Some("tok-b".into()),
                audit_mode: true,
            }
        );
        let empty = parse_cli_args(["--endpoint".into(), " ".into(), "--ignored".into()]);
        assert_eq!(
            empty,
            CliAction::Run {
                endpoint: Some(" ".into()),
                token: None,
                audit_mode: false,
            }
        );
    }

    #[test]
    fn explicit_daemon_settings_prevent_managed_fallback() {
        let managed = daemon_startup(None, None, None, None);
        assert!(!managed.explicit);
        let env_pair = daemon_startup(
            None,
            None,
            Some(OsString::from("configured-endpoint")),
            Some(OsString::from("configured-token")),
        );
        assert!(env_pair.explicit);
        assert_eq!(
            env_pair.endpoint.as_ref().map(LocalEndpoint::as_str),
            Some("configured-endpoint")
        );
        assert!(env_pair.credential.is_some());
        let mixed = daemon_startup(
            Some("cli-endpoint".into()),
            None,
            Some(OsString::from("env-endpoint")),
            Some(OsString::from("env-token")),
        );
        assert!(mixed.explicit);
        assert_eq!(
            mixed.endpoint.as_ref().map(LocalEndpoint::as_str),
            Some("cli-endpoint")
        );
        assert!(mixed.credential.is_some());
        let token_only = daemon_startup(None, Some("token".into()), None, None);
        assert!(token_only.explicit);
        assert_eq!(token_only.endpoint, Some(LocalEndpoint::default_for_user()));
        assert!(token_only.credential.is_some());
        for startup in [
            daemon_startup(Some("endpoint".into()), None, None, None),
            daemon_startup(None, None, Some(OsString::from("endpoint")), None),
            daemon_startup(
                None,
                Some(" ".into()),
                None,
                Some(OsString::from("env-token")),
            ),
            daemon_startup(None, None, None, Some(OsString::from(""))),
        ] {
            assert!(startup.explicit);
            assert!(startup.credential.is_none());
        }
        let blank_endpoint = daemon_startup(
            Some(String::new()),
            Some("token".into()),
            Some(OsString::from("environment-endpoint")),
            None,
        );
        assert!(blank_endpoint.explicit);
        assert!(blank_endpoint.endpoint.is_none());
        let blank_env = daemon_startup(
            None,
            Some("token".into()),
            Some(OsString::from("")),
            None,
        );
        assert!(blank_env.explicit);
        assert!(blank_env.endpoint.is_none());
        assert_eq!(
            parse_cli_args(["--endpoint".into(), "--token=".into()]),
            CliAction::Run {
                endpoint: Some(String::new()),
                token: Some(String::new()),
                audit_mode: false,
            }
        );
    }

    #[test]
    fn configured_startup_records_refresh_result_without_managed_process() -> TestResult {
        use core_contracts::{CacheInspectionReport, CachePurgeReport, CachePurgeRequest, CoreError};
        use core_domain::{EngineFamily, ProfileId, WebsiteAppearance};
        use core_gui::ProfileRow;
        use core_updater::UpdateComponent;
        use std::path::{Path, PathBuf};

        #[derive(Debug)]
        struct MockRefresh {
            row: ProfileRow,
            calls: usize,
        }
        impl LauncherActions for MockRefresh {
            fn refresh_profiles(&mut self) -> Result<Vec<ProfileRow>, CoreError> {
                self.calls += 1;
                Ok(vec![self.row.clone()])
            }
            fn launch_profile(&mut self, _: &ProfileId) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn stop_profile(&mut self, _: &ProfileId) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn check_updates(&mut self, _: UpdateComponent) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn apply_update(&mut self, _: UpdateComponent) -> Result<String, CoreError> {
                Ok(String::new())
            }
            fn set_auto_stable(&mut self, _: UpdateComponent, _: bool) -> Result<(), CoreError> {
                Ok(())
            }
            fn export_diagnostics(&mut self, _: &Path) -> Result<PathBuf, CoreError> {
                Ok(PathBuf::new())
            }
            fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
                CoreClientActions::new(None, None).inspect_cache()
            }
            fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
                CoreClientActions::new(None, None).purge_cache(req)
            }
        }
        let mut good = init_app_state(false, None, false)?;
        let row = ProfileRow {
            profile_id: ProfileId::new_v4(),
            display_name: "Synthetic profile".into(),
            engine_family: EngineFamily::Firefox,
            device_preset_id: "desktop-default".into(),
            data_dir: PathBuf::new(),
            website_appearance: WebsiteAppearance::FollowProfileDefault,
            identity_seed_commitment: String::new(),
            active_session: false,
        };
        let mut mock = MockRefresh { row: row.clone(), calls: 0 };
        assert!(!good.daemon_connected());
        assert!(good.profiles().is_empty());
        refresh_configured_daemon(&mut good, &mut mock);
        assert_eq!(mock.calls, 1);
        assert!(good.daemon_connected());
        assert_eq!(good.profiles(), &[row]);
        assert_eq!(good.last_status(), "Synchronized with daemon.");

        let mut bad = init_app_state(false, None, false)?;
        let mut incomplete = CoreClientActions::new(None, None);
        refresh_configured_daemon(&mut bad, &mut incomplete);
        assert!(!bad.daemon_connected());
        assert!(bad.profiles().is_empty());
        assert!(bad.last_status().contains("endpoint and token"));
        Ok(())
    }

    #[test]
    fn window_appearance_and_state_init_work() -> TestResult {
        let (name_d, _, theme_d) = initial_window_appearance(ResolvedChromeMode::Dark);
        assert_eq!((name_d, theme_d), ("dark", tauri::Theme::Dark));
        let (name_l, _, theme_l) = initial_window_appearance(ResolvedChromeMode::Light);
        assert_eq!((name_l, theme_l), ("light", tauri::Theme::Light));

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("ui-prefs.json");
        let prefs = core_gui::prefs::UiPreferences {
            font_scale_pct: 115,
            theme_mode: ChromeThemeMode::Light,
            ..core_gui::prefs::UiPreferences::default()
        };
        core_gui::prefs::save_prefs_to(&path, &prefs)?;

        let app = init_app_state(true, Some(&path), false)?;
        assert_eq!(app.font_scale_pct(), 115);
        assert_eq!(app.chrome_theme().mode, ChromeThemeMode::Light);
        assert!(!app.audit_mode());

        let audit = init_app_state(false, None, true)?;
        assert!(audit.audit_mode());
        assert_eq!(audit.chrome_theme().mode, ChromeThemeMode::System);
        Ok(())
    }
}
