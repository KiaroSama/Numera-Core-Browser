#![forbid(unsafe_code)]

use core_contracts::{
    CacheCategory, CacheCategorySummary, CacheInspectionReport, CachePurgeReport,
    CachePurgeRequest, CoreError,
};
use core_domain::{
    ChromeThemeMode, EngineFamily, ErrorCode, ProfileId, WebsiteAppearance, support_info,
};
use core_gui::{
    CORE_VERSION, CoreClientActions, FocusTarget, InkVioletPalette, InstallComponent,
    LauncherActions, LauncherApp, LauncherMessage, ProfileRow, ResolvedChromeMode, UiLocale,
    UiView, contrast_ratio, copy_button_label, format_bytes, format_rtl_isolated,
    render_support_link, render_wallet_line,
    theme::{primary_button_bg_hex, primary_button_fg_hex},
    to_iced_theme, truncate_commitment, verify_website_identity_unchanged, wallet_copied_status,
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

fn fixture_cache_report() -> CacheInspectionReport {
    let cat = |category, bytes, file_count, skipped_locked_count| CacheCategorySummary {
        category,
        bytes,
        file_count,
        skipped_locked_count,
    };
    CacheInspectionReport {
        total_bytes: 5 * 1024 * 1024 + 512 * 1024,
        file_count: 14,
        skipped_locked_count: 2,
        categories: vec![
            cat(CacheCategory::StagedOldPackages, 3 * 1024 * 1024, 4, 1),
            cat(CacheCategory::StaleDownloads, 2 * 1024 * 1024, 6, 0),
            cat(CacheCategory::TempScratch, 512 * 1024, 4, 1),
        ],
    }
}

fn assert_palette(palette: &InkVioletPalette, mode: ResolvedChromeMode) -> TestResult {
    assert_eq!(palette.token_revision, "1.0.0");
    assert!(palette.website_appearance_isolated);
    assert_eq!(palette.resolved_mode, mode);
    let actual = [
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
    ];
    assert_eq!(
        actual,
        match mode {
            ResolvedChromeMode::Dark => DARK,
            ResolvedChromeMode::Light => LIGHT,
        }
    );
    for bg in [
        &palette.surface_page,
        &palette.surface_panel,
        &palette.bg_rail,
    ] {
        assert!(contrast_ratio(&palette.text_primary, bg)? >= 4.5);
        assert!(contrast_ratio(&palette.focus_ring_hex, bg)? >= 3.0);
    }
    assert!(
        contrast_ratio(
            primary_button_fg_hex(palette),
            primary_button_bg_hex(palette)
        )? >= 4.5
    );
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
    InspectCache,
    PurgeCache(bool),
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

    fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
        self.0.push(Call::InspectCache);
        Ok(fixture_cache_report())
    }

    fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
        self.0.push(Call::PurgeCache(req.dry_run));
        Ok(CachePurgeReport {
            deleted_files: if req.dry_run { 0 } else { 12 },
            reclaimed_bytes: 5 * 1024 * 1024,
            skipped_locked_count: 2,
            dry_run: req.dry_run,
            categories: fixture_cache_report().categories,
        })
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
        InspectCache,
        PurgeCache {
            categories: None,
            dry_run: true,
        },
        PurgeCache {
            categories: None,
            dry_run: false,
        },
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
            Call::InspectCache,
            Call::PurgeCache(true),
            Call::PurgeCache(false),
        ]
    );
    assert!(app.cache_panel().report.is_some());
    assert!(app.cache_panel().last_purge.is_some());
    assert!(app.last_status().contains("5.0 MiB"));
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
    use LauncherMessage::{SelectView, SetChromeThemeMode, SetHostSystemDark};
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
        for view in UiView::ALL {
            app.apply_message_with_actions(SelectView(view), &mut actions)?;
            for (before, after) in originals.iter().zip(app.profiles()) {
                assert!(verify_website_identity_unchanged(before, after));
            }
        }
    }
    assert!(actions.0.is_empty());
    assert_action_delegation(&mut app, &originals[1].profile_id)
}

