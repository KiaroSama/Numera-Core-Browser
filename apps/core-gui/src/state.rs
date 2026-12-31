//! English-only UI navigation, focus order, modular setup, and cache panel state.

use core_contracts::{CacheCategory, CacheInspectionReport, CachePurgeReport, CoreError};
use core_domain::{ChromeThemeMode, EngineFamily, ErrorCode, RetryHint, WebsiteAppearance};

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// OS families shown in the Runtime view's built-in Device & OS Simulation bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OsFamilyFilter {
    #[default]
    Windows,
    Linux,
    Macos,
    Android,
    Ios,
}

impl OsFamilyFilter {
    pub const ALL: [Self; 5] = [
        Self::Windows,
        Self::Linux,
        Self::Macos,
        Self::Android,
        Self::Ios,
    ];

    pub const fn as_key(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Macos => "macOS",
            Self::Android => "Android",
            Self::Ios => "iPhone (iOS)",
        }
    }
}

/// Active Device & OS Simulation selection shared between Runtime UI and browser launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSimState {
    pub os_family: OsFamilyFilter,
    pub preset_id: String,
    pub portrait: bool,
}

impl Default for DeviceSimState {
    fn default() -> Self {
        Self {
            os_family: OsFamilyFilter::Windows,
            preset_id: "desktop-windows-1080p".to_owned(),
            portrait: false,
        }
    }
}

impl DeviceSimState {
    pub fn select_os(&mut self, os: OsFamilyFilter) {
        self.os_family = os;
        let (preset, portrait) = match os {
            OsFamilyFilter::Windows => ("desktop-windows-1080p", false),
            OsFamilyFilter::Linux => ("desktop-linux-1080p", false),
            OsFamilyFilter::Macos => ("desktop-macos-1440p", false),
            OsFamilyFilter::Android => ("android-pixel-9", true),
            OsFamilyFilter::Ios => ("iphone-16-pro-sim", true),
        };
        self.preset_id = preset.to_owned();
        self.portrait = portrait;
    }

    pub fn select_preset(&mut self, preset_id: String) {
        self.portrait = preset_id.starts_with("android-") || preset_id.starts_with("iphone-");
        self.preset_id = preset_id;
    }

    pub fn toggle_orientation(&mut self) {
        self.portrait = !self.portrait;
    }

