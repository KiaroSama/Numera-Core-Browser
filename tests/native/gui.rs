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
    LauncherActions, LauncherApp, LauncherMessage, ModularSetupState, ProfileRow,
    ResolvedChromeMode, UiView, WINDOW_ICON_PNG, appearance_label, cache_category_label,
    contrast_ratio, copy_button_label, decode_window_icon_rgba, engine_label, format_bytes,
    render_support_link, render_wallet_line,
    theme::{primary_button_bg_hex, primary_button_fg_hex},
    theme_mode_label, to_tauri_theme, truncate_commitment, verify_website_identity_unchanged,
    wallet_copied_status,
};
use core_updater::UpdateComponent;
use std::{
    error::Error,
    path::{Path, PathBuf},
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

// Exact palettes copied from Numera Browser dashboard/assets/app.css (lifted dark ramp v1.1.0).
const DARK: [&str; 14] = [
    "#14181f", "#191d24", "#1f242c", "#252b35", "#eceef3", "#a8aebd", "#5c667d", "#2e343f",
    "#8b7cff", "#6d5ce8", "#34d399", "#f5b942", "#ff6b7a", "#b7adff",
];
const LIGHT: [&str; 14] = [
    "#eceef3", "#f4f5f9", "#ffffff", "#f0f2f7", "#141720", "#4a5165", "#7b8499", "#dfe3ec",
    "#5b4be0", "#5b4be0", "#0b7a53", "#7a5200", "#b41f2c", "#5b4be0",
];

fn profile(engine_family: EngineFamily, website_appearance: WebsiteAppearance) -> ProfileRow {
    ProfileRow {
        profile_id: ProfileId::new_v4(),
        display_name: format!("{engine_family:?} fixture"),
        engine_family,
        device_preset_id: "fixture-desktop".into(),
        data_dir: PathBuf::from("local profiles").join("fixture-0123456789"),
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
    assert_eq!(palette.token_revision, "1.1.0");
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
    let expected = match mode {
        ResolvedChromeMode::Dark => DARK,
        ResolvedChromeMode::Light => LIGHT,
    };
    assert_eq!(actual, expected);
    for bg in [
        &palette.surface_page,
        &palette.surface_panel,
        &palette.surface_raised,
        &palette.bg_rail,
    ] {
        assert!(contrast_ratio(&palette.text_primary, bg)? >= 4.5);
        assert!(contrast_ratio(&palette.text_secondary, bg)? >= 4.5);
        assert!(contrast_ratio(&palette.focus_ring_hex, bg)? >= 3.0);
    }
    assert!(
        contrast_ratio(
            primary_button_fg_hex(palette),
            primary_button_bg_hex(palette)
        )? >= 4.5
    );
    let _theme = to_tauri_theme(palette)?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Launch(ProfileId),
    LaunchEngine(EngineFamily),
    Stop(ProfileId),
    ObserveSession(ProfileId),
    Check(UpdateComponent),
    Apply(UpdateComponent),
    AutoStable(UpdateComponent, bool),
    Export(PathBuf),
    InspectCache,
    PurgeCache(bool),
}

#[derive(Debug, Default)]
struct RecordedActions(Vec<Call>, bool, bool, Option<bool>);

impl LauncherActions for RecordedActions {
    fn launch_profile(&mut self, id: &ProfileId) -> Result<String, CoreError> {
        self.0.push(Call::Launch(id.clone()));
        if self.1 {
            return Err(fixture_session_error());
        }
        Ok("Fixture launch accepted".into())
    }
    fn launch_engine(&mut self, engine: EngineFamily) -> Result<String, CoreError> {
        self.0.push(Call::LaunchEngine(engine));
        Ok(format!("Fixture {engine:?} launched"))
    }
    fn stop_profile(&mut self, id: &ProfileId) -> Result<String, CoreError> {
        self.0.push(Call::Stop(id.clone()));
        if self.1 {
            return Err(fixture_session_error());
        }
        Ok("Fixture stop accepted".into())
    }
    fn profile_session_active(&mut self, id: &ProfileId) -> Result<bool, CoreError> {
        let active = matches!(self.0.last(), Some(Call::Launch(profile)) if profile == id);
        self.0.push(Call::ObserveSession(id.clone()));
        if self.2 {
            return Err(fixture_session_error());
        }
        Ok(self.3.unwrap_or(active))
    }
    fn check_updates(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        self.0.push(Call::Check(component));
        Ok("Fixture update check completed".into())
    }
    fn apply_update(&mut self, component: UpdateComponent) -> Result<String, CoreError> {
        self.0.push(Call::Apply(component));
        Ok("Fixture update applied".into())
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
        self.0.push(Call::Export(target_dir.into()));
        Ok(target_dir.join("diagnostics.json"))
    }
    fn inspect_cache(&mut self) -> Result<CacheInspectionReport, CoreError> {
        self.0.push(Call::InspectCache);
        Ok(fixture_cache_report())
    }
    fn purge_cache(&mut self, req: CachePurgeRequest) -> Result<CachePurgeReport, CoreError> {
        self.0.push(Call::PurgeCache(req.dry_run));
        Ok(CachePurgeReport {
            dry_run: req.dry_run,
            reclaimed_bytes: 5 * 1024 * 1024,
            deleted_files: 10,
            skipped_locked_count: 2,
            categories: fixture_cache_report().categories,
        })
    }
}

#[test]
fn embedded_window_icon_decodes_cleanly() -> TestResult {
    let (rgba, width, height) =
        decode_window_icon_rgba(WINDOW_ICON_PNG).ok_or("Failed to decode embedded window icon")?;
    assert!(width > 0 && height > 0 && rgba.len() == (width as usize) * (height as usize) * 4);
    assert!(decode_window_icon_rgba(b"invalid").is_none());
    Ok(())
}

#[test]
fn gui_is_english_only_and_uses_ink_violet_runtime_console() -> TestResult {
    let gui_src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/core-gui/src");
    assert!(
        !gui_src.join("views/profiles_view.rs").exists()
            && gui_src.join("tauri_commands.rs").exists()
    );
    for entry in walk_rs_files(&gui_src)? {
        let content = std::fs::read_to_string(&entry)?;
        assert!(
            !content.contains("UiLocale") && !content.contains("PersianRtl"),
            "Legacy locale enum found in {}",
            entry.display()
        );
        assert!(
            !content
                .chars()
                .any(|ch| matches!(ch, '\u{0600}'..='\u{06FF}')),
            "Persian/Arabic script found in {}",
            entry.display()
        );
    }
    Ok(())
}

fn walk_rs_files(dir: &Path) -> TestResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(walk_rs_files(&path)?);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(out)
}

#[test]
fn theme_change_does_not_mutate_website_identity() -> TestResult {
    use LauncherMessage::{
        ApplyComponentUpdate, CheckComponentUpdate, ExportDiagnostics, InspectCache, LaunchEngine,
        LaunchSelectedProfile, PurgeCache, SelectProfile, SelectView, SetChromeThemeMode,
        SetHostSystemDark, StopSelectedProfile, ToggleAutoStable,
    };
    let originals = [
        profile(EngineFamily::Chromium, WebsiteAppearance::Light),
        profile(EngineFamily::Firefox, WebsiteAppearance::Dark),
    ];
    let mut app = LauncherApp::new(originals.to_vec(), true)?;
    let mut actions = RecordedActions::default();
    let cases = [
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
    ];
    for (message, mode, resolved) in cases {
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

    let profile_id = &originals[1].profile_id;
    let target = std::env::current_dir()?;
    let msgs = [
        LaunchEngine(EngineFamily::Chromium),
        LaunchEngine(EngineFamily::Firefox),
        SelectProfile(profile_id.clone()),
        LaunchSelectedProfile,
        StopSelectedProfile,
        CheckComponentUpdate(UpdateComponent::Firefox),
        ApplyComponentUpdate(UpdateComponent::Firefox),
        ToggleAutoStable(UpdateComponent::Firefox),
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
    ];
    for message in msgs {
        app.apply_message_with_actions(message, &mut actions)?;
    }
    assert_eq!(
        actions.0,
        [
            Call::LaunchEngine(EngineFamily::Chromium),
            Call::LaunchEngine(EngineFamily::Firefox),
            Call::Launch(profile_id.clone()),
            Call::ObserveSession(profile_id.clone()),
            Call::Stop(profile_id.clone()),
            Call::ObserveSession(profile_id.clone()),
            Call::Check(UpdateComponent::Firefox),
            Call::Apply(UpdateComponent::Firefox),
            Call::AutoStable(UpdateComponent::Firefox, false),
            Call::Export(target),
            Call::InspectCache,
            Call::PurgeCache(true),
            Call::PurgeCache(false),
            Call::InspectCache,
        ]
    );
    assert!(app.cache_panel().report.is_some() && app.cache_panel().last_purge.is_some());
    assert!(app.last_status().contains("5.0 MiB"));
    let mut unconfigured = CoreClientActions::new(None, None);
    let failure = app
        .apply_message_with_actions(
            CheckComponentUpdate(UpdateComponent::Firefox),
            &mut unconfigured,
        )
        .err()
        .ok_or("Unconfigured update check succeeded")?;
    assert_eq!(failure.code, ErrorCode::UnsupportedCapability);
    assert_eq!(app.last_status(), failure.message);
    Ok(())
}

fn fixture_session_error() -> CoreError {
    CoreError {
        code: ErrorCode::UnsupportedCapability,
        message: "Synthetic daemon unavailable.".into(),
        retry_hint: core_domain::RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[test]
fn selected_profile_session_actions_reconcile_only_the_authoritative_activity() -> TestResult {
    use LauncherMessage::{LaunchSelectedProfile, SelectProfile, StopSelectedProfile};
    let originals = [
        profile(EngineFamily::Chromium, WebsiteAppearance::Light),
        profile(EngineFamily::Firefox, WebsiteAppearance::Dark),
    ];
    let id = originals[1].profile_id.clone();
    let mut app = LauncherApp::new(originals.to_vec(), true)?;
    let mut actions = RecordedActions::default();
    app.apply_message_with_actions(SelectProfile(id.clone()), &mut actions)?;

    app.apply_message_with_actions(LaunchSelectedProfile, &mut actions)?;
    let mut expected = originals.clone();
    expected[1].active_session = true;
    assert_eq!(app.profiles(), &expected);
    assert_eq!(
        actions.0,
        [Call::Launch(id.clone()), Call::ObserveSession(id.clone())]
    );

    app.apply_message_with_actions(StopSelectedProfile, &mut actions)?;
    assert_eq!(app.profiles(), &originals);
    assert_eq!(
        actions.0,
        [
            Call::Launch(id.clone()),
            Call::ObserveSession(id.clone()),
            Call::Stop(id.clone()),
            Call::ObserveSession(id.clone()),
        ]
    );

    // An accepted launch may already have exited; use the observed state, not the verb.
    actions.3 = Some(false);
    actions.0.clear();
    app.apply_message_with_actions(LaunchSelectedProfile, &mut actions)?;
    assert_eq!(
        actions.0,
        [Call::Launch(id.clone()), Call::ObserveSession(id.clone())]
    );
    assert_eq!(app.profiles(), &originals);
    actions.3 = None;

    // A failed mutation must not perform the post-action query.
    actions.1 = true;
    actions.0.clear();
    assert!(
        app.apply_message_with_actions(LaunchSelectedProfile, &mut actions)
            .is_err()
    );
    assert_eq!(actions.0, [Call::Launch(id.clone())]);
    assert_eq!(app.profiles(), &originals);

    // An accepted mutation followed by an unavailable status read remains accepted.
    actions.1 = false;
    actions.2 = true;
    actions.0.clear();
    app.apply_message_with_actions(LaunchSelectedProfile, &mut actions)?;
    assert_eq!(
        actions.0,
        [Call::Launch(id.clone()), Call::ObserveSession(id.clone())]
    );
    assert_eq!(app.profiles(), &originals);
    assert!(app.last_status().contains("Fixture launch accepted"));
    assert!(app.last_status().contains("Session status unavailable"));

    // Likewise, a rejected stop does not change a running row or fetch state.
    app.set_profiles(expected.to_vec());
    actions.1 = true;
    actions.0.clear();
    assert!(
        app.apply_message_with_actions(StopSelectedProfile, &mut actions)
            .is_err()
    );
    assert_eq!(actions.0, [Call::Stop(id.clone())]);
    assert_eq!(app.profiles(), &expected);

    actions.1 = false;
    actions.0.clear();
    app.apply_message_with_actions(StopSelectedProfile, &mut actions)?;
    assert_eq!(
        actions.0,
        [Call::Stop(id.clone()), Call::ObserveSession(id)]
    );
    assert_eq!(app.profiles(), &expected);
    assert!(app.last_status().contains("Fixture stop accepted"));
    assert!(app.last_status().contains("Session status unavailable"));
    Ok(())
}

#[test]
fn all_five_views_render_across_dark_and_light_themes() -> TestResult {
    use LauncherMessage::*;
    let mut app = LauncherApp::new(
        vec![
            profile(EngineFamily::Chromium, WebsiteAppearance::Light),
            profile(EngineFamily::Firefox, WebsiteAppearance::Dark),
        ],
        true,
    )?;
    assert_eq!(app.active_view(), UiView::Runtime);
    assert_eq!(UiView::ALL.len(), 5);

    let mut actions = RecordedActions::default();
    app.apply_message_with_actions(InspectCache, &mut actions)?;
    for mode in [ChromeThemeMode::Dark, ChromeThemeMode::Light] {
        app.apply_message_with_actions(SetChromeThemeMode(mode), &mut actions)?;
        for view in UiView::ALL {
            app.apply_message_with_actions(SelectView(view), &mut actions)?;
            assert!(!view.label().trim().is_empty());
            let _ = app.view();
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
fn sun_moon_theme_toggle_and_keyboard_focus_work() -> TestResult {
    use LauncherMessage::*;
    let mut app = LauncherApp::new(Vec::new(), true)?;
    let expected = FocusTarget::ALL;
    assert_eq!(app.focus_order(), &expected);
    let mut actions = RecordedActions::default();
    for target in expected {
        assert!(!target.accessible_label().trim().is_empty());
        assert_eq!(app.focused_target(), target);
        app.apply_message_with_actions(FocusNext, &mut actions)?;
    }
    assert_eq!(app.focused_target(), FocusTarget::EnginePicker);
    for target in expected.into_iter().rev() {
        app.apply_message_with_actions(FocusPrevious, &mut actions)?;
        assert_eq!(app.focused_target(), target);
    }
    app.apply_message_with_actions(FocusNext, &mut actions)?;
    app.apply_message_with_actions(FocusNext, &mut actions)?;
    assert_eq!(app.focused_target(), FocusTarget::SwitchTheme);

    // Booted dark (System + host_dark=true): first click switches to Light, second to Dark.
    for (mode, focus_ring) in [
        (ChromeThemeMode::Light, "#5b4be0"),
        (ChromeThemeMode::Dark, "#b7adff"),
    ] {
        app.apply_message_with_actions(ActivateFocused, &mut actions)?;
        assert_eq!(app.chrome_theme().mode, mode);
        assert_eq!(app.focus_ring_hex(), focus_ring);
        assert!(contrast_ratio(app.focus_ring_hex(), &app.palette().surface_page)? >= 3.0);
    }
    Ok(())
}

#[test]
fn modular_setup_donate_and_state_helpers_work() -> TestResult {
    let mut setup = ModularSetupState::default();
    let initial = setup.total_estimated_bytes();
    assert!(setup.is_selected(InstallComponent::Cli));
    assert!(setup.is_selected(InstallComponent::Gui));
    assert!(setup.is_selected(InstallComponent::Chromium));
    assert!(!setup.is_selected(InstallComponent::Firefox));
    setup.toggle(InstallComponent::Firefox);
    assert_eq!(
        setup.total_estimated_bytes(),
        initial + InstallComponent::Firefox.estimated_bytes()
    );
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(2048), "2.0 KiB");
    assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
    assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
    assert!(
        !engine_label(EngineFamily::Chromium).is_empty()
            && !engine_label(EngineFamily::Firefox).is_empty()
    );
    let app_modes = [
        WebsiteAppearance::Dark,
        WebsiteAppearance::Light,
        WebsiteAppearance::FollowProfileDefault,
    ];
    let theme_modes = [
        ChromeThemeMode::Dark,
        ChromeThemeMode::Light,
        ChromeThemeMode::System,
    ];
    assert!(
        theme_modes
            .into_iter()
            .all(|m| !theme_mode_label(m).is_empty())
    );
    assert!(
        app_modes
            .into_iter()
            .all(|a| !appearance_label(a).is_empty())
    );
    assert!(
        CacheCategory::ALL
            .into_iter()
            .all(|c| !cache_category_label(c).is_empty())
    );

    let mut app = LauncherApp::new(Vec::new(), true)?;
    let mut actions = RecordedActions::default();
    app.apply_message_with_actions(LauncherMessage::ToggleDonate, &mut actions)?;
    assert!(app.show_donate());
    assert_eq!(app.active_view(), UiView::Donate);
    let _ = app.view();

    let info = support_info();
    assert_eq!(info.wallets.len(), 8);
    assert!(render_support_link("Docs", info.docs).contains(info.docs));
    let first = info.wallets.first().ok_or("Missing canonical wallet")?;
    assert!(render_wallet_line(first).contains(first.address));
    app.apply_message_with_actions(
        LauncherMessage::CopyWalletAddress {
            network: first.network.to_owned(),
            address: first.address.to_owned(),
        },
        &mut actions,
    )?;
    assert_eq!(app.copied_wallet_network(), Some(first.network));
    assert_eq!(app.last_status(), wallet_copied_status(first));
    assert_eq!(
        copy_button_label(first, true),
        format!("Copied {}", first.network)
    );
    assert!(
        app.apply_message_with_actions(
            LauncherMessage::CopyWalletAddress {
                network: "Unknown".into(),
                address: "invalid".into(),
            },
            &mut actions,
        )
        .is_err()
    );
    app.apply_message_with_actions(LauncherMessage::ToggleDonate, &mut actions)?;
    assert!(!app.show_donate());
    assert_eq!(app.active_view(), UiView::Runtime);
    Ok(())
}
