#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use core_domain::ChromeThemeMode;
use core_gui::{
    CORE_VERSION, CapturedFrame, CoreClientActions, LauncherApp, LauncherMessage, OsFamilyFilter,
    UiView, WINDOW_ICON_PNG, decode_window_icon_rgba, host_theme_message,
    managed_daemon::{ManagedDaemon, start_managed_daemon},
    prefs::{app_data_dir, detect_host_dark_mode, load_prefs_from, prefs_path, save_prefs_to},
};
use iced::{Color, Size, Task, window};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

struct GuiRuntime {
    app: LauncherApp,
    actions: CoreClientActions,
    diagnostics_dir: PathBuf,
    prefs_file: Option<PathBuf>,
    window_id: Option<window::Id>,
    managed_daemon: Arc<Mutex<Option<ManagedDaemon>>>,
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
                 Keyboard: Tab / Shift+Tab move focus, Enter / Space activate, F5 refresh, Ctrl+B sidebar, Ctrl+=/-/0 text size."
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

    // Synchronously read OS dark/light preference before creating the window so frame 0 matches.
    let initial_host_dark = detect_host_dark_mode();
    let mut app = match LauncherApp::new(Vec::new(), initial_host_dark) {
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
        let mut actions = CoreClientActions::from_cli_or_env(endpoint.clone(), token.clone())
            .with_local_fallback(true);
        let diag_dir = app_data_dir().join("diagnostics");
        actions.set_diagnostics_dir(diag_dir.clone());
        let daemon_slot = Arc::new(Mutex::new(None));
        let mut state = GuiRuntime {
            app: app.clone(),
            actions,
            diagnostics_dir: diag_dir,
            // Never let headless audit cycles overwrite the user's real ui-prefs.json.
            prefs_file: (!audit_mode).then(prefs_path),
            window_id: None,
            managed_daemon: Arc::clone(&daemon_slot),
        };
        if has_explicit {
            let connected = state.actions.is_connected();
            state.app.set_daemon_connected(connected);
            if connected {
                let _ = state.app.apply_message_with_actions(
                    LauncherMessage::RefreshFromDaemon,
                    &mut state.actions,
                );
            }
        }
        state.app.start_entrance_reveal();

        let mut tasks = vec![iced::system::theme().map(host_theme_message)];
        if !has_explicit {
            let slot_bg = Arc::clone(&daemon_slot);
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let daemon = start_managed_daemon()?;
                        let info = (daemon.endpoint.as_str().to_owned(), daemon.token.clone());
                        if let Ok(mut guard) = slot_bg.lock() {
                            *guard = Some(daemon);
                        }
                        Some(info)
                    })
                    .await
                    .ok()
                    .flatten()
                },
                LauncherMessage::ManagedDaemonReady,
            ));
        }
        (state, Task::batch(tasks))
    };

    // Visible maximized window with theme-matched clear color eliminates both white flash and 16x16 probe.
    let window_settings = window::Settings {
        icon: load_window_icon(),
        size: Size::new(1280.0, 840.0),
        min_size: Some(Size::new(960.0, 660.0)),
        position: window::Position::Default,
        maximized: true,
        visible: true,
        decorations: false,
        transparent: true,
        exit_on_close_request: false,
        ..Default::default()
    };
    let mut app_builder = iced::application(boot, update, view)
        .title("Numera Core Browser")
        .window(window_settings)
        .default_font(core_gui::fonts::FONT_UI)
        .theme(|state: &GuiRuntime| state.app.theme())
        .style(
            |state: &GuiRuntime, _theme: &iced::Theme| iced::theme::Style {
                background_color: if state.app.needs_transparent_canvas() {
                    Color::TRANSPARENT
                } else {
                    state.app.palette().colors.bg_rail
                },
                text_color: state.app.palette().colors.text_primary,
            },
        )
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

fn save_if_enabled(prefs_file: Option<&PathBuf>, app: &LauncherApp) {
    if let Some(path) = prefs_file {
        let _ = save_prefs_to(path, &app.export_preferences());
    }
}

fn begin_close_transition(state: &mut GuiRuntime, id: window::Id) -> Task<LauncherMessage> {
    if state.app.is_closing() {
        return window::close(id).chain(iced::exit());
    }
    window::screenshot(id).map(move |shot| {
        LauncherMessage::CloseSnapshotReady(
            id,
            shot.size.width,
            shot.size.height,
            Arc::from(shot.rgba.as_ref()),
        )
    })
}

