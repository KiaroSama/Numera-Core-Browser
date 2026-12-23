//! UI navigation, locale, focus order, modular setup, cache state, and RTL helpers.

use core_contracts::{CacheCategory, CacheInspectionReport, CachePurgeReport, CoreError};
use core_domain::{ChromeThemeMode, EngineFamily, ErrorCode, RetryHint, WebsiteAppearance};

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLocale {
    EnglishLtr,
    PersianRtl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiView {
    #[default]
    Profiles,
    Updates,
    Cache,
    Diagnostics,
    Donate,
}

impl UiView {
    pub const ALL: [Self; 5] = [
        Self::Profiles,
        Self::Updates,
        Self::Cache,
        Self::Diagnostics,
        Self::Donate,
    ];

    pub fn label(&self, locale: UiLocale) -> &'static str {
        match self {
            Self::Profiles => translate(locale, "Profiles", "\u{200f}\u{2067}پروفایل‌ها\u{2069}"),
            Self::Updates => translate(locale, "Updates", "\u{200f}\u{2067}به‌روزرسانی‌ها\u{2069}"),
            Self::Cache => translate(
                locale,
                "Storage & Cache",
                "\u{200f}\u{2067}حافظه و کش\u{2069}",
            ),
            Self::Diagnostics => {
                translate(locale, "Diagnostics", "\u{200f}\u{2067}عیب‌یابی\u{2069}")
            }
            Self::Donate => translate(
                locale,
                "Support & Donate",
                "\u{200f}\u{2067}حمایت و دونیت\u{2069}",
            ),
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

    pub fn accessible_label(&self, locale: UiLocale) -> &'static str {
        match self {
            Self::EnginePicker => translate(
                locale,
                "Switch engine",
                "\u{200f}\u{2067}تغییر موتور مرورگر\u{2069}",
            ),
            Self::LaunchProfile => translate(
                locale,
                "Launch profile",
                "\u{200f}\u{2067}اجرای پروفایل\u{2069}",
            ),
            Self::SwitchTheme => translate(
                locale,
                "Switch launcher theme",
                "\u{200f}\u{2067}تغییر پوستهٔ برنامه\u{2069}",
            ),
            Self::CheckUpdates => translate(
                locale,
                "Check for updates",
                "\u{200f}\u{2067}بررسی به‌روزرسانی\u{2069}",
            ),
            Self::InspectCache => {
                translate(locale, "Scan cache", "\u{200f}\u{2067}اسکن کش\u{2069}")
            }
            Self::ExportDiagnostics => translate(
                locale,
                "Save diagnostics",
                "\u{200f}\u{2067}ذخیرهٔ گزارش عیب‌یابی\u{2069}",
            ),
            Self::ToggleDonate => translate(
                locale,
                "Support & Donate",
                "\u{200f}\u{2067}حمایت و دونیت\u{2069}",
            ),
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

    pub fn label(&self, locale: UiLocale) -> &'static str {
        match self {
            Self::Cli => translate(
                locale,
                "CLI runtime",
                "\u{200f}\u{2067}ابزار خط فرمان\u{2069}",
            ),
            Self::Gui => translate(locale, "Desktop GUI", "\u{200f}\u{2067}رابط دسکتاپ\u{2069}"),
            Self::Chromium => translate(
                locale,
                "Chromium engine",
                "\u{200f}\u{2067}موتور \u{2066}Chromium\u{2069}\u{2069}",
            ),
            Self::Firefox => translate(
                locale,
                "Firefox engine",
                "\u{200f}\u{2067}موتور \u{2066}Firefox\u{2069}\u{2069}",
            ),
        }
    }

    pub fn description(&self, locale: UiLocale) -> &'static str {
        match self {
            Self::Cli => translate(
                locale,
                "Daemon, CLI commands, and local MCP server.",
                "\u{200f}\u{2067}سرویس مرکزی، دستورات خط فرمان و سرور \u{2066}MCP\u{2069} محلی.\u{2069}",
            ),
            Self::Gui => translate(
                locale,
                "Native Ink-Violet launcher window.",
                "\u{200f}\u{2067}پنجرهٔ بومی لانچر با پوستهٔ بنفش.\u{2069}",
            ),
            Self::Chromium => translate(
                locale,
                "Optional Chromium engine download.",
                "\u{200f}\u{2067}دانلود اختیاری موتور \u{2066}Chromium\u{2069}.\u{2069}",
            ),
            Self::Firefox => translate(
                locale,
                "Optional Firefox engine download.",
                "\u{200f}\u{2067}دانلود اختیاری موتور \u{2066}Firefox\u{2069}.\u{2069}",
            ),
        }
    }

    /// Truthful rough download size estimate in bytes until a manifest is fetched.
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
    pub fn is_selected(&self, component: InstallComponent) -> bool {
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

pub fn cache_category_label(locale: UiLocale, category: CacheCategory) -> &'static str {
    match category {
        CacheCategory::StagedOldPackages => translate(
            locale,
            "Old Packages",
            "\u{200f}\u{2067}بسته‌های قدیمی\u{2069}",
        ),
        CacheCategory::StaleDownloads => translate(
            locale,
            "Stale Downloads",
            "\u{200f}\u{2067}دانلودهای مانده\u{2069}",
        ),
        CacheCategory::TempScratch => translate(
            locale,
            "Temp Scratch",
            "\u{200f}\u{2067}فایل‌های موقت\u{2069}",
        ),
        CacheCategory::OldLogs => {
            translate(locale, "Old Logs", "\u{200f}\u{2067}گزارش‌های قدیمی\u{2069}")
        }
        CacheCategory::OrphanedSnapshots => translate(
            locale,
            "Orphaned Snapshots",
            "\u{200f}\u{2067}اسنپ‌شات‌های بی‌صاحب\u{2069}",
        ),
    }
}

pub fn format_rtl_isolated(persian_label: &str, technical_value: &str) -> String {
    format!("\u{200f}\u{2067}{persian_label} \u{2066}{technical_value}\u{2069}\u{2069}")
}

pub fn translate(locale: UiLocale, english: &'static str, persian: &'static str) -> &'static str {
    match locale {
        UiLocale::EnglishLtr => english,
        UiLocale::PersianRtl => persian,
    }
}

pub fn engine_label(engine: EngineFamily) -> &'static str {
    match engine {
        EngineFamily::Chromium => "Chromium",
        EngineFamily::Firefox => "Firefox",
    }
}

