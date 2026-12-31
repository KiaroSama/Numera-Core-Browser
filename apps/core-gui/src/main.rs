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
    theme::ResolvedChromeMode,
};
use tauri::Manager;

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
    let prefs_file = if audit_mode {
        None
    } else {
        Some(prefs_path())
    };
    let mut app_state = match LauncherApp::new(Vec::new(), host_dark) {
        Ok(app) => app,
        Err(err) => {
            eprintln!("Startup error: {}", err.message);
            return;
        }
    };
    if let Some(path) = prefs_file.as_ref() {
        let saved = load_prefs_from(path);
        app_state.apply_preferences(&saved);
    }
    if audit_mode {
        app_state.enable_audit_mode();
        let _ = app_state.sync_theme(ChromeThemeMode::System);
    }

    let initial_theme_str = match app_state.palette().resolved_mode {
        ResolvedChromeMode::Dark => "dark",
        ResolvedChromeMode::Light => "light",
    };
    let initial_bg = if initial_theme_str == "dark" {
        tauri::window::Color(22, 23, 34, 255)
    } else {
        tauri::window::Color(244, 245, 249, 255)
    };
    let initial_tauri_theme = if initial_theme_str == "dark" {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    };

    let actions = CoreClientActions::from_cli_or_env(endpoint.clone(), token.clone())
        .with_local_fallback(true);
    let shared = DesktopState {
        app: Mutex::new(app_state),
        actions: Mutex::new(actions),
        prefs_file,
        audit_mode,
        revealed: Arc::new(AtomicBool::new(false)),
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
                        if let Ok(mut app_guard) = state.app.lock() {
                            app_guard.set_daemon_connected(true);
                        }
                        // Leak daemon handle until process exit so it stays owned for this session.
                        std::mem::forget(daemon);
                    }
                });
            }
            Ok(())
        });

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("Tauri runtime error: {err}");
    }
}