fn update(state: &mut GuiRuntime, message: LauncherMessage) -> Task<LauncherMessage> {
    match message {
        LauncherMessage::WindowOpened(id) => {
            state.window_id = Some(id);
            state.app.start_entrance_reveal();
            window::is_maximized(id).map(LauncherMessage::WindowMaximizedChanged)
        }
        LauncherMessage::StartupMonitorReady(id, _) => {
            state.window_id = Some(id);
            window::is_maximized(id).map(LauncherMessage::WindowMaximizedChanged)
        }
        LauncherMessage::ManagedDaemonReady(info) => {
            if let Some((endpoint, token)) = info {
                let mut actions = CoreClientActions::from_cli_or_env(Some(endpoint), Some(token))
                    .with_local_fallback(true);
                actions.set_diagnostics_dir(state.diagnostics_dir.clone());
                let connected = actions.is_connected();
                state.actions = actions;
                state.app.set_daemon_connected(connected);
                if connected {
                    let _ = state.app.apply_message_with_actions(
                        LauncherMessage::RefreshFromDaemon,
                        &mut state.actions,
                    );
                }
            }
            Task::none()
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
                return begin_close_transition(state, id);
            }
            iced::exit()
        }
        LauncherMessage::CloseRequested(id) => {
            state.window_id = Some(id);
            begin_close_transition(state, id)
        }
        LauncherMessage::CloseSnapshotReady(id, width, height, rgba) => {
            let frame =
                (width > 0 && height > 0 && rgba.len() == (width as usize) * (height as usize) * 4)
                    .then(|| CapturedFrame {
                        rgba,
                        width,
                        height,
                        id: state.app.next_sweep_id(),
                    });
            state.app.start_close_motion(id, frame);
            Task::none()
        }
        LauncherMessage::WindowMotionTick(now) => {
            if let Some(id) = state.app.advance_window_motion(now) {
                // Reap managed daemon before closing cleanly.
                if let Ok(mut guard) = state.managed_daemon.lock() {
                    guard.take();
                }
                return window::close(id).chain(iced::exit());
            }
            Task::none()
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
                        Arc::from(shot.rgba.as_ref()),
                    )
                });
            }
            let _ = state.app.apply_message_with_actions(
                LauncherMessage::SetChromeThemeMode(mode),
                &mut state.actions,
            );
            save_if_enabled(state.prefs_file.as_ref(), &state.app);
            Task::none()
        }
        LauncherMessage::ThemeSweepReady(mode, seq, w, h, rgba) => {
            let _ = state.app.apply_message_with_actions(
                LauncherMessage::ThemeSweepReady(mode, seq, w, h, rgba),
                &mut state.actions,
            );
            save_if_enabled(state.prefs_file.as_ref(), &state.app);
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
                save_if_enabled(state.prefs_file.as_ref(), &state.app);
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
        assert!(load_window_icon().is_some());

        let app = LauncherApp::new(Vec::new(), detect_host_dark_mode());
        assert!(app.is_ok());
        if let Ok(app) = app {
            let tmp_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../build-work/gui-main-test");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let mut rt = GuiRuntime {
                app,
                actions: CoreClientActions::new(None, None).with_local_fallback(true),
                diagnostics_dir: tmp_dir.clone(),
                prefs_file: Some(tmp_dir.join("ui-prefs.json")),
                window_id: None,
                managed_daemon: Arc::new(Mutex::new(None)),
            };
            let _ = view(&rt);
            let _ = update(&mut rt, LauncherMessage::DragWindow);
            let _ = update(&mut rt, LauncherMessage::MinimizeWindow);
            let _ = update(&mut rt, LauncherMessage::ToggleMaximize);
            let _ = update(&mut rt, LauncherMessage::CloseWindow);
            let _ = update(&mut rt, LauncherMessage::ManagedDaemonReady(None));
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
                    Arc::from([0u8, 0, 0, 255].as_slice()),
                ),
            );
            let id = window::Id::unique();
            let _ = update(&mut rt, LauncherMessage::WindowOpened(id));
            let _ = update(
                &mut rt,
                LauncherMessage::StartupMonitorReady(id, Some((1280, 720))),
            );
            let _ = update(&mut rt, LauncherMessage::WindowResized(id));
            let _ = update(&mut rt, LauncherMessage::DragWindow);
            let _ = update(&mut rt, LauncherMessage::MinimizeWindow);
            let _ = update(&mut rt, LauncherMessage::ToggleMaximize);
            let _ = update(&mut rt, LauncherMessage::CloseRequested(id));
            let _ = update(&mut rt, LauncherMessage::CloseWindow);
            let _ = update(&mut rt, LauncherMessage::ManagedDaemonReady(None));
            let _ = update(
                &mut rt,
                LauncherMessage::CloseSnapshotReady(
                    id,
                    1,
                    1,
                    Arc::from([0u8, 0, 0, 255].as_slice()),
                ),
            );
            assert!(rt.app.is_closing());
            let _ = update(&mut rt, LauncherMessage::CloseRequested(id));
            let _ = view(&rt);
            let _ = update(
                &mut rt,
                LauncherMessage::WindowMotionTick(
                    std::time::Instant::now() + core_gui::CLOSE_MOTION_DURATION,
                ),
            );
            assert!(!rt.app.is_closing());
            let _ = update(
                &mut rt,
                LauncherMessage::CopyWalletAddress {
                    network: "BTC".to_owned(),
                    address: "bc1qtest".to_owned(),
                },
            );
            let _ = update(&mut rt, LauncherMessage::ExportDiagnostics);
            rt.prefs_file = None;
            save_if_enabled(rt.prefs_file.as_ref(), &rt.app);
            for _ in 0..12 {
                let _ = update(&mut rt, LauncherMessage::AuditTick);
            }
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
