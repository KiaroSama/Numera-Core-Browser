//! Persisted desktop launcher preferences (`ui-prefs.json`): theme mode, font scale, sidebar, auto-stable.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use core_domain::ChromeThemeMode;
use serde::{Deserialize, Serialize};

pub const MIN_FONT_SCALE_PCT: u16 = 85;
pub const DEFAULT_FONT_SCALE_PCT: u16 = 100;
pub const MAX_FONT_SCALE_PCT: u16 = 130;
pub const FONT_SCALE_PRESETS: [u16; 4] = [85, 100, 115, 130];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPreferences {
    pub theme_mode: ChromeThemeMode,
    pub font_scale_pct: u16,
    pub sidebar_collapsed: bool,
    pub auto_stable: BTreeMap<String, bool>,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme_mode: ChromeThemeMode::System,
            font_scale_pct: DEFAULT_FONT_SCALE_PCT,
            sidebar_collapsed: false,
            auto_stable: BTreeMap::new(),
        }
    }
}

impl UiPreferences {
    #[must_use]
    pub fn clamped_scale_pct(&self) -> u16 {
        self.font_scale_pct
            .clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT)
    }

    #[must_use]
    pub fn scale_factor(&self) -> f32 {
        f32::from(self.clamped_scale_pct()) / 100.0
    }

    pub fn set_font_scale_pct(&mut self, pct: u16) {
        self.font_scale_pct = pct.clamp(MIN_FONT_SCALE_PCT, MAX_FONT_SCALE_PCT);
    }
}

/// Synchronously detect whether the host OS prefers a dark application theme.
/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
/// on Windows so frame 0 matches the system theme without waiting for an async callback.
#[must_use]
pub fn detect_host_dark_mode() -> bool {
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) =
            hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            && let Ok(apps_use_light) = key.get_value::<u32, _>("AppsUseLightTheme")
        {
            return apps_use_light == 0;
        }
        true
    }
    #[cfg(not(windows))]
    {
        if let Ok(gtk_theme) = std::env::var("GTK_THEME") {
            let lower = gtk_theme.to_ascii_lowercase();
            if lower.contains("light") {
                return false;
            }
            if lower.contains("dark") {
                return true;
            }
        }
        true
    }
}

/// Resolve the per-user app data directory for Numera Core Browser.
pub fn app_data_dir() -> PathBuf {
    fn absolute_env(name: &str) -> Option<PathBuf> {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }
    let base = if cfg!(windows) {
        absolute_env("LOCALAPPDATA").map(|path| path.join("NumeraCoreBrowser"))
    } else {
        absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|home| home.join(".local/share")))
            .map(|path| path.join("numera-core-browser"))
    };
    base.filter(|p| {
        p.is_absolute()
            && !p
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
    })
    .unwrap_or_else(|| std::env::temp_dir().join("numera-core-browser"))
}

pub fn prefs_path() -> PathBuf {
    app_data_dir().join("ui-prefs.json")
}

fn is_safe_prefs_path(path: &Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && path.file_name().is_some_and(|name| name == "ui-prefs.json")
}

pub fn load_prefs_from(path: &Path) -> UiPreferences {
    if !is_safe_prefs_path(path) {
        return UiPreferences::default();
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return UiPreferences::default();
    };
    let mut prefs: UiPreferences = serde_json::from_str(&raw).unwrap_or_default();
    prefs.font_scale_pct = prefs.clamped_scale_pct();
    prefs
}

pub fn save_prefs_to(path: &Path, prefs: &UiPreferences) -> std::io::Result<()> {
    if !is_safe_prefs_path(path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid preferences file path.",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut normalized = prefs.clone();
    normalized.font_scale_pct = normalized.clamped_scale_pct();
    let json = serde_json::to_vec_pretty(&normalized).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_and_clamping_work() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("numera-prefs-test-{}", std::process::id()));
        let path = dir.join("ui-prefs.json");
        let mut prefs = UiPreferences::default();
        prefs.set_font_scale_pct(200);
        assert_eq!(prefs.clamped_scale_pct(), MAX_FONT_SCALE_PCT);
        prefs.set_font_scale_pct(10);
        assert_eq!(prefs.clamped_scale_pct(), MIN_FONT_SCALE_PCT);
        prefs.set_font_scale_pct(115);
        prefs.theme_mode = ChromeThemeMode::Light;
        prefs.sidebar_collapsed = true;
        prefs.auto_stable.insert("firefox".into(), false);
        save_prefs_to(&path, &prefs)?;

        let loaded = load_prefs_from(&path);
        assert_eq!(loaded.font_scale_pct, 115);
        assert_eq!(loaded.theme_mode, ChromeThemeMode::Light);
        assert!(loaded.sidebar_collapsed);
        assert_eq!(loaded.auto_stable.get("firefox"), Some(&false));
        assert!((loaded.scale_factor() - 1.15).abs() < 0.001);

        assert!(!is_safe_prefs_path(Path::new("ui-prefs.json")));
        assert!(!is_safe_prefs_path(&dir.join("..").join("ui-prefs.json")));
        assert!(!is_safe_prefs_path(&dir.join("other.json")));
        assert!(save_prefs_to(&dir.join("other.json"), &prefs).is_err());
        assert_eq!(
            load_prefs_from(&dir.join("other.json")),
            UiPreferences::default()
        );

        fs::write(&path, b"{broken json")?;
        assert_eq!(load_prefs_from(&path), UiPreferences::default());
        assert!(app_data_dir().is_absolute());
        assert!(prefs_path().ends_with("ui-prefs.json"));
        let _ = detect_host_dark_mode();
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
