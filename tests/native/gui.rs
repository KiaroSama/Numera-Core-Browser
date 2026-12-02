#![forbid(unsafe_code)]

use core_contracts::CoreError;
use core_domain::{
    ChromeThemeMode, EngineFamily, ErrorCode, ProfileId, WebsiteAppearance, support_info,
};
use core_gui::{
    CoreClientActions, FocusTarget, InkVioletPalette, LauncherActions, LauncherApp,
    LauncherMessage, ProfileRow, ResolvedChromeMode, UiLocale, contrast_ratio, copy_button_label,
    format_rtl_isolated, render_wallet_line, to_iced_theme, verify_website_identity_unchanged,
};
use core_updater::UpdateComponent;
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const DARK: [&str; 14] = [
    "#14181f", "#191d24", "#252b35", "#2c323e", "#ECEDF5", "#A2A7BC", "#39404e", "#2e343f",
    "#8B7CFF", "#6D5CE8", "#4FE0B0", "#F2B84B", "#FF6B7A", "#B7ADFF",
];
const LIGHT: [&str; 14] = [
    "#e4e7ee", "#F5F5FB", "#FFFFFF", "#F0F0F8", "#171826", "#5C5F79", "#E3E3EE", "#EDEDF5",
    "#6D5CE8", "#5A48D6", "#12B886", "#B7860B", "#E5484D", "#5A48D6",
];

fn profile(engine_family: EngineFamily, website_appearance: WebsiteAppearance) -> ProfileRow {
    ProfileRow {
        profile_id: ProfileId::new_v4(),
        display_name: format!("{engine_family:?} fixture"),
        engine_family,
        device_preset_id: "fixture-desktop".into(),
        data_dir: PathBuf::from("local profiles").join("پروفایل تست 0123456789"),
        website_appearance,
        identity_seed_commitment: match engine_family {
            EngineFamily::Chromium => "0123456789abcdef",
            EngineFamily::Firefox => "fedcba9876543210",
        }
        .repeat(4),
        active_session: false,
    }
}

fn assert_palette(palette: &InkVioletPalette, mode: ResolvedChromeMode) -> TestResult {
    assert_eq!(palette.token_revision, "1.0.0");
    assert!(palette.website_appearance_isolated);
    assert_eq!(palette.resolved_mode, mode);
    assert_eq!(
        [
            palette.bg_rail.as_str(),
            &palette.surface_page,
            &palette.surface_panel,
            &palette.surface_raised,
            &palette.text_primary,
            &palette.text_secondary,
            &palette.border_strong,
            &palette.border_subtle,
            &palette.accent,
            &palette.accent_strong,
            &palette.state_ok,
            &palette.state_warn,
            &palette.state_error,
            &palette.focus_ring_hex,
        ],
        match mode {
            ResolvedChromeMode::Dark => DARK,
            ResolvedChromeMode::Light => LIGHT,
        }
    );
    assert!(contrast_ratio(&palette.text_primary, &palette.surface_page)? >= 4.5);
    assert!(contrast_ratio(&palette.focus_ring_hex, &palette.surface_page)? >= 3.0);
    let _theme = to_iced_theme(palette)?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Launch(ProfileId),
    Stop(ProfileId),
    Check(UpdateComponent),
    Apply(UpdateComponent),
    AutoStable(UpdateComponent, bool),
    Export(PathBuf),
}

#[derive(Debug, Default)]
struct RecordedActions(Vec<Call>);

impl LauncherActions for RecordedActions {
    fn launch_profile(&mut self, id: &ProfileId) -> Result<String, CoreError> {
        self.0.push(Call::Launch(id.clone()));
        Ok("Fixture launch accepted".into())
    }

    fn stop_profile(&mut self, id: &ProfileId) -> Result<String, CoreError> {
        self.0.push(Call::Stop(id.clone()));
        Ok("Fixture stop accepted".into())
    }

    fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        self.0.push(Call::Check(component));
        Ok("Fixture update check complete".into())
    }

    fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        self.0.push(Call::Apply(component));
        Ok("Fixture update accepted".into())
    }

    fn set_auto_stable(
        &mut self,
        component: UpdateComponent,
        enabled: bool,
    ) -> Result<(), CoreError> {
        self.0.push(Call::AutoStable(component, enabled));
        Ok(())
    }

    fn export_diagnostics(&mut self, target_dir: &Path) -> Result<PathBuf, CoreError> {
        self.0.push(Call::Export(target_dir.to_path_buf()));
        Ok(target_dir.join("fixture-diagnostics.json"))
    }
}

