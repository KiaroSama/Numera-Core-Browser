//! Typed IPC DTOs and snapshot builder for Numera Core Browser Tauri v2 shell.

use core_domain::{ChromeThemeMode, EngineFamily, WebsiteAppearance, support_info};
use serde::Serialize;

use crate::{
    CORE_VERSION, LauncherApp, OsFamilyFilter, UiView,
    actions_helpers::find_installed_engine_binary,
    persona::persona_profile,
    state::{cache_category_label, engine_label},
    theme::ResolvedChromeMode,
};

#[derive(Debug, Clone, Serialize)]
pub struct PersonaFingerprintDto {
    pub user_agent: String,
    pub navigator_platform: String,
    pub navigator_vendor: String,
    pub oscpu: String,
    pub ua_ch_platform: String,
    pub ua_ch_platform_version: String,
    pub ua_ch_model: Option<String>,
    pub hardware_concurrency: u32,
    pub device_memory_gb: u32,
    pub webgl_vendor: String,
    pub webgl_renderer: String,
    pub webgpu_vendor: String,
    pub webgpu_architecture: String,
    pub webgpu_description: String,
    pub system_ui_font: String,
    pub font_allowlist: String,
    pub speech_voices: String,
    pub color_gamut: String,
    pub dynamic_range: String,
    pub webauthn_uvpaa: bool,
    pub line_break: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DevicePresetDto {
    pub preset_id: String,
    pub display_name: String,
    pub os_family: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub avail_width: u32,
    pub avail_height: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub device_pixel_ratio: f64,
    pub max_touch_points: u8,
    pub pointer: String,
    pub hover: String,
    pub orientation: String,
    pub is_desktop: bool,
    pub emulation_note: Option<String>,
    pub fingerprint: PersonaFingerprintDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineInstallDto {
    pub family: String,
    pub display_name: String,
    pub version: String,
    pub installed: bool,
    pub binary_path: Option<String>,
    pub patch_count: usize,
    pub launch_mode_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileDto {
    pub profile_id: String,
    pub display_name: String,
    pub engine_family: String,
    pub device_preset_id: String,
    pub data_dir: String,
    pub website_appearance: String,
    pub identity_seed_commitment: String,
    pub active_session: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheCategoryDto {
    pub category: String,
    pub label: String,
    pub bytes: u64,
    pub file_count: u64,
    pub skipped_locked_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheReportDto {
    pub inspected: bool,
    pub total_bytes: u64,
    pub file_count: u64,
    pub skipped_locked_count: u64,
    pub categories: Vec<CacheCategoryDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateComponentDto {
    pub component: String,
    pub display_name: String,
    pub current_version: String,
    pub available_version: Option<String>,
    pub installed: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsDto {
    pub readiness: String,
    pub host_platform_display: String,
    pub js_platform: String,
    pub mcp_tool_count: usize,
    pub daemon_connected: bool,
    pub parity_surfaces: Vec<String>,
    pub chromium_path: Option<String>,
    pub firefox_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WalletDto {
    pub asset: String,
    pub network: String,
    pub address: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SupportDto {
    pub version: String,
    pub repository_url: String,
    pub releases_url: String,
    pub issues_url: String,
    pub docs_url: String,
    pub wallets: Vec<WalletDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSnapshotDto {
    pub version: String,
    pub view: String,
    pub theme_mode: String,
    pub resolved_theme: String,
    pub font_scale: f32,
    pub daemon_connected: bool,
    pub selected_os: String,
    pub selected_preset_id: String,
    pub portrait: bool,
    pub engines: Vec<EngineInstallDto>,
    pub presets: Vec<DevicePresetDto>,
    pub profiles: Vec<ProfileDto>,
    pub cache: CacheReportDto,
    pub updates: Vec<UpdateComponentDto>,
    pub tuf_spec_version: String,
    pub diagnostics: DiagnosticsDto,
    pub support: SupportDto,
    pub status_message: String,
}

pub(crate) fn os_to_str(os: OsFamilyFilter) -> &'static str {
    match os {
        OsFamilyFilter::Windows => "windows",
        OsFamilyFilter::Macos => "macos",
        OsFamilyFilter::Linux => "linux",
        OsFamilyFilter::Android => "android",
        OsFamilyFilter::Ios => "ios",
    }
}

pub(crate) fn parse_os(raw: &str) -> Result<OsFamilyFilter, String> {
    match raw {
        "windows" => Ok(OsFamilyFilter::Windows),
        "macos" => Ok(OsFamilyFilter::Macos),
        "linux" => Ok(OsFamilyFilter::Linux),
        "android" => Ok(OsFamilyFilter::Android),
        "ios" => Ok(OsFamilyFilter::Ios),
        _ => Err(format!("Unknown OS family: {raw}")),
    }
}

pub(crate) fn view_to_str(view: UiView) -> &'static str {
    match view {
        UiView::Runtime => "runtime",
        UiView::Updates => "updates",
        UiView::Cache => "cache",
        UiView::Diagnostics => "diagnostics",
        UiView::Donate => "donate",
    }
}

pub(crate) fn parse_view(raw: &str) -> Result<UiView, String> {
    match raw {
        "runtime" => Ok(UiView::Runtime),
        "updates" => Ok(UiView::Updates),
        "cache" => Ok(UiView::Cache),
        "diagnostics" => Ok(UiView::Diagnostics),
        "donate" => Ok(UiView::Donate),
        _ => Err(format!("Unknown view: {raw}")),
    }
}

fn build_presets() -> Vec<DevicePresetDto> {
    static CACHE: std::sync::OnceLock<Vec<DevicePresetDto>> = std::sync::OnceLock::new();
    CACHE.get_or_init(compute_presets).clone()
}

fn compute_presets() -> Vec<DevicePresetDto> {
    let Ok(catalog) = core_identity::builtin_catalog() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for preset in &catalog.presets {
        let os = match preset.preset_id.as_str() {
            id if id.contains("windows") => OsFamilyFilter::Windows,
            id if id.contains("macos") => OsFamilyFilter::Macos,
            id if id.contains("linux") => OsFamilyFilter::Linux,
            id if id.contains("android") => OsFamilyFilter::Android,
            _ => OsFamilyFilter::Ios,
        };
        let is_desktop = preset.device_mode == core_domain::DeviceMode::Desktop;
        let persona = persona_profile(os, &preset.preset_id, "159.0.8154.34");
        let emulation_note = match os {
            OsFamilyFilter::Ios => Some(
                "Simulates iPhone UA, layout, GPU, WebGPU, fonts, touch, and media queries on desktop Blink/Gecko (not Apple Safari/WebKit)."
                    .into(),
            ),
            OsFamilyFilter::Macos => Some(
                "Simulates macOS UA, platform, Apple GPU, WebGPU, CSS2 fonts, and WebAuthn signals on desktop Blink/Gecko."
                    .into(),
            ),
            _ => None,
        };
        let display_name = match preset.preset_id.as_str() {
            "iphone-16-pro-sim" => "iPhone 16 Pro".into(),
            "iphone-15-sim" => "iPhone 15".into(),
            _ => preset.display_name.clone(),
        };
        out.push(DevicePresetDto {
            preset_id: preset.preset_id.as_str().into(),
            display_name,
            os_family: os_to_str(os).into(),
            screen_width: preset.geometry.screen_width,
            screen_height: preset.geometry.screen_height,
            avail_width: preset.geometry.avail_width,
            avail_height: preset.geometry.avail_height,
            viewport_width: preset.geometry.viewport_width,
            viewport_height: preset.geometry.viewport_height,
            device_pixel_ratio: preset.geometry.device_pixel_ratio,
            max_touch_points: preset.interaction.max_touch_points,
            pointer: preset.interaction.pointer.as_css_keyword().into(),
            hover: preset.interaction.hover.as_css_keyword().into(),
            orientation: match preset.base_orientation {
                core_identity::DeviceOrientation::Portrait => "portrait".into(),
                core_identity::DeviceOrientation::Landscape => "landscape".into(),
            },
            is_desktop,
            emulation_note,
            fingerprint: PersonaFingerprintDto {
                user_agent: persona.chromium_ua,
                navigator_platform: preset.navigator_platform.clone(),
                navigator_vendor: persona.navigator_vendor.into(),
                oscpu: persona.firefox_oscpu,
                ua_ch_platform: persona.ua_platform.into(),
                ua_ch_platform_version: persona.ua_platform_version.into(),
                ua_ch_model: preset.ua_ch_model.clone(),
                hardware_concurrency: persona.hardware_concurrency,
                device_memory_gb: persona.device_memory_gb,
                webgl_vendor: persona.webgl_vendor.into(),
                webgl_renderer: persona.webgl_renderer.into(),
                webgpu_vendor: persona.webgpu_vendor.into(),
                webgpu_architecture: persona.webgpu_architecture.into(),
                webgpu_description: persona.webgpu_description.into(),
                system_ui_font: persona.system_ui_font.into(),
                font_allowlist: persona.font_allowlist.into(),
                speech_voices: persona.speech_voices.into(),
                color_gamut: persona.color_gamut.into(),
                dynamic_range: persona.dynamic_range.into(),
                webauthn_uvpaa: persona.webauthn_uvpaa,
                line_break: if os == OsFamilyFilter::Windows {
                    "CRLF".into()
                } else {
                    "LF".into()
                },
            },
        });
    }
    out
}

pub fn snapshot_from(app: &LauncherApp) -> AppSnapshotDto {
    let cr_bin = find_installed_engine_binary(EngineFamily::Chromium);
    let ff_bin = find_installed_engine_binary(EngineFamily::Firefox);
    let launch_mode_label = if app.device_sim().is_mobile() {
        "Mobile viewport".to_owned()
    } else {
        "Maximized desktop".to_owned()
    };
    let engines = vec![
        EngineInstallDto {
            family: "chromium".into(),
            display_name: engine_label(EngineFamily::Chromium).into(),
            version: "159.0.8154.34".into(),
            installed: cr_bin.is_some(),
            binary_path: cr_bin.as_ref().map(|p| p.display().to_string()),
            patch_count: 30,
            launch_mode_label: launch_mode_label.clone(),
        },
        EngineInstallDto {
            family: "firefox".into(),
            display_name: engine_label(EngineFamily::Firefox).into(),
            version: "161.0".into(),
            installed: ff_bin.is_some(),
            binary_path: ff_bin.as_ref().map(|p| p.display().to_string()),
            patch_count: 32,
            launch_mode_label,
        },
    ];
    let profiles = app
        .profiles()
        .iter()
        .map(|p| ProfileDto {
            profile_id: p.profile_id.to_string(),
            display_name: p.display_name.clone(),
            engine_family: match p.engine_family {
                EngineFamily::Chromium => "chromium".into(),
                EngineFamily::Firefox => "firefox".into(),
            },
            device_preset_id: p.device_preset_id.clone(),
            data_dir: p.data_dir.display().to_string(),
            website_appearance: match p.website_appearance {
                WebsiteAppearance::FollowProfileDefault => "follow_profile_default".into(),
                WebsiteAppearance::Light => "light".into(),
                WebsiteAppearance::Dark => "dark".into(),
            },
            identity_seed_commitment: p.identity_seed_commitment.clone(),
            active_session: p.active_session,
        })
        .collect();
    let cache = app
        .cache_panel()
        .report
        .as_ref()
        .map(|r| CacheReportDto {
            inspected: true,
            total_bytes: r.total_bytes,
            file_count: r.file_count,
            skipped_locked_count: r.skipped_locked_count,
            categories: r
                .categories
                .iter()
                .map(|c| CacheCategoryDto {
                    category: format!("{:?}", c.category),
                    label: cache_category_label(c.category).into(),
                    bytes: c.bytes,
                    file_count: c.file_count,
                    skipped_locked_count: c.skipped_locked_count,
                })
                .collect(),
        })
        .unwrap_or(CacheReportDto {
            inspected: false,
            total_bytes: 0,
            file_count: 0,
            skipped_locked_count: 0,
            categories: Vec::new(),
        });
    let updates = app
        .update_panel()
        .components
        .iter()
        .map(|u| {
            let installed = match u.component {
                core_updater::UpdateComponent::Core => true,
                core_updater::UpdateComponent::Chromium => cr_bin.is_some(),
                core_updater::UpdateComponent::Firefox => ff_bin.is_some(),
            };
            let current_version = if u.installed_version.is_empty() && installed {
                match u.component {
                    core_updater::UpdateComponent::Core => CORE_VERSION.into(),
                    core_updater::UpdateComponent::Chromium => "159.0.8154.34".into(),
                    core_updater::UpdateComponent::Firefox => "161.0".into(),
                }
            } else {
                u.installed_version.clone()
            };
            UpdateComponentDto {
                component: u.component.as_str().into(),
                display_name: match u.component {
                    core_updater::UpdateComponent::Core => "Numera Core".into(),
                    core_updater::UpdateComponent::Chromium => "Numera Chromium".into(),
                    core_updater::UpdateComponent::Firefox => "Numera Firefox".into(),
                },
                current_version,
                available_version: u.available_version.clone(),
                installed,
                status: u.status_message.clone(),
            }
        })
        .collect();
    let info = support_info();
    let support = SupportDto {
        version: CORE_VERSION.into(),
        repository_url: info.repository.into(),
        releases_url: info.releases.into(),
        issues_url: info.issues.into(),
        docs_url: info.docs.into(),
        wallets: info
            .wallets
            .iter()
            .map(|w| WalletDto {
                asset: w.currency.into(),
                network: w.network.into(),
                address: w.address.into(),
            })
            .collect(),
    };
    let host_platform_display = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "Windows x64"
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "Windows ARM64"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "Linux ARM64"
    } else {
        "Linux x64"
    };
    let js_platform = if cfg!(windows) {
        "Win32"
    } else {
        "Linux x86_64"
    };
    AppSnapshotDto {
        version: CORE_VERSION.into(),
        view: view_to_str(app.active_view()).into(),
        theme_mode: match app.chrome_theme().mode {
            ChromeThemeMode::System => "system".into(),
            ChromeThemeMode::Dark => "dark".into(),
            ChromeThemeMode::Light => "light".into(),
        },
        resolved_theme: match app.palette().resolved_mode {
            ResolvedChromeMode::Dark => "dark".into(),
            ResolvedChromeMode::Light => "light".into(),
        },
        font_scale: f32::from(app.font_scale_pct()) / 100.0,
        daemon_connected: app.daemon_connected(),
        selected_os: os_to_str(app.device_sim().os_family).into(),
        selected_preset_id: app.device_sim().preset_id.clone(),
        portrait: app.device_sim().portrait,
        engines,
        presets: build_presets(),
        profiles,
        cache,
        updates,
        tuf_spec_version: "v1.0.37".into(),
        diagnostics: DiagnosticsDto {
            readiness: if cr_bin.is_some() || ff_bin.is_some() {
                "ready".into()
            } else {
                "engines_missing".into()
            },
            host_platform_display: host_platform_display.into(),
            js_platform: js_platform.into(),
            mcp_tool_count: 35,
            daemon_connected: app.daemon_connected(),
            parity_surfaces: vec![
                "UA & Client Hints".into(),
                "WebGL & WebGPU".into(),
                "CSS2 System Fonts".into(),
                "MQ4 Pointer/Hover".into(),
                "Canvas/Audio Seed".into(),
                "Timezone & Locale".into(),
                "Speech Voices".into(),
                "WebAuthn UVPAA".into(),
                "Touch & DPR".into(),
                "Line Break EOL".into(),
            ],
            chromium_path: cr_bin.map(|p| p.display().to_string()),
            firefox_path: ff_bin.map(|p| p.display().to_string()),
        },
        support,
        status_message: app.last_status().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_os_and_view_roundtrip_and_reject_unknown() {
        for os in OsFamilyFilter::ALL {
            assert_eq!(parse_os(os_to_str(os)).ok(), Some(os));
        }
        assert!(parse_os("solaris").is_err());

        for view in UiView::ALL {
            assert_eq!(parse_view(view_to_str(view)).ok(), Some(view));
        }
        assert!(parse_view("settings").is_err());
    }

    #[test]
    fn build_presets_includes_apple_and_desktop_personas() {
        let presets = build_presets();
        assert!(!presets.is_empty());
        assert!(presets.iter().any(|p| p.os_family == "macos"));
        assert!(presets.iter().any(|p| p.os_family == "ios"));
        assert!(
            presets
                .iter()
                .any(|p| p.os_family == "windows" && p.is_desktop)
        );
        let ios = presets.iter().find(|p| p.os_family == "ios");
        assert!(ios.is_some_and(|p| p.fingerprint.navigator_vendor == "Apple Computer, Inc."));
    }

    #[test]
    fn snapshot_from_populates_sections() -> Result<(), core_contracts::CoreError> {
        let app = LauncherApp::new(Vec::new(), true)?;
        let snap = snapshot_from(&app);
        assert_eq!(snap.version, CORE_VERSION);
        assert_eq!(snap.engines.len(), 2);
        assert_eq!(snap.engines[0].display_name, "Numera Chromium");
        assert_eq!(snap.engines[1].display_name, "Numera Firefox");
        assert_eq!(snap.updates.len(), 3);
        for item in &snap.updates {
            if item.installed {
                assert!(
                    !item.current_version.is_empty(),
                    "installed component {} must have a concrete current_version",
                    item.component
                );
            }
        }
        assert_eq!(snap.support.wallets.len(), 8);
        assert_eq!(snap.support.repository_url, support_info().repository);
        Ok(())
    }
}
