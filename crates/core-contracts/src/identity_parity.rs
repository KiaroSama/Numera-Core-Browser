//! Additive v0.5.0 identity parity request types and validation.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Optional HTTP client hint and `Accept-Language` header overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HttpClientHintsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sec_ch_ua: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sec_ch_ua_mobile: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sec_ch_ua_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sec_ch_ua_full_version_list: Option<String>,
}

/// Optional WebGL parameter and extension allowlist overrides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WebGlParamsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_viewport_dims: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_anisotropy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_precision_high_float: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions_allowlist: Option<Vec<String>>,
}

/// Optional Web Audio output profile overrides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioProfileRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_count: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_latency_ms: Option<f64>,
}

/// Optional media codec capability toggles for `canPlayType` / `isTypeSupported`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MediaCodecsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h264: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vp9: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub av1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aac: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opus: Option<bool>,
}

/// Optional Battery Status API overrides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatteryRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging_time_secs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discharging_time_secs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
}

/// Optional Network Information API overrides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NetworkInfoRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downlink_mbps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_data: Option<bool>,
}

/// Optional CSS `matchMedia` environment preference overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MatchMediaRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_gamut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduced_motion: Option<String>,
}

/// Optional `screen.orientation` and `devicePixelRatio` overrides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenOrientationRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_pixel_ratio: Option<f64>,
}

/// Rejects control chars, CR/LF header injection, and Unicode line/paragraph separators.
fn header_text(name: &str, value: &str, max: usize) -> Result<(), String> {
    let len = value.chars().count();
    let bad = |c: char| c.is_control() || matches!(c, '\r' | '\n' | '\u{2028}' | '\u{2029}');
    if len == 0 || len > max || value.chars().any(bad) {
        return Err(format!("{name} is invalid."));
    }
    Ok(())
}

fn check_enum(name: &str, value: &Option<String>, allowed: &[&str]) -> Result<(), String> {
    if let Some(v) = value
        && !allowed.contains(&v.as_str())
    {
        return Err(format!("{name} is invalid."));
    }
    Ok(())
}

fn finite_range(name: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if !value.is_finite() || value < low || value > high {
        return Err(format!("{name} is out of range."));
    }
    Ok(())
}

/// Validates additive v0.5.0 parity fields on an `IdentityRequest`.
pub(crate) fn validate_parity_fields(
    http_client_hints: &Option<HttpClientHintsRequest>,
    webgl_params: &Option<WebGlParamsRequest>,
    audio_profile: &Option<AudioProfileRequest>,
    battery: &Option<BatteryRequest>,
    network_info: &Option<NetworkInfoRequest>,
    match_media: &Option<MatchMediaRequest>,
    screen_orientation: &Option<ScreenOrientationRequest>,
) -> Result<(), String> {
    if let Some(h) = http_client_hints {
        for (name, value, max) in [
            ("http_client_hints.accept_language", &h.accept_language, 256),
            ("http_client_hints.sec_ch_ua", &h.sec_ch_ua, 512),
            (
                "http_client_hints.sec_ch_ua_platform",
                &h.sec_ch_ua_platform,
                128,
            ),
            (
                "http_client_hints.sec_ch_ua_full_version_list",
                &h.sec_ch_ua_full_version_list,
                512,
            ),
        ] {
            if let Some(v) = value {
                header_text(name, v, max)?;
            }
        }
    }
    if let Some(w) = webgl_params {
        if let Some([width, height]) = w.max_viewport_dims
            && (!(1..=65_536).contains(&width) || !(1..=65_536).contains(&height))
        {
            return Err("webgl_params.max_viewport_dims is out of range.".into());
        }
        if let Some(aniso) = w.max_anisotropy {
            finite_range("webgl_params.max_anisotropy", aniso, 1.0, 64.0)?;
        }
        if let Some(prec) = w.shader_precision_high_float
            && !(1..=64).contains(&prec)
        {
            return Err("webgl_params.shader_precision_high_float is out of range.".into());
        }
        if let Some(exts) = &w.extensions_allowlist {
            if exts.len() > 128 {
                return Err("webgl_params.extensions_allowlist has too many entries.".into());
            }
            for ext in exts {
                header_text("webgl_params.extensions_allowlist", ext, 128)?;
                if ext.contains([',', ';']) {
                    return Err("webgl_params.extensions_allowlist entry is invalid.".into());
                }
            }
        }
    }
    if let Some(a) = audio_profile {
        if let Some(rate) = a.sample_rate
            && !(8_000..=192_000).contains(&rate)
        {
            return Err("audio_profile.sample_rate is out of range.".into());
        }
        if let Some(ch) = a.channel_count
            && !(1..=8).contains(&ch)
        {
            return Err("audio_profile.channel_count is out of range.".into());
        }
        if let Some(lat) = a.base_latency_ms {
            finite_range("audio_profile.base_latency_ms", lat, 0.0, 10_000.0)?;
        }
    }
    if let Some(b) = battery {
        if let Some(t) = b.charging_time_secs
            && (!t.is_finite() || t < 0.0)
        {
            return Err("battery.charging_time_secs is out of range.".into());
        }
        if let Some(t) = b.discharging_time_secs
            && (!t.is_finite() || t < 0.0)
        {
            return Err("battery.discharging_time_secs is out of range.".into());
        }
        if let Some(level) = b.level {
            finite_range("battery.level", level, 0.0, 1.0)?;
        }
    }
    if let Some(n) = network_info {
        check_enum(
            "network_info.effective_type",
            &n.effective_type,
            &["slow-2g", "2g", "3g", "4g"],
        )?;
        if let Some(dl) = n.downlink_mbps {
            finite_range("network_info.downlink_mbps", dl, 0.0, 10_000.0)?;
        }
        if let Some(rtt) = n.rtt_ms
            && rtt > 60_000
        {
            return Err("network_info.rtt_ms is out of range.".into());
        }
    }
    if let Some(m) = match_media {
        check_enum(
            "match_media.color_scheme",
            &m.color_scheme,
            &["dark", "light", "no-preference"],
        )?;
        check_enum(
            "match_media.pointer",
            &m.pointer,
            &["none", "coarse", "fine"],
        )?;
        check_enum("match_media.hover", &m.hover, &["none", "hover"])?;
        check_enum(
            "match_media.color_gamut",
            &m.color_gamut,
            &["srgb", "p3", "rec2020"],
        )?;
        check_enum(
            "match_media.dynamic_range",
            &m.dynamic_range,
            &["standard", "high"],
        )?;
        check_enum(
            "match_media.reduced_motion",
            &m.reduced_motion,
            &["reduce", "no-preference"],
        )?;
    }
    if let Some(s) = screen_orientation {
        check_enum(
            "screen_orientation.orientation_type",
            &s.orientation_type,
            &[
                "portrait-primary",
                "portrait-secondary",
                "landscape-primary",
                "landscape-secondary",
            ],
        )?;
        if let Some(angle) = s.angle
            && !matches!(angle, 0 | 90 | 180 | 270)
        {
            return Err("screen_orientation.angle is invalid.".into());
        }
        if let Some(dpr) = s.device_pixel_ratio {
            finite_range("screen_orientation.device_pixel_ratio", dpr, 0.5, 5.0)?;
        }
    }
    Ok(())
}

