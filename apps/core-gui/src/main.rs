//! Tauri v2 desktop entrypoint for Numera Core Browser.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::{
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Duration,
};

use core_domain::ChromeThemeMode;
use core_gui::{
    CORE_VERSION, CoreClientActions, LauncherApp,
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
                if iter.peek().is_some_and(|v| !v.starts_with('-'))
                    && let Some(val) = iter.next().filter(|v| !v.trim().is_empty())
                {
                    if arg == "--endpoint" {
                        endpoint = Some(val);
                    } else {
                        token = Some(val);
                    }
                }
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
    let (endpoint, token, audit_mode) = match parse_cli_args(std::env::args().skip(1)) {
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

    let actions = CoreClientActions::from_cli_or_env(endpoint.clone(), token.clone())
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
            // Boot managed daemon off the UI thread so startup stays instant.
            if endpoint.is_none() && token.is_none() {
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
                endpoint: None,
                token: None,
                audit_mode: false,
            }
        );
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