fn assert_action_delegation(app: &mut LauncherApp, profile_id: &ProfileId) -> TestResult {
    use LauncherMessage::*;
    let mut actions = RecordedActions::default();
    let component = UpdateComponent::Firefox;
    let target = std::env::current_dir()?;
    for message in [
        SelectProfile(profile_id.clone()),
        LaunchSelectedProfile,
        StopSelectedProfile,
        CheckComponentUpdate(component),
        ApplyComponentUpdate(component),
        ToggleAutoStable(component),
        ExportDiagnostics,
    ] {
        app.apply_message_with_actions(message, &mut actions)?;
    }
    assert_eq!(
        actions.0,
        [
            Call::Launch(profile_id.clone()),
            Call::Stop(profile_id.clone()),
            Call::Check(component),
            Call::Apply(component),
            Call::AutoStable(component, false),
            Call::Export(target),
        ]
    );
    assert!(app.last_status().contains("fixture-diagnostics.json"));
    // Keep this independent of the caller's daemon credentials and endpoint.
    let mut unconfigured = CoreClientActions::new(None, None);
    let failure = app
        .apply_message_with_actions(CheckComponentUpdate(component), &mut unconfigured)
        .err()
        .ok_or("Unconfigured update check succeeded")?;
    assert_eq!(failure.code, ErrorCode::UnsupportedCapability);
    assert_eq!(app.last_status(), failure.message);
    Ok(())
}

#[test]
fn theme_change_does_not_mutate_website_identity() -> TestResult {
    use LauncherMessage::{SetChromeThemeMode, SetHostSystemDark};
    let originals = [
        profile(EngineFamily::Chromium, WebsiteAppearance::Light),
        profile(EngineFamily::Firefox, WebsiteAppearance::Dark),
    ];
    let mut app = LauncherApp::new(originals.to_vec(), true)?;
    let mut actions = RecordedActions::default();
    for (message, mode, resolved) in [
        (
            SetChromeThemeMode(ChromeThemeMode::Dark),
            ChromeThemeMode::Dark,
            ResolvedChromeMode::Dark,
        ),
        (
            SetChromeThemeMode(ChromeThemeMode::Light),
            ChromeThemeMode::Light,
            ResolvedChromeMode::Light,
        ),
        (
            SetChromeThemeMode(ChromeThemeMode::System),
            ChromeThemeMode::System,
            ResolvedChromeMode::Dark,
        ),
        (
            SetHostSystemDark(false),
            ChromeThemeMode::System,
            ResolvedChromeMode::Light,
        ),
        (
            SetHostSystemDark(true),
            ChromeThemeMode::System,
            ResolvedChromeMode::Dark,
        ),
    ] {
        app.apply_message_with_actions(message, &mut actions)?;
        assert_eq!(app.chrome_theme().mode, mode);
        assert_palette(app.palette(), resolved)?;
        assert_eq!(app.profiles().len(), originals.len());
        for (before, after) in originals.iter().zip(app.profiles()) {
            assert!(verify_website_identity_unchanged(before, after));
            assert_eq!(before.website_appearance, after.website_appearance);
            assert_eq!(
                before.identity_seed_commitment,
                after.identity_seed_commitment
            );
        }
    }
    assert!(actions.0.is_empty());
    assert_action_delegation(&mut app, &originals[1].profile_id)
}

#[test]
fn keyboard_focus_is_accessible() -> TestResult {
    use LauncherMessage::*;
    let profiles = vec![profile(EngineFamily::Chromium, WebsiteAppearance::Light)];
    let mut app = LauncherApp::new(profiles, true)?;
    let expected = [
        FocusTarget::EnginePicker,
        FocusTarget::LaunchProfile,
        FocusTarget::SwitchTheme,
        FocusTarget::CheckUpdates,
        FocusTarget::ExportDiagnostics,
        FocusTarget::ToggleDonate,
    ];
    assert_eq!(app.focus_order(), &expected);
    assert_eq!(FocusTarget::ALL, expected);
    let mut actions = RecordedActions::default();
    for locale in [UiLocale::EnglishLtr, UiLocale::PersianRtl] {
        app.apply_message_with_actions(SetLocale(locale), &mut actions)?;
        assert_eq!(app.locale(), locale);
        for target in expected {
            assert!(!target.accessible_label(locale).trim().is_empty());
            assert_eq!(app.focused_target(), target);
            app.apply_message_with_actions(FocusNext, &mut actions)?;
        }
        assert_eq!(app.focused_target(), FocusTarget::EnginePicker);
        for target in expected.into_iter().rev() {
            app.apply_message_with_actions(FocusPrevious, &mut actions)?;
            assert_eq!(app.focused_target(), target);
        }
        let _view = app.view();
    }
    for _ in 0..2 {
        app.apply_message_with_actions(FocusNext, &mut actions)?;
    }
    assert_eq!(app.focused_target(), FocusTarget::SwitchTheme);
    for (mode, focus_ring) in [
        (ChromeThemeMode::Dark, "#B7ADFF"),
        (ChromeThemeMode::Light, "#5A48D6"),
    ] {
        app.apply_message_with_actions(ActivateFocused, &mut actions)?;
        assert_eq!(app.focused_target(), FocusTarget::SwitchTheme);
        assert_eq!(app.chrome_theme().mode, mode);
        assert_eq!(app.focus_ring_hex(), focus_ring);
        assert!(contrast_ratio(app.focus_ring_hex(), &app.palette().surface_page)? >= 3.0);
        let _view = app.view();
    }
    assert!(actions.0.is_empty());
    Ok(())
}