/// Line-ending style exposed by cross-OS `native-line-break` persona parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineBreakStyle {
    Lf,
    Crlf,
}

/// Optional claimed outer chrome insets and screen bounds in headless/virtual-display mode.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowFrameConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inset_top_px: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inset_side_px: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inset_bottom_px: Option<u16>,
}

/// Validates additive v0.5.0 extended 4-browser parity fields on an `IdentityRequest`.
pub(crate) fn validate_extended_parity_fields(
    webrtc_public_ip: Option<&str>,
    system_ui_font: Option<&str>,
    storage_quota_mib: Option<u32>,
) -> Result<(), String> {
    if let Some(ip_str) = webrtc_public_ip {
        header_text("webrtc_public_ip", ip_str, 64)?;
        let ip = ip_str
            .parse::<std::net::IpAddr>()
            .map_err(|_| "webrtc_public_ip is not a valid IP address.".to_owned())?;
        if ip.is_unspecified() || ip.is_multicast() {
            return Err("webrtc_public_ip cannot be unspecified or multicast.".into());
        }
    }
    if let Some(font) = system_ui_font {
        header_text("system_ui_font", font, 128)?;
        if font.trim().is_empty() || font.contains([',', ';']) {
            return Err("system_ui_font is invalid.".into());
        }
    }
    if let Some(quota) = storage_quota_mib
        && !(16..=1_048_576).contains(&quota)
    {
        return Err("storage_quota_mib is out of range.".into());
    }
    Ok(())
}

/// Validates additive v0.6.0 privacy, headless, and cross-OS rendering parity fields.
pub(crate) fn validate_v060_parity_fields(
    emoji_fallback_font: Option<&str>,
    headless_window_frame: &Option<WindowFrameConfig>,
) -> Result<(), String> {
    if let Some(font) = emoji_fallback_font {
        header_text("emoji_fallback_font", font, 128)?;
        if font.trim().is_empty() || font.contains([',', ';']) {
            return Err("emoji_fallback_font is invalid.".into());
        }
    }
    if let Some(frame) = headless_window_frame {
        for (name, val) in [
            ("headless_window_frame.inset_top_px", frame.inset_top_px),
            ("headless_window_frame.inset_side_px", frame.inset_side_px),
            (
                "headless_window_frame.inset_bottom_px",
                frame.inset_bottom_px,
            ),
        ] {
            if let Some(px) = val
                && px > 512
            {
                return Err(format!("{name} is out of range."));
            }
        }
    }
    Ok(())
}
