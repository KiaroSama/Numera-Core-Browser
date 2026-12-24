//! Data structures for effective identity resolution and host facts.

use std::collections::{BTreeMap, BTreeSet};

use core_contracts::{
    AudioProfileRequest, BatteryRequest, CoreError, GeolocationRequest, HttpClientHintsRequest,
    LineBreakStyle, MatchMediaRequest, MediaCodecsRequest, MediaDevicesMode, NetworkInfoRequest,
    ScreenOrientationRequest, ScreenPositionRequest, ScreenRequest, UserAgentClientHintsRequest,
    WebGlParamsRequest, WebRtcIpPolicy, WindowFrameConfig,
};
use core_domain::{DesktopOsProfile, EngineFamily, HostPlatform};
use serde::{Deserialize, Serialize};

use super::validation::invalid;
use crate::DerivationRevision;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldProvenance {
    RealHost,
    Configured,
    Derived,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenGeometry {
    pub screen_width: u32,
    pub screen_height: u32,
    pub avail_width: u32,
    pub avail_height: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub device_pixel_ratio: f64,
}

impl ScreenGeometry {
    pub fn validate(&self) -> Result<(), CoreError> {
        if !(320..=7680).contains(&self.screen_width)
            || !(240..=4320).contains(&self.screen_height)
            || !(1..=self.screen_width).contains(&self.avail_width)
            || !(1..=self.screen_height).contains(&self.avail_height)
            || !(1..=self.screen_width).contains(&self.viewport_width)
            || !(1..=self.screen_height).contains(&self.viewport_height)
            || !(0.5..=4.0).contains(&self.device_pixel_ratio)
        {
            return Err(invalid(
                "Screen, available area, viewport, or pixel ratio is out of bounds.",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackend {
    Direct3d11,
    Direct3d12,
    Vulkan,
    OpenGl,
    SwiftShader,
    SoftwareCpu,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicsBackendReport {
    pub backend: GraphicsBackend,
    pub vendor: String,
    pub renderer: String,
    pub hardware_accelerated: bool,
    pub fallback_reason: Option<String>,
}

impl GraphicsBackendReport {
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.hardware_accelerated {
            if self.fallback_reason.is_some()
                || matches!(
                    self.backend,
                    GraphicsBackend::SwiftShader
                        | GraphicsBackend::SoftwareCpu
                        | GraphicsBackend::Unknown
                )
            {
                return Err(invalid(
                    "A fallback or unknown graphics backend cannot claim hardware acceleration.",
                ));
            }
        } else if self
            .fallback_reason
            .as_deref()
            .is_none_or(|reason| reason.trim().is_empty())
        {
            return Err(invalid(
                "Graphics without hardware acceleration requires a fallback reason.",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineCapabilities {
    pub engine_family: EngineFamily,
    pub supported_surfaces: BTreeSet<String>,
}

impl EngineCapabilities {
    pub fn chromium_default() -> Self {
        Self::with_default_surfaces(EngineFamily::Chromium)
    }

    pub fn firefox_default() -> Self {
        Self::with_default_surfaces(EngineFamily::Firefox)
    }

    fn with_default_surfaces(engine_family: EngineFamily) -> Self {
        Self {
            engine_family,
            supported_surfaces: [
                "locale",
                "timezone",
                "desktop_os_profile",
                "screen_geometry",
                "user_agent",
                "graphics_report",
                "worker_consistency",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostFacts {
    pub host_platform: HostPlatform,
    pub default_language: String,
    pub default_timezone: String,
    pub graphics: GraphicsBackendReport,
}

impl HostFacts {
    pub fn for_current_host() -> Self {
        let host_platform = if cfg!(windows) {
            HostPlatform::WindowsX8664
        } else {
            HostPlatform::LinuxX8664
        };
        let default_language = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .filter_map(|locale| locale.split(['.', '@']).next().map(str::to_owned))
            .find(|locale| !locale.is_empty() && !matches!(locale.as_str(), "C" | "POSIX"))
            .map_or_else(|| "en-US".into(), |locale| locale.replace('_', "-"));
        let default_timezone = std::env::var("TZ")
            .ok()
            .filter(|zone| !zone.trim().is_empty())
            .unwrap_or_else(|| "UTC".into());
        Self {
            host_platform,
            default_language,
            default_timezone,
            graphics: GraphicsBackendReport {
                backend: GraphicsBackend::Unknown,
                vendor: String::new(),
                renderer: String::new(),
                hardware_accelerated: false,
                fallback_reason: Some("graphics_probe_not_attached_to_gpu_host".into()),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveIdentity {
    pub profile_seed_digest: String,
    pub derivation_revision: DerivationRevision,
    pub desktop_os_profile: DesktopOsProfile,
    pub language: String,
    pub timezone: String,
    pub user_agent: String,
    pub geometry: ScreenGeometry,
    pub hardware_concurrency: u32,
    pub device_memory_gib: u32,
    pub graphics: GraphicsBackendReport,
    pub provenance: BTreeMap<String, FieldProvenance>,
    pub derived_fingerprints: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geolocation: Option<GeolocationRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webrtc_policy: Option<WebRtcIpPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_allowlist: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_seed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_seed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webgl_vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webgl_renderer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webgl_max_texture_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_devices_mode: Option<MediaDevicesMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_voices: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_avail_offset: Option<ScreenPositionRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_outer: Option<ScreenRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_position: Option<ScreenPositionRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_touch_points: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ua_client_hints: Option<UserAgentClientHintsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_client_hints: Option<HttpClientHintsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webgl_params: Option<WebGlParamsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_profile: Option<AudioProfileRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_codecs: Option<MediaCodecsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<BatteryRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_info: Option<NetworkInfoRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_media: Option<MatchMediaRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_orientation: Option<ScreenOrientationRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webrtc_public_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_rects_seed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_ui_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webauthn_uvpaa: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_available: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_quota_mib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_break_style: Option<LineBreakStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji_fallback_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headless_window_frame: Option<WindowFrameConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry_disabled: Option<bool>,
}

/// Returns a cohesive OS font allowlist including dialog/form-control and Persian/Arabic coverage.
#[must_use]
pub fn cohesive_os_fonts(os: &str) -> &'static [&'static str] {
    match os.trim().to_ascii_lowercase().as_str() {
        "windows" => &[
            "Segoe UI",
            "Tahoma",
            "Microsoft Sans Serif",
            "Arial",
            "Calibri",
            "Consolas",
            "Times New Roman",
            "Courier New",
            "Segoe UI Symbol",
            "Segoe UI Emoji",
            "Vazirmatn",
            "Noto Sans Arabic",
        ],
        "macos" | "darwin" => &[
            "San Francisco",
            "SF Pro Text",
            "Helvetica Neue",
            "Helvetica",
            "Arial",
            "Menlo",
            "Times New Roman",
            "Apple Color Emoji",
            "Geeza Pro",
            "Vazirmatn",
            "Noto Sans Arabic",
        ],
        "ios" | "iphone" => &[
            "SF Pro Text",
            "SF Pro Display",
            "Helvetica Neue",
            "Helvetica",
            "Arial",
            "Menlo",
            "Apple Color Emoji",
            "Geeza Pro",
            "Noto Sans Arabic",
        ],
        "android" => &[
            "Roboto",
            "Droid Sans",
            "Noto Sans",
            "Noto Sans Mono",
            "Noto Color Emoji",
            "Noto Naskh Arabic",
            "Vazirmatn",
        ],
        _ => &[
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans",
            "Noto Sans Mono",
            "Noto Color Emoji",
            "Ubuntu",
            "Cantarell",
            "DejaVu Serif",
            "Noto Sans Arabic",
            "Vazirmatn",
        ],
    }
}