#[test]
fn all_five_views_render_across_locales_and_themes() -> TestResult {
    use LauncherMessage::*;
    let mut app = LauncherApp::new(
        vec![
            profile(EngineFamily::Chromium, WebsiteAppearance::Light),
            profile(EngineFamily::Firefox, WebsiteAppearance::Dark),
        ],
        true,
    )?;
    let mut actions = RecordedActions::default();
    app.apply_message_with_actions(InspectCache, &mut actions)?;
    for mode in [ChromeThemeMode::Dark, ChromeThemeMode::Light] {
        app.apply_message_with_actions(SetChromeThemeMode(mode), &mut actions)?;
        for locale in [UiLocale::EnglishLtr, UiLocale::PersianRtl] {
            app.apply_message_with_actions(SetLocale(locale), &mut actions)?;
            for view in UiView::ALL {
                app.apply_message_with_actions(SelectView(view), &mut actions)?;
                assert!(!view.label(locale).trim().is_empty());
                drop(app.view());
            }
        }
    }
    assert_eq!(
        app.update_panel().components[0].installed_version,
        CORE_VERSION
    );
    assert_eq!(truncate_commitment("0123456789abcdef0123"), "0123456789ab…");
    assert_eq!(truncate_commitment(""), "none");
    Ok(())
}

#[test]
fn modular_component_setup_tracks_estimated_sizes() -> TestResult {
    let mut app = LauncherApp::new(Vec::new(), true)?;
    let mut actions = RecordedActions::default();
    let initial = app.modular_setup().total_estimated_bytes();
    assert!(app.modular_setup().is_selected(InstallComponent::Cli));
    assert!(app.modular_setup().is_selected(InstallComponent::Gui));
    assert!(app.modular_setup().is_selected(InstallComponent::Chromium));
    assert!(!app.modular_setup().is_selected(InstallComponent::Firefox));

    app.apply_message_with_actions(
        LauncherMessage::ToggleInstallComponent(InstallComponent::Firefox),
        &mut actions,
    )?;
    let with_firefox = app.modular_setup().total_estimated_bytes();
    assert_eq!(
        with_firefox,
        initial + InstallComponent::Firefox.estimated_bytes()
    );
    assert!(app.last_status().contains("est."));

    app.apply_message_with_actions(
        LauncherMessage::ToggleInstallComponent(InstallComponent::Chromium),
        &mut actions,
    )?;
    assert_eq!(
        app.modular_setup().total_estimated_bytes(),
        with_firefox - InstallComponent::Chromium.estimated_bytes()
    );
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KiB");
    assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
    Ok(())
}