pub fn theme_mode_label(locale: UiLocale, mode: ChromeThemeMode) -> &'static str {
    match mode {
        ChromeThemeMode::Dark => translate(locale, "Dark", "\u{200f}\u{2067}تاریک\u{2069}"),
        ChromeThemeMode::Light => translate(locale, "Light", "\u{200f}\u{2067}روشن\u{2069}"),
        ChromeThemeMode::System => translate(locale, "System", "\u{200f}\u{2067}سیستم\u{2069}"),
    }
}

pub fn appearance_label(locale: UiLocale, appearance: WebsiteAppearance) -> &'static str {
    match appearance {
        WebsiteAppearance::Light => {
            translate(locale, "Site: Light", "\u{200f}\u{2067}سایت: روشن\u{2069}")
        }
        WebsiteAppearance::Dark => {
            translate(locale, "Site: Dark", "\u{200f}\u{2067}سایت: تاریک\u{2069}")
        }
        WebsiteAppearance::FollowProfileDefault => translate(
            locale,
            "Site: Profile default",
            "\u{200f}\u{2067}سایت: پیش‌فرض پروفایل\u{2069}",
        ),
    }
}

pub fn truncate_commitment(commitment: &str) -> String {
    let trimmed = commitment.trim();
    if trimmed.is_empty() {
        return "none".into();
    }
    let count = trimmed.chars().count();
    if count <= 12 {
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
