#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use core_domain::ChromeThemeMode;
use core_gui::{
    CORE_VERSION, CoreClientActions, LauncherApp, LauncherMessage, OsFamilyFilter, UiView,
    WINDOW_ICON_PNG, decode_window_icon_rgba, host_theme_message,
    managed_daemon::{ManagedDaemon, start_managed_daemon},
    prefs::{app_data_dir, load_prefs_from, prefs_path, save_prefs_to},
};
use iced::{Size, Task, window};
use std::path::PathBuf;

struct GuiRuntime {
    app: LauncherApp,
    actions: CoreClientActions,
    diagnostics_dir: PathBuf,
    prefs_file: PathBuf,
    window_id: Option<window::Id>,
    _managed_daemon: Option<ManagedDaemon>,
}

fn load_window_icon() -> Option<window::Icon> {
    let (rgba, width, height) = decode_window_icon_rgba(WINDOW_ICON_PNG)?;
    window::icon::from_rgba(rgba, width, height).ok()
}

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
                if iter.peek().is_some_and(|value| !value.starts_with('-'))
                    && let Some(value) = iter.next().filter(|value| !value.trim().is_empty())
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
                 Usage: numera-core-gui [--endpoint VALUE] [--token VALUE]\n\
                 Prefer NUMERA_CORE_AUTH_TOKEN over passing a token on the command line.\n\n\
                 Keyboard: Tab / Shift+Tab move focus, Enter / Space activate, F5 refresh, Ctrl+=/-/0 text size."
            );
            return;
        }
        CliAction::Version => {
            println!("numera-core-gui {CORE_VERSION}");
            return;
        }
        CliAction::Run {
            endpoint,
            token,
            audit_mode,
        } => (endpoint, token, audit_mode),
    };

    let mut app = match LauncherApp::new(Vec::new(), true) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Cannot start Numera Core Browser: {error}");
            std::process::exit(1);
        }
    };
    let saved_prefs = load_prefs_from(&prefs_path());
    app.apply_preferences(&saved_prefs);
    if audit_mode {
        app.enable_audit_mode();
    }

    let boot = move || {
        let has_explicit = endpoint.is_some()
            || token.is_some()
            || std::env::var_os("NUMERA_CORE_AUTH_TOKEN").is_some();
        let managed = if !has_explicit {
            start_managed_daemon()
        } else {
            None
        };
        let (ep_opt, tok_opt) = if let Some(ref daemon) = managed {
            (
                Some(daemon.endpoint.as_str().to_owned()),
                Some(daemon.token.clone()),
            )
        } else {
            (endpoint.clone(), token.clone())
        };
        let mut actions =
            CoreClientActions::from_cli_or_env(ep_opt, tok_opt).with_local_fallback(true);
        let diag_dir = app_data_dir().join("diagnostics");
        actions.set_diagnostics_dir(diag_dir.clone());
        let mut state = GuiRuntime {
            app: app.clone(),
            actions,
            diagnostics_dir: diag_dir,
            prefs_file: prefs_path(),
            window_id: None,
            _managed_daemon: managed,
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

    // Start hidden and pre-maximize before reveal so Windows never flashes a small centered box.
    let window_settings = window::Settings {
        icon: load_window_icon(),
        size: Size::new(1280.0, 840.0),
        min_size: Some(Size::new(960.0, 660.0)),
        position: window::Position::Specific(iced::Point::ORIGIN),
        maximized: true,
        visible: false,
        decorations: false,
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
    match message {
        LauncherMessage::WindowOpened(id) => {
            state.window_id = Some(id);
            window::monitor_size(id).map(move |size| {
                let dims = size.map(|s| (s.width.max(1.0) as u32, s.height.max(1.0) as u32));
                LauncherMessage::StartupMonitorReady(id, dims)
            })
        }
        LauncherMessage::StartupMonitorReady(id, mon_size) => {
            state.window_id = Some(id);
            state.app.set_maximized(true);
            state.app.start_entrance_reveal();
            let target_size = mon_size.map_or_else(
                || Size::new(1280.0, 840.0),
                |(w, h)| Size::new(w as f32, h as f32),
            );
            // Chain sequentially while hidden so WS_MAXIMIZE is applied before the window becomes visible.
            window::move_to(id, iced::Point::ORIGIN)
                .chain(window::resize(id, target_size))
                .chain(window::maximize(id, true))
                .chain(window::set_mode(id, window::Mode::Windowed))
        }
        LauncherMessage::WindowResized(id) => {
            state.window_id = Some(id);
            window::is_maximized(id).map(LauncherMessage::WindowMaximizedChanged)
        }
        LauncherMessage::DragWindow => {
            if let Some(id) = state.window_id {
                return window::drag(id);
            }
            Task::none()
        }
        LauncherMessage::MinimizeWindow => {
            if let Some(id) = state.window_id {
                return window::minimize(id, true);
            }
            Task::none()
        }
        LauncherMessage::ToggleMaximize => {
            if let Some(id) = state.window_id {
                let next = !state.app.is_maximized();
                state.app.set_maximized(next);
                return window::maximize(id, next);
            }
            Task::none()
        }
        LauncherMessage::CloseWindow => {
            if let Some(id) = state.window_id {
                return window::close(id);
            }
            iced::exit()
        }
        LauncherMessage::SetChromeThemeMode(mode) => {
            if let Some(id) = state.window_id
                && let Ok(next_pal) = core_gui::load_palette(mode, state.app.host_prefers_dark())
                && next_pal.resolved_mode != state.app.palette().resolved_mode
            {
                let seq = state.app.next_sweep_id();
                let target_mode = mode;
                return window::screenshot(id).map(move |shot| {
                    LauncherMessage::ThemeSweepReady(
                        target_mode,
                        seq,
                        shot.size.width,
                        shot.size.height,
                        std::sync::Arc::from(shot.rgba.as_ref()),
                    )
                });
            }
            let _ = state.app.apply_message_with_actions(
                LauncherMessage::SetChromeThemeMode(mode),
                &mut state.actions,
            );
            let _ = save_prefs_to(&state.prefs_file, &state.app.export_preferences());
            Task::none()
        }
        LauncherMessage::ThemeSweepReady(mode, seq, w, h, rgba) => {
            let _ = state.app.apply_message_with_actions(
                LauncherMessage::ThemeSweepReady(mode, seq, w, h, rgba),
                &mut state.actions,
            );
            let _ = save_prefs_to(&state.prefs_file, &state.app.export_preferences());
            Task::none()
        }
        LauncherMessage::AuditTick => {
            let step = state.app.next_audit_step();
            let views = UiView::ALL;
            let os_all = OsFamilyFilter::ALL;
            let msg = match step % 12 {
                0 => LauncherMessage::SelectView(UiView::Runtime),
                1 => LauncherMessage::SelectOsFamily(os_all[(step as usize / 12) % os_all.len()]),
                2 => LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Light),
                3 => LauncherMessage::SelectView(UiView::Updates),
                4 => LauncherMessage::ToggleAutoStable(core_updater::UpdateComponent::Firefox),
                5 => LauncherMessage::InspectCache,
                6 => LauncherMessage::SelectView(UiView::Diagnostics),
                7 => LauncherMessage::SetFontScale(115),
                8 => LauncherMessage::SelectView(UiView::Donate),
                9 => LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Dark),
                10 => LauncherMessage::SetFontScale(100),
                _ => LauncherMessage::SelectView(views[(step as usize) % views.len()]),
            };
            update(state, msg)
        }
        other => {
            let persist = matches!(
                &other,
                LauncherMessage::SetFontScale(_)
                    | LauncherMessage::IncreaseFontScale
                    | LauncherMessage::DecreaseFontScale
                    | LauncherMessage::ResetFontScale
                    | LauncherMessage::ToggleSidebar
                    | LauncherMessage::ToggleAutoStable(_)
            );
            if matches!(&other, LauncherMessage::ExportDiagnostics) {
                state
                    .actions
                    .set_diagnostics_dir(state.diagnostics_dir.clone());
            }
            let clipboard_payload = match &other {
                LauncherMessage::CopyWalletAddress { address, .. } => Some(address.clone()),
                _ => None,
            };
            let outcome = state
                .app
                .apply_message_with_actions(other, &mut state.actions);
            if persist {
                let _ = save_prefs_to(&state.prefs_file, &state.app.export_preferences());
            }
            if outcome.is_ok()
                && let Some(address) = clipboard_payload
            {
                return iced::clipboard::write(address);
            }
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_args_and_window_icon_parse_cleanly() {
        assert_eq!(parse_cli_args(["--help".to_owned()]), CliAction::Help);
        assert_eq!(parse_cli_args(["-V".to_owned()]), CliAction::Version);
        assert_eq!(
            parse_cli_args([
                "--endpoint".to_owned(),
                "pipe://a".to_owned(),
                "--token".to_owned(),
                "abc".to_owned(),
                "--audit-cycle".to_owned(),
            ]),
            CliAction::Run {
                endpoint: Some("pipe://a".to_owned()),
                token: Some("abc".to_owned()),
                audit_mode: true,
            }
        );
        assert_eq!(
            parse_cli_args(["--endpoint".to_owned(), "--audit-cycle".to_owned()]),
            CliAction::Run {
                endpoint: None,
                token: None,
                audit_mode: true,
            }
        );
        assert!(load_window_icon().is_some());

        let app = LauncherApp::new(Vec::new(), true);
        assert!(app.is_ok());
        if let Ok(app) = app {
            let tmp_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../build-work/gui-main-test");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let mut rt = GuiRuntime {
                app,
                actions: CoreClientActions::new(None, None).with_local_fallback(true),
                diagnostics_dir: tmp_dir.clone(),
                prefs_file: tmp_dir.join("ui-prefs.json"),
                window_id: None,
                _managed_daemon: None,
            };
            let _ = view(&rt);
            let _ = update(&mut rt, LauncherMessage::DragWindow);
            let _ = update(&mut rt, LauncherMessage::MinimizeWindow);
            let _ = update(&mut rt, LauncherMessage::ToggleMaximize);
            let _ = update(&mut rt, LauncherMessage::CloseWindow);
            let _ = update(
                &mut rt,
                LauncherMessage::SetChromeThemeMode(ChromeThemeMode::Light),
            );
            let _ = update(
                &mut rt,
                LauncherMessage::ThemeSweepReady(
                    ChromeThemeMode::Dark,
                    1,
                    1,
                    1,
                    std::sync::Arc::from([0u8, 0, 0, 255].as_slice()),
                ),
            );
            for _ in 0..12 {
                let _ = update(&mut rt, LauncherMessage::AuditTick);
            }
            let _ = update(
                &mut rt,
                LauncherMessage::CopyWalletAddress {
                    network: "BTC".to_owned(),
                    address: "bc1qtest".to_owned(),
                },
            );
            let _ = update(&mut rt, LauncherMessage::IncreaseFontScale);
            let _ = update(&mut rt, LauncherMessage::DecreaseFontScale);
            let _ = update(&mut rt, LauncherMessage::ResetFontScale);
            let _ = update(&mut rt, LauncherMessage::SetFontScale(115));
            let _ = update(&mut rt, LauncherMessage::ToggleSidebar);
            let _ = update(
                &mut rt,
                LauncherMessage::ToggleAutoStable(core_updater::UpdateComponent::Firefox),
            );
            let _ = std::fs::remove_dir_all(&tmp_dir);
        }
    }
}
