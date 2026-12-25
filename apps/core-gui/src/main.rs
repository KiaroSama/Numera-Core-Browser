#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use core_gui::{
    CORE_VERSION, CoreClientActions, LauncherApp, LauncherMessage, WINDOW_ICON_PNG,
    decode_window_icon_rgba, host_theme_message,
};
use iced::{Size, Task, window};
use std::path::PathBuf;

struct GuiRuntime {
    app: LauncherApp,
    actions: CoreClientActions,
    diagnostics_dir: PathBuf,
}

fn load_window_icon() -> Option<window::Icon> {
    let (rgba, width, height) = decode_window_icon_rgba(WINDOW_ICON_PNG)?;
    window::icon::from_rgba(rgba, width, height).ok()
}

fn main() {
    let mut endpoint = None;
    let mut token = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!(
                    "Numera Core Browser {CORE_VERSION}\n\n\
                     Usage: numera-core-gui [--endpoint VALUE] [--token VALUE]\n\
                     Prefer NUMERA_CORE_AUTH_TOKEN over passing a token on the command line.\n\n\
                     Keyboard: Tab / Shift+Tab move focus, Enter / Space activate, F5 refresh."
                );
                return;
            }
            "--version" | "-V" => {
                println!("numera-core-gui {CORE_VERSION}");
                return;
            }
            "--endpoint" | "--token" => {
                if args.peek().is_some_and(|value| !value.starts_with('-'))
                    && let Some(value) = args.next().filter(|value| !value.trim().is_empty())
                {
                    if arg == "--endpoint" {
                        endpoint = Some(value);
                    } else {
                        token = Some(value);
                    }
                }
            }
            _ => {}
        }
    }

    let app = match LauncherApp::new(Vec::new(), true) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Cannot start Numera Core Browser: {error}");
            std::process::exit(1);
        }
    };
    let boot = move || {
        let mut state = GuiRuntime {
            app: app.clone(),
            actions: CoreClientActions::from_cli_or_env(endpoint.clone(), token.clone()),
            diagnostics_dir: diagnostics_dir(),
        };
        let connected = state.actions.is_connected();
        state.app.set_daemon_connected(connected);
        if connected {
            let _ = state
                .app
                .apply_message_with_actions(LauncherMessage::RefreshFromDaemon, &mut state.actions);
        }
        (state, iced::system::theme().map(host_theme_message))
    };
    let window_settings = window::Settings {
        icon: load_window_icon(),
        size: Size::new(1160.0, 840.0),
        min_size: Some(Size::new(960.0, 660.0)),
        ..Default::default()
    };
    let mut app_builder = iced::application(boot, update, view)
        .title("Numera Core Browser")
        .window(window_settings)
        .default_font(core_gui::fonts::FONT_UI)
        .theme(|state: &GuiRuntime| state.app.theme())
        .subscription(|state: &GuiRuntime| state.app.subscription());
    for font_bytes in core_gui::fonts::ALL_FONT_BYTES {
        app_builder = app_builder.font(*font_bytes);
    }
    if let Err(error) = app_builder.run() {
        eprintln!("Cannot start Numera Core Browser: {error}");
        std::process::exit(1);
    }
}

fn view(state: &GuiRuntime) -> iced::Element<'_, LauncherMessage> {
    state.app.view()
}

fn update(state: &mut GuiRuntime, message: LauncherMessage) -> Task<LauncherMessage> {
    if matches!(&message, LauncherMessage::ExportDiagnostics) {
        state
            .actions
            .set_diagnostics_dir(state.diagnostics_dir.clone());
    }
    let clipboard_payload = match &message {
        LauncherMessage::CopyWalletAddress { address, .. } => Some(address.clone()),
        _ => None,
    };
    let outcome = state
        .app
        .apply_message_with_actions(message, &mut state.actions);
    if outcome.is_ok()
        && let Some(address) = clipboard_payload
    {
        return iced::clipboard::write(address);
    }
    Task::none()
}

fn diagnostics_dir() -> PathBuf {
    fn absolute_env(name: &str) -> Option<PathBuf> {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }
    let app = if cfg!(windows) {
        absolute_env("LOCALAPPDATA").map(|path| path.join("NumeraCoreBrowser"))
    } else {
        absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|home| home.join(".local/share")))
            .map(|path| path.join("numera-core-browser"))
    };
    app.unwrap_or_else(|| std::env::temp_dir().join("numera-core-browser"))
        .join("diagnostics")
}