    pub fn is_mobile(&self) -> bool {
        matches!(
            self.os_family,
            OsFamilyFilter::Android | OsFamilyFilter::Ios
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiView {
    #[default]
    Runtime,
    Updates,
    Cache,
    Diagnostics,
    Donate,
}

impl UiView {
    pub const ALL: [Self; 5] = [
        Self::Runtime,
        Self::Updates,
        Self::Cache,
        Self::Diagnostics,
        Self::Donate,
    ];

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Runtime => "Runtime",
            Self::Updates => "Engines & Updates",
            Self::Cache => "Storage & Cache",
            Self::Diagnostics => "Diagnostics",
            Self::Donate => "Support & Donate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    EnginePicker,
    LaunchProfile,
    SwitchTheme,
    CheckUpdates,
    InspectCache,
    ExportDiagnostics,
    ToggleDonate,
}

impl FocusTarget {
    pub const ALL: [Self; 7] = [
        Self::EnginePicker,
        Self::LaunchProfile,
        Self::SwitchTheme,
        Self::CheckUpdates,
        Self::InspectCache,
        Self::ExportDiagnostics,
        Self::ToggleDonate,
    ];

    pub const fn accessible_label(&self) -> &'static str {
        match self {
            Self::EnginePicker => "Switch device or engine",
            Self::LaunchProfile => "Launch browser engine",
            Self::SwitchTheme => "Toggle light or dark theme",
            Self::CheckUpdates => "Check for updates",
            Self::InspectCache => "Scan cache",
            Self::ExportDiagnostics => "Export diagnostics",
            Self::ToggleDonate => "Support & Donate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallComponent {
    Cli,
    Gui,
    Chromium,
    Firefox,
}

impl InstallComponent {
    pub const ALL: [Self; 4] = [Self::Cli, Self::Gui, Self::Chromium, Self::Firefox];

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Cli => "CLI runtime",
            Self::Gui => "Desktop GUI",
            Self::Chromium => "Numera Chromium engine",
            Self::Firefox => "Numera Firefox engine",
        }
    }

    pub const fn description(&self) -> &'static str {
        match self {
            Self::Cli => "Daemon, multi-call CLI commands, and local MCP server.",
            Self::Gui => "Desktop runtime console with bundled fonts.",
            Self::Chromium => "Optional Numera Chromium runtime package.",
            Self::Firefox => "Optional Numera Firefox runtime package.",
        }
    }

    /// Rough download size estimate in bytes until a verified manifest is fetched.
    pub const fn estimated_bytes(&self) -> u64 {
        const MIB: u64 = 1024 * 1024;
        match self {
            Self::Cli => 18 * MIB,
            Self::Gui => 26 * MIB,
            Self::Chromium => 210 * MIB,
            Self::Firefox => 145 * MIB,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModularSetupState {
    pub cli: bool,
    pub gui: bool,
    pub chromium: bool,
    pub firefox: bool,
}

impl Default for ModularSetupState {
    fn default() -> Self {
        Self {
            cli: true,
            gui: true,
            chromium: true,
            firefox: false,
        }
    }
}

impl ModularSetupState {
    /// Detect currently installed CLI, GUI, Chromium, and Firefox components on disk.
    #[must_use]
    pub fn detect_installed() -> Self {
        Self {
            cli: crate::managed_daemon::find_sibling_cli().is_some(),
            gui: true,
            chromium: crate::actions_helpers::find_installed_engine_binary(EngineFamily::Chromium)
                .is_some(),
            firefox: crate::actions_helpers::find_installed_engine_binary(EngineFamily::Firefox)
                .is_some(),
        }
    }

    pub const fn is_selected(&self, component: InstallComponent) -> bool {
        match component {
            InstallComponent::Cli => self.cli,
            InstallComponent::Gui => self.gui,
            InstallComponent::Chromium => self.chromium,
            InstallComponent::Firefox => self.firefox,
        }
    }

    pub fn toggle(&mut self, component: InstallComponent) {
        match component {
            InstallComponent::Cli => self.cli = !self.cli,
            InstallComponent::Gui => self.gui = !self.gui,
            InstallComponent::Chromium => self.chromium = !self.chromium,
            InstallComponent::Firefox => self.firefox = !self.firefox,
        }
    }

    pub fn total_estimated_bytes(&self) -> u64 {
        InstallComponent::ALL
            .into_iter()
            .filter(|component| self.is_selected(*component))
            .map(|component| component.estimated_bytes())
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CachePanelState {
    pub report: Option<CacheInspectionReport>,
    pub last_purge: Option<CachePurgeReport>,
    pub status_message: String,
}

pub const fn cache_category_label(category: CacheCategory) -> &'static str {
    match category {
        CacheCategory::StagedOldPackages => "Old Versions",
        CacheCategory::StaleDownloads => "Stale Downloads",
        CacheCategory::TempScratch => "Temp",
        CacheCategory::OldLogs => "Logs",
        CacheCategory::OrphanedSnapshots => "Staged Updates",
    }
}

pub const fn engine_label(engine: EngineFamily) -> &'static str {
    match engine {
        EngineFamily::Chromium => "Numera Chromium",
        EngineFamily::Firefox => "Numera Firefox",
    }
}

pub const fn theme_mode_label(mode: ChromeThemeMode) -> &'static str {
    match mode {
        ChromeThemeMode::Dark => "Dark",
        ChromeThemeMode::Light => "Light",
        ChromeThemeMode::System => "System",
    }
}

pub const fn appearance_label(appearance: WebsiteAppearance) -> &'static str {
    match appearance {
        WebsiteAppearance::Light => "Site: Light",
        WebsiteAppearance::Dark => "Site: Dark",
        WebsiteAppearance::FollowProfileDefault => "Site: Profile default",
    }
}

pub fn truncate_commitment(commitment: &str) -> String {
    let trimmed = commitment.trim();
    if trimmed.is_empty() {
        return "none".into();
    }
    if trimmed.chars().count() <= 12 {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(12).collect();
        format!("{prefix}…")
    }
}

pub(crate) fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_enums_device_sim_and_setup_helpers_work() {
        for os in OsFamilyFilter::ALL {
            assert!(!os.as_key().is_empty());
            assert!(!os.label().is_empty());
        }
        let mut sim = DeviceSimState::default();
        assert!(!sim.is_mobile());
        sim.select_os(OsFamilyFilter::Linux);
        assert_eq!(sim.preset_id, "desktop-linux-1080p");
        sim.select_os(OsFamilyFilter::Macos);
        assert_eq!(sim.preset_id, "desktop-macos-1440p");
        sim.select_os(OsFamilyFilter::Android);
        assert!(sim.is_mobile() && sim.portrait);
        sim.select_os(OsFamilyFilter::Ios);
        assert!(sim.is_mobile() && sim.portrait);
        sim.select_os(OsFamilyFilter::Windows);
        assert!(!sim.is_mobile() && !sim.portrait);
        sim.select_preset("iphone-15-sim".into());
        assert!(sim.portrait);
        sim.toggle_orientation();
        assert!(!sim.portrait);

        for comp in InstallComponent::ALL {
            assert!(!comp.label().is_empty());
            assert!(!comp.description().is_empty());
            assert!(comp.estimated_bytes() > 0);
        }
        let mut setup = ModularSetupState::detect_installed();
        setup.toggle(InstallComponent::Cli);
        setup.toggle(InstallComponent::Gui);
        setup.toggle(InstallComponent::Chromium);
        setup.toggle(InstallComponent::Firefox);
        let _ = setup.total_estimated_bytes();

        for view in UiView::ALL {
            assert!(!view.label().is_empty());
        }
        for target in FocusTarget::ALL {
            assert!(!target.accessible_label().is_empty());
        }
        assert_eq!(truncate_commitment("  "), "none");
        assert_eq!(truncate_commitment("abcd"), "abcd");
        assert_eq!(truncate_commitment("0123456789abcdef"), "0123456789ab…");
    }
}