#[test]
fn keyboard_focus_is_accessible() -> TestResult {
    use LauncherMessage::*;
    let profiles = vec![profile(EngineFamily::Chromium, WebsiteAppearance::Light)];
    let mut app = LauncherApp::new(profiles, true)?;
    let expected = FocusTarget::ALL;
    assert_eq!(app.focus_order(), &expected);
    let mut actions = RecordedActions::default();
    for locale in [UiLocale::EnglishLtr, UiLocale::PersianRtl] {
        app.apply_message_with_actions(SetLocale(locale), &mut actions)?;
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
        drop(app.view());
    }
    app.apply_message_with_actions(FocusNext, &mut actions)?;
    app.apply_message_with_actions(FocusNext, &mut actions)?;
    assert_eq!(app.focused_target(), FocusTarget::SwitchTheme);
    for (mode, focus_ring) in [
        (ChromeThemeMode::Dark, "#B7ADFF"),
        (ChromeThemeMode::Light, "#5A48D6"),
    ] {
        app.apply_message_with_actions(ActivateFocused, &mut actions)?;
        assert_eq!(app.chrome_theme().mode, mode);
        assert_eq!(app.focus_ring_hex(), focus_ring);
        assert!(contrast_ratio(app.focus_ring_hex(), &app.palette().surface_page)? >= 3.0);
    }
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
    assert_eq!(app.active_view(), UiView::Donate);
    drop(app.view());

    let info = support_info();
    assert_eq!(info.wallets.len(), 8);
    let first = &info.wallets[0];
    assert!(render_wallet_line(UiLocale::EnglishLtr, first).contains(first.address));
    assert!(
        render_support_link(UiLocale::EnglishLtr, "Repo", "مخزن:", info.repository)
            .contains(info.repository)
    );
    assert_eq!(
        copy_button_label(UiLocale::EnglishLtr, first, false),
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
    assert_eq!(
        app.last_status(),
        wallet_copied_status(UiLocale::EnglishLtr, first)
    );
    assert_eq!(
        copy_button_label(UiLocale::EnglishLtr, first, true),
        format!("Copied {}", first.network)
    );

    app.apply_message_with_actions(SetLocale(UiLocale::PersianRtl), &mut actions)?;
    for wallet in info.wallets {
        assert_rtl_value(
            &render_wallet_line(UiLocale::PersianRtl, wallet),
            wallet.address,
        )?;
    }
    app.apply_message_with_actions(
        CopyWalletAddress {
            network: first.network.to_owned(),
            address: first.address.to_owned(),
        },
        &mut actions,
    )?;
    assert_rtl_value(app.last_status(), first.address)?;
    drop(app.view());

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

#[test]
fn state_helpers_and_all_views_render_in_both_locales_and_themes() -> TestResult {
    use core_contracts::CacheCategory;
    use core_domain::{ChromeThemeMode, EngineFamily, WebsiteAppearance};
    use core_gui::{
        InstallComponent,
        LauncherMessage::{SelectView, SetChromeThemeMode, SetLocale},
        ModularSetupState, UiView, appearance_label, cache_category_label, engine_label,
        format_rtl_isolated, theme_mode_label, truncate_commitment,
    };

    let mut setup = ModularSetupState::default();
    let baseline = setup.total_estimated_bytes();
    assert!(baseline > 0);
    let was_chromium = setup.is_selected(InstallComponent::Chromium);
    setup.toggle(InstallComponent::Chromium);
    let after_chromium = setup.total_estimated_bytes();
    assert_eq!(setup.is_selected(InstallComponent::Chromium), !was_chromium);
    if was_chromium {
        assert!(after_chromium < baseline);
    } else {
        assert!(after_chromium > baseline);
    }
    setup.toggle(InstallComponent::Chromium);
    assert_eq!(setup.total_estimated_bytes(), baseline);
    let was_firefox = setup.is_selected(InstallComponent::Firefox);
    setup.toggle(InstallComponent::Firefox);
    assert_eq!(setup.is_selected(InstallComponent::Firefox), !was_firefox);
    setup.toggle(InstallComponent::Cli);
    assert!(setup.total_estimated_bytes() > 0);

    for locale in [UiLocale::EnglishLtr, UiLocale::PersianRtl] {
        assert!(!engine_label(EngineFamily::Chromium).is_empty());
        assert!(!engine_label(EngineFamily::Firefox).is_empty());
        for mode in [
            ChromeThemeMode::Dark,
            ChromeThemeMode::Light,
            ChromeThemeMode::System,
        ] {
            assert!(!theme_mode_label(locale, mode).is_empty());
        }
        for app_mode in [
            WebsiteAppearance::Dark,
            WebsiteAppearance::Light,
            WebsiteAppearance::FollowProfileDefault,
        ] {
            assert!(!appearance_label(locale, app_mode).is_empty());
        }
        for category in CacheCategory::ALL {
            assert!(!cache_category_label(locale, category).is_empty());
        }
        for view in [
            UiView::Profiles,
            UiView::Updates,
            UiView::Cache,
            UiView::Diagnostics,
            UiView::Donate,
        ] {
            assert!(!view.label(locale).is_empty());
        }
    }
    assert_rtl_value(&format_rtl_isolated("مسیر:", "C:\\Numera"), "C:\\Numera")?;
    let truncated = truncate_commitment(&"a".repeat(64));
    assert!(truncated.len() < 64 && truncated.contains('a'));

    let mut app = LauncherApp::new(Vec::new(), true)?;
    let mut actions = RecordedActions::default();
    for theme in [
        ChromeThemeMode::Dark,
        ChromeThemeMode::Light,
        ChromeThemeMode::System,
    ] {
        app.apply_message_with_actions(SetChromeThemeMode(theme), &mut actions)?;
        for locale in [UiLocale::EnglishLtr, UiLocale::PersianRtl] {
            app.apply_message_with_actions(SetLocale(locale), &mut actions)?;
            for view in [
                UiView::Profiles,
                UiView::Updates,
                UiView::Cache,
                UiView::Diagnostics,
                UiView::Donate,
            ] {
                app.apply_message_with_actions(SelectView(view), &mut actions)?;
                drop(app.view());
            }
        }
    }
    Ok(())
}