fn assert_rtl_value(rendered: &str, technical: &str) -> TestResult {
    assert!(rendered.starts_with("\u{200f}\u{2067}"));
    let (_, value) = rendered
        .split_once('\u{2066}')
        .ok_or("Missing technical value isolate")?;
    let value = value
        .strip_suffix("\u{2069}\u{2069}")
        .ok_or("Missing technical and paragraph isolate terminators")?;
    assert_eq!(value, technical);
    assert!(
        !rendered
            .chars()
            .any(|ch| matches!(ch, '\u{06f0}'..='\u{06f9}' | '\u{0660}'..='\u{0669}'))
    );
    Ok(())
}

#[test]
fn rtl_paths_keep_latin_digits() -> TestResult {
    let mut row = profile(EngineFamily::Chromium, WebsiteAppearance::Light);
    let digest = format!("sha256:{}", row.identity_seed_commitment);
    row.data_dir = row.data_dir.join("159.0.8154.34").join("161.0");
    let mut app = LauncherApp::new(vec![row.clone()], true)?;
    app.apply_message_with_actions(
        LauncherMessage::SetLocale(UiLocale::PersianRtl),
        &mut RecordedActions::default(),
    )?;
    let path = row.data_dir.to_str().ok_or("Fixture path is not UTF-8")?;
    assert_rtl_value(&app.render_profile_path_label(&row), path)?;
    for value in [path, "159.0.8154.34", "161.0", digest.as_str()] {
        assert_rtl_value(&format_rtl_isolated("مقدار:", value), value)?;
    }
    Ok(())
}

#[test]
fn support_and_donate_panel_supports_toggle_rtl_isolation_and_copy() -> TestResult {
    use LauncherMessage::*;
    let mut app = LauncherApp::new(
        vec![profile(EngineFamily::Chromium, WebsiteAppearance::Dark)],
        true,
    )?;
    let mut actions = RecordedActions::default();
    assert!(!app.show_donate());
    assert_eq!(app.copied_wallet_network(), None);

    app.apply_message_with_actions(ToggleDonate, &mut actions)?;
    assert!(app.show_donate());
    let _view_en = app.view();

    let info = support_info();
    assert_eq!(info.wallets.len(), 8);
    let first = info.wallets[0];
    assert!(render_wallet_line(UiLocale::EnglishLtr, &first).contains(first.address));
    assert_eq!(
        copy_button_label(UiLocale::EnglishLtr, &first, false),
        format!("Copy {}", first.network)
    );

    app.apply_message_with_actions(
        CopyWalletAddress {
            network: first.network.to_owned(),
            address: first.address.to_owned(),
        },
        &mut actions,
    )?;
    assert_eq!(app.copied_wallet_network(), Some(first.network));
    assert!(app.last_status().contains(first.network));
    assert_eq!(
        copy_button_label(UiLocale::EnglishLtr, &first, true),
        format!("Copied {}", first.network)
    );

    app.apply_message_with_actions(SetLocale(UiLocale::PersianRtl), &mut actions)?;
    for wallet in info.wallets {
        let rtl_line = render_wallet_line(UiLocale::PersianRtl, wallet);
        assert_rtl_value(&rtl_line, wallet.address)?;
    }
    app.apply_message_with_actions(
        CopyWalletAddress {
            network: first.network.to_owned(),
            address: first.address.to_owned(),
        },
        &mut actions,
    )?;
    assert_rtl_value(app.last_status(), first.address)?;
    let _view_fa = app.view();

    let invalid = app.apply_message_with_actions(
        CopyWalletAddress {
            network: "Unknown".to_owned(),
            address: "not-a-canonical-wallet".to_owned(),
        },
        &mut actions,
    );
    assert!(invalid.is_err());

    app.apply_message_with_actions(ToggleDonate, &mut actions)?;
    assert!(!app.show_donate());
    assert!(actions.0.is_empty());
    Ok(())
}
