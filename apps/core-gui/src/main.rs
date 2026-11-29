#![forbid(unsafe_code)]

use core_gui::{LauncherApp, LauncherMessage, host_theme_message};
use iced::Task;

fn main() {
    let app = match LauncherApp::new(Vec::new(), true) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Cannot start Numera Core Browser: {error}");
            std::process::exit(1);
        }
    };
    let boot = move || (app.clone(), iced::system::theme().map(host_theme_message));
    if let Err(error) = iced::application(boot, update, LauncherApp::view)
        .title("Numera Core Browser")
        .theme(LauncherApp::theme)
        .subscription(LauncherApp::subscription)
        .run()
    {
        eprintln!("Cannot start Numera Core Browser: {error}");
        std::process::exit(1);
    }
}

fn update(app: &mut LauncherApp, message: LauncherMessage) -> Task<LauncherMessage> {
    let _ = app.apply_message(message);
    Task::none()
}
