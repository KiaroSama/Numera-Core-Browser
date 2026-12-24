//! Additive v0.5.0 Firefox `numera.identity.*` pref forwarding.

use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::ErrorCode;
use core_identity::EffectiveIdentity;

use crate::{FirefoxPrefValue, contains_line_break_or_control, core_error};

fn invalid(message: &'static str) -> CoreError {
    core_error(ErrorCode::InvalidConfiguration, message)
}

pub(crate) fn validate_and_emit_parity(
    identity: &EffectiveIdentity,
    prefs: &mut BTreeMap<String, FirefoxPrefValue>,
) -> Result<(), CoreError> {
    use FirefoxPrefValue::{Int, Str};
    let mut set = |key: &str, value: FirefoxPrefValue| {
        prefs.insert(key.into(), value);
    };
    if let Some(h) = &identity.http_client_hints {
        for (key, value) in [
            ("numera.identity.http.acceptLanguage", &h.accept_language),
            ("numera.identity.http.secChUa", &h.sec_ch_ua),
            (
                "numera.identity.http.secChUaPlatform",
                &h.sec_ch_ua_platform,
            ),
            (
                "numera.identity.http.secChUaFullVersionList",
                &h.sec_ch_ua_full_version_list,
            ),
        ] {
            if let Some(v) = value {
                if v.is_empty() || contains_line_break_or_control(v) {
                    return Err(invalid(
                        "Firefox HTTP client hint headers cannot be empty or contain control characters.",
                    ));
                }
                set(key, Str(v.clone()));
            }
        }
        if let Some(lang) = &h.accept_language {
            set("intl.accept_languages", Str(lang.clone()));
        }
        if let Some(mobile) = h.sec_ch_ua_mobile {
            set("numera.identity.http.secChUaMobile", Int(i64::from(mobile)));
        }
    }
    if let Some(w) = &identity.webgl_params {
        if let Some([width, height]) = w.max_viewport_dims {
            if width == 0 || height == 0 {
                return Err(invalid("Firefox WebGL max_viewport_dims must be positive."));
            }
            set(
                "numera.identity.webgl.maxViewportWidth",
                Int(i64::from(width)),
            );
            set(
                "numera.identity.webgl.maxViewportHeight",
                Int(i64::from(height)),
            );
        }
        if let Some(aniso) = w.max_anisotropy {
            if !aniso.is_finite() || !(1.0..=64.0).contains(&aniso) {
                return Err(invalid("Firefox WebGL max_anisotropy is out of range."));
            }
            set(
                "numera.identity.webgl.maxAnisotropy",
                Str(aniso.to_string()),
            );
        }
        if let Some(prec) = w.shader_precision_high_float {
            set(
                "numera.identity.webgl.shaderPrecisionHighFloat",
                Int(i64::from(prec)),
            );
        }
        if let Some(exts) = &w.extensions_allowlist {
            if exts.iter().any(|e| {
                e.is_empty() || contains_line_break_or_control(e) || e.contains([',', ';'])
            }) {
                return Err(invalid(
                    "Firefox WebGL extensions allowlist contains invalid entries.",
                ));
            }
            if !exts.is_empty() {
                set(
                    "numera.identity.webgl.extensionsAllowlist",
                    Str(exts.join(",")),
                );
            }
        }
    }
    if let Some(a) = &identity.audio_profile {
        if let Some(rate) = a.sample_rate {
            set("numera.identity.audio.sampleRate", Int(i64::from(rate)));
        }
        if let Some(ch) = a.channel_count {
            set("numera.identity.audio.channelCount", Int(i64::from(ch)));
        }
        if let Some(lat) = a.base_latency_ms {
            if !lat.is_finite() || lat < 0.0 {
                return Err(invalid("Firefox audio base_latency_ms is invalid."));
            }
            set("numera.identity.audio.baseLatencyMs", Str(lat.to_string()));
        }
    }
    if let Some(c) = &identity.media_codecs {
        for (key, value) in [
            ("numera.identity.codec.h264", c.h264),
            ("numera.identity.codec.vp9", c.vp9),
            ("numera.identity.codec.av1", c.av1),
            ("numera.identity.codec.aac", c.aac),
            ("numera.identity.codec.opus", c.opus),
        ] {
            if let Some(v) = value {
                set(key, Int(i64::from(v)));
            }
        }
    }
    if let Some(b) = &identity.battery {
        if let Some(charging) = b.charging {
            set("numera.identity.battery.charging", Int(i64::from(charging)));
        }
        if let Some(t) = b.charging_time_secs {
            if !t.is_finite() || t < 0.0 {
                return Err(invalid("Firefox battery charging_time_secs is invalid."));
            }
            set(
                "numera.identity.battery.chargingTimeSecs",
                Str(t.to_string()),
            );
        }
        if let Some(t) = b.discharging_time_secs {
            if !t.is_finite() || t < 0.0 {
                return Err(invalid("Firefox battery discharging_time_secs is invalid."));
            }
            set(
                "numera.identity.battery.dischargingTimeSecs",
                Str(t.to_string()),
            );
        }
        if let Some(level) = b.level {
            if !level.is_finite() || !(0.0..=1.0).contains(&level) {
                return Err(invalid("Firefox battery level is out of range."));
            }
            set("numera.identity.battery.level", Str(level.to_string()));
        }
    }
    if let Some(n) = &identity.network_info {
        if let Some(et) = &n.effective_type {
            if contains_line_break_or_control(et)
                || !matches!(et.as_str(), "slow-2g" | "2g" | "3g" | "4g")
            {
                return Err(invalid("Firefox network effective_type is invalid."));
            }
            set("numera.identity.network.effectiveType", Str(et.clone()));
        }
        if let Some(dl) = n.downlink_mbps {
            if !dl.is_finite() || dl < 0.0 {
                return Err(invalid("Firefox network downlink_mbps is invalid."));
            }
            set("numera.identity.network.downlinkMbps", Str(dl.to_string()));
        }
        if let Some(rtt) = n.rtt_ms {
            if rtt > 60_000 {
                return Err(invalid("Firefox network rtt_ms is out of range."));
            }
            set("numera.identity.network.rttMs", Int(i64::from(rtt)));
        }
        if let Some(sd) = n.save_data {
            set("numera.identity.network.saveData", Int(i64::from(sd)));
        }
    }
    if let Some(m) = &identity.match_media {
        for (key, value) in [
            ("numera.identity.media.colorScheme", &m.color_scheme),
            ("numera.identity.media.pointer", &m.pointer),
            ("numera.identity.media.hover", &m.hover),
            ("numera.identity.media.colorGamut", &m.color_gamut),
            ("numera.identity.media.dynamicRange", &m.dynamic_range),
            ("numera.identity.media.reducedMotion", &m.reduced_motion),
        ] {
            if let Some(v) = value {
                if v.is_empty() || contains_line_break_or_control(v) {
                    return Err(invalid("Firefox match_media value is invalid."));
                }
                set(key, Str(v.clone()));
            }
        }
    }
    if let Some(s) = &identity.screen_orientation {
        if let Some(kind) = &s.orientation_type {
            if contains_line_break_or_control(kind) {
                return Err(invalid("Firefox screen orientation_type is invalid."));
            }
            set("numera.identity.screen.orientationType", Str(kind.clone()));
        }
        if let Some(angle) = s.angle {
            if !matches!(angle, 0 | 90 | 180 | 270) {
                return Err(invalid("Firefox screen orientation angle is invalid."));
            }
            set(
                "numera.identity.screen.orientationAngle",
                Int(i64::from(angle)),
            );
        }
        if let Some(dpr) = s.device_pixel_ratio {
            if !dpr.is_finite() || !(0.5..=5.0).contains(&dpr) {
                return Err(invalid("Firefox screen dpr is out of range."));
            }
            set("numera.identity.screen.dpr", Str(format!("{dpr:.2}")));
            set("layout.css.devPixelsPerPx", Str(format!("{dpr:.2}")));
        }
    }
    if let Some(ip_str) = &identity.webrtc_public_ip {
        if contains_line_break_or_control(ip_str) {
            return Err(invalid("Firefox webrtc_public_ip is invalid."));
        }
        let ip = ip_str
            .parse::<std::net::IpAddr>()
            .map_err(|_| invalid("Firefox webrtc_public_ip is invalid."))?;
        if ip.is_unspecified() || ip.is_multicast() {
            return Err(invalid(
                "Firefox webrtc_public_ip cannot be unspecified or multicast.",
            ));
        }
        set("numera.identity.webrtc.publicIp", Str(ip_str.clone()));
    }
    if let Some(seed) = &identity.client_rects_seed {
        if seed.is_empty()
            || seed.len() > 128
            || contains_line_break_or_control(seed)
            || !seed.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid("Firefox client_rects_seed is invalid."));
        }
        set("numera.identity.clientRects.seed", Str(seed.clone()));
    }
    if let Some(font) = &identity.system_ui_font {
        if font.trim().is_empty()
            || font.chars().count() > 128
            || contains_line_break_or_control(font)
            || font.contains([',', ';'])
        {
            return Err(invalid("Firefox system_ui_font is invalid."));
        }
        set("numera.identity.font.systemUi", Str(font.clone()));
    }
    if let Some(uvpaa) = identity.webauthn_uvpaa {
        set("numera.identity.webauthn.uvpaa", Int(i64::from(uvpaa)));
    }
    if let Some(bt) = identity.bluetooth_available {
        set("numera.identity.bluetooth.available", Int(i64::from(bt)));
    }
    if let Some(quota) = identity.storage_quota_mib {
        if !(16..=1_048_576).contains(&quota) {
            return Err(invalid("Firefox storage_quota_mib is out of range."));
        }
        set("numera.identity.storage.quotaMib", Int(i64::from(quota)));
    }
    if let Some(style) = identity.line_break_style {
        let crlf = i64::from(matches!(style, core_contracts::LineBreakStyle::Crlf));
        set("numera.identity.lineBreak.crlf", Int(crlf));
    }
    if let Some(font) = &identity.emoji_fallback_font {
        if font.trim().is_empty()
            || font.chars().count() > 128
            || contains_line_break_or_control(font)
            || font.contains([',', ';'])
        {
            return Err(invalid("Firefox emoji_fallback_font is invalid."));
        }
        set("numera.identity.font.emojiFallback", Str(font.clone()));
    }
    if let Some(frame) = &identity.headless_window_frame {
        set(
            "numera.identity.headless.frameInsetTop",
            Int(i64::from(frame.inset_top_px.unwrap_or(0))),
        );
        set(
            "numera.identity.headless.frameInsetSide",
            Int(i64::from(frame.inset_side_px.unwrap_or(0))),
        );
        set(
            "numera.identity.headless.frameInsetBottom",
            Int(i64::from(frame.inset_bottom_px.unwrap_or(0))),
        );
    }
    if identity.telemetry_disabled.unwrap_or(false) {
        set(
            "toolkit.telemetry.reportingpolicy.firstRun",
            FirefoxPrefValue::Bool(false),
        );
        set(
            "datareporting.healthreport.uploadEnabled",
            FirefoxPrefValue::Bool(false),
        );
        set("app.normandy.enabled", FirefoxPrefValue::Bool(false));
        set(
            "browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons",
            FirefoxPrefValue::Bool(false),
        );
        set("dom.push.connection.enabled", FirefoxPrefValue::Bool(false));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use core_contracts::{
        AudioProfileRequest, BatteryRequest, HttpClientHintsRequest, MatchMediaRequest,
        MediaCodecsRequest, NetworkInfoRequest, ScreenOrientationRequest, WebGlParamsRequest,
    };
    use core_domain::DesktopOsProfile;
    use core_identity::{
        DerivationRevision, GraphicsBackend, GraphicsBackendReport, ScreenGeometry,
    };

    use super::*;
    use crate::build_firefox_identity_prefs;

    fn sample_identity() -> EffectiveIdentity {
        EffectiveIdentity {
            profile_seed_digest: "0".repeat(64),
            derivation_revision: DerivationRevision::default(),
            desktop_os_profile: DesktopOsProfile::Linux,
            language: "en-US".into(),
            timezone: "UTC".into(),
            user_agent: "Firefox".into(),
            geometry: ScreenGeometry {
                screen_width: 1920,
                screen_height: 1080,
                avail_width: 1920,
                avail_height: 1080,
                viewport_width: 1280,
                viewport_height: 720,
                device_pixel_ratio: 1.0,
            },
            hardware_concurrency: 8,
            device_memory_gib: 8,
            graphics: GraphicsBackendReport {
                backend: GraphicsBackend::Unknown,
                vendor: String::new(),
                renderer: String::new(),
                hardware_accelerated: false,
                fallback_reason: Some("probe_disabled".into()),
            },
            provenance: BTreeMap::new(),
            derived_fingerprints: BTreeMap::new(),
            geolocation: None,
            webrtc_policy: None,
            font_allowlist: None,
            canvas_seed: None,
            audio_seed: None,
            webgl_vendor: None,
            webgl_renderer: None,
            webgl_max_texture_size: None,
            media_devices_mode: None,
            speech_voices: None,
            color_depth: None,
            screen_avail_offset: None,
            window_outer: None,
            window_position: None,
            max_touch_points: None,
            ua_client_hints: None,
            http_client_hints: Some(HttpClientHintsRequest {
                accept_language: Some("en-US,en;q=0.9".into()),
                sec_ch_ua: Some("\"Firefox\"".into()),
                sec_ch_ua_mobile: Some(false),
                sec_ch_ua_platform: Some("\"Linux\"".into()),
                sec_ch_ua_full_version_list: None,
            }),
            webgl_params: Some(WebGlParamsRequest {
                max_viewport_dims: Some([16384, 16384]),
                max_anisotropy: Some(8.0),
                shader_precision_high_float: Some(23),
                extensions_allowlist: Some(vec!["OES_texture_float".into()]),
            }),
            audio_profile: Some(AudioProfileRequest {
                sample_rate: Some(48_000),
                channel_count: Some(2),
                base_latency_ms: Some(12.5),
            }),
            media_codecs: Some(MediaCodecsRequest {
                h264: Some(true),
                vp9: Some(true),
                av1: Some(true),
                aac: Some(false),
                opus: Some(true),
            }),
            battery: Some(BatteryRequest {
                charging: Some(false),
                charging_time_secs: Some(0.0),
                discharging_time_secs: Some(7200.0),
                level: Some(0.5),
            }),
            network_info: Some(NetworkInfoRequest {
                effective_type: Some("3g".into()),
                downlink_mbps: Some(1.5),
                rtt_ms: Some(120),
                save_data: Some(true),
            }),
            match_media: Some(MatchMediaRequest {
                color_scheme: Some("light".into()),
                pointer: Some("coarse".into()),
                hover: Some("none".into()),
                color_gamut: Some("srgb".into()),
                dynamic_range: Some("standard".into()),
                reduced_motion: Some("reduce".into()),
            }),
            screen_orientation: Some(ScreenOrientationRequest {
                orientation_type: Some("portrait-primary".into()),
                angle: Some(0),
                device_pixel_ratio: Some(2.0),
            }),
            webrtc_public_ip: Some("2001:db8::1".into()),
            client_rects_seed: Some("b".repeat(64)),
            system_ui_font: Some("DejaVu Sans".into()),
            webauthn_uvpaa: Some(false),
            bluetooth_available: Some(true),
            storage_quota_mib: Some(4096),
            line_break_style: Some(core_contracts::LineBreakStyle::Lf),
            emoji_fallback_font: Some("Noto Color Emoji".into()),
            headless_window_frame: Some(core_contracts::WindowFrameConfig {
                inset_top_px: Some(28),
                inset_side_px: Some(0),
                inset_bottom_px: Some(0),
            }),
            telemetry_disabled: Some(true),
        }
    }

    #[test]
    fn emits_v050_parity_prefs_and_rejects_crlf() -> Result<(), CoreError> {
        use FirefoxPrefValue::{Int, Str};
        let prefs = build_firefox_identity_prefs(&sample_identity())?.prefs;
        for (key, value) in [
            (
                "numera.identity.http.acceptLanguage",
                Str("en-US,en;q=0.9".into()),
            ),
            ("numera.identity.webgl.maxViewportWidth", Int(16384)),
            ("numera.identity.audio.sampleRate", Int(48_000)),
            ("numera.identity.codec.aac", Int(0)),
            ("numera.identity.battery.level", Str("0.5".into())),
            ("numera.identity.network.effectiveType", Str("3g".into())),
            ("numera.identity.media.colorScheme", Str("light".into())),
            (
                "numera.identity.screen.orientationType",
                Str("portrait-primary".into()),
            ),
            ("numera.identity.screen.dpr", Str("2.00".into())),
            ("layout.css.devPixelsPerPx", Str("2.00".into())),
            ("numera.identity.webrtc.publicIp", Str("2001:db8::1".into())),
            ("numera.identity.clientRects.seed", Str("b".repeat(64))),
            ("numera.identity.font.systemUi", Str("DejaVu Sans".into())),
            ("numera.identity.webauthn.uvpaa", Int(0)),
            ("numera.identity.bluetooth.available", Int(1)),
            ("numera.identity.storage.quotaMib", Int(4096)),
        ] {
            assert_eq!(prefs.get(key), Some(&value), "{key}");
        }
        let mut bad = sample_identity();
        if let Some(h) = bad.http_client_hints.as_mut() {
            h.sec_ch_ua = Some("bad\nheader".into());
        }
        assert_eq!(
            build_firefox_identity_prefs(&bad).err().map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_ip = sample_identity();
        bad_ip.webrtc_public_ip = Some("::".into());
        assert_eq!(
            build_firefox_identity_prefs(&bad_ip).err().map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_font = sample_identity();
        bad_font.system_ui_font = Some("DejaVu Sans,Arial".into());
        assert_eq!(
            build_firefox_identity_prefs(&bad_font)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_quota = sample_identity();
        bad_quota.storage_quota_mib = Some(2_000_000);
        assert_eq!(
            build_firefox_identity_prefs(&bad_quota)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        Ok(())
    }
}
