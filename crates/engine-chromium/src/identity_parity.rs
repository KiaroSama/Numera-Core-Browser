//! Additive v0.5.0 Chromium `--numera-*` switch and `NUMERA_*` env forwarding.

use core_contracts::CoreError;
use core_identity::EffectiveIdentity;

use crate::identity::{Emitter, check_list, check_text, invalid};

pub(crate) fn validate_and_emit_parity(
    identity: &EffectiveIdentity,
    out: &mut Emitter,
) -> Result<(), CoreError> {
    if let Some(h) = &identity.http_client_hints {
        for (name, switch, env, value) in [
            (
                "accept_language",
                "numera-http-accept-language",
                "NUMERA_HTTP_ACCEPT_LANGUAGE",
                &h.accept_language,
            ),
            (
                "sec_ch_ua",
                "numera-sec-ch-ua",
                "NUMERA_SEC_CH_UA",
                &h.sec_ch_ua,
            ),
            (
                "sec_ch_ua_platform",
                "numera-sec-ch-ua-platform",
                "NUMERA_SEC_CH_UA_PLATFORM",
                &h.sec_ch_ua_platform,
            ),
            (
                "sec_ch_ua_full_version_list",
                "numera-sec-ch-ua-full-version-list",
                "NUMERA_SEC_CH_UA_FULL_VERSION_LIST",
                &h.sec_ch_ua_full_version_list,
            ),
        ] {
            if let Some(v) = value {
                check_text(name, v)?;
                if v.is_empty() {
                    return Err(invalid(format!("Chromium {name} cannot be empty.")));
                }
                out.put(switch, env, v);
            }
        }
        if let Some(mobile) = h.sec_ch_ua_mobile {
            out.put(
                "numera-sec-ch-ua-mobile",
                "NUMERA_SEC_CH_UA_MOBILE",
                u8::from(mobile),
            );
        }
    }
    if let Some(w) = &identity.webgl_params {
        if let Some([width, height]) = w.max_viewport_dims {
            if width == 0 || height == 0 {
                return Err(invalid(
                    "Chromium max_viewport_dims must be positive.".into(),
                ));
            }
            out.put(
                "numera-webgl-max-viewport-width",
                "NUMERA_WEBGL_MAX_VIEWPORT_WIDTH",
                width,
            );
            out.put(
                "numera-webgl-max-viewport-height",
                "NUMERA_WEBGL_MAX_VIEWPORT_HEIGHT",
                height,
            );
        }
        if let Some(aniso) = w.max_anisotropy {
            if !aniso.is_finite() || !(1.0..=64.0).contains(&aniso) {
                return Err(invalid("Chromium max_anisotropy is out of range.".into()));
            }
            out.put(
                "numera-webgl-max-anisotropy",
                "NUMERA_WEBGL_MAX_ANISOTROPY",
                aniso,
            );
        }
        if let Some(prec) = w.shader_precision_high_float {
            out.put(
                "numera-webgl-shader-precision-high-float",
                "NUMERA_WEBGL_SHADER_PRECISION_HIGH_FLOAT",
                prec,
            );
        }
        if let Some(exts) = &w.extensions_allowlist {
            check_list("WebGL extensions allowlist", exts, &[',', ';'])?;
            if !exts.is_empty() {
                out.put(
                    "numera-webgl-extensions-allowlist",
                    "NUMERA_WEBGL_EXTENSIONS_ALLOWLIST",
                    exts.join(","),
                );
            }
        }
    }
    if let Some(a) = &identity.audio_profile {
        if let Some(rate) = a.sample_rate {
            out.put("numera-audio-sample-rate", "NUMERA_AUDIO_SAMPLE_RATE", rate);
        }
        if let Some(ch) = a.channel_count {
            out.put(
                "numera-audio-channel-count",
                "NUMERA_AUDIO_CHANNEL_COUNT",
                ch,
            );
        }
        if let Some(lat) = a.base_latency_ms {
            if !lat.is_finite() || lat < 0.0 {
                return Err(invalid("Chromium audio base_latency_ms is invalid.".into()));
            }
            out.put(
                "numera-audio-base-latency-ms",
                "NUMERA_AUDIO_BASE_LATENCY_MS",
                lat,
            );
        }
    }
    if let Some(c) = &identity.media_codecs {
        for (switch, env, value) in [
            ("numera-codec-h264", "NUMERA_CODEC_H264", c.h264),
            ("numera-codec-vp9", "NUMERA_CODEC_VP9", c.vp9),
            ("numera-codec-av1", "NUMERA_CODEC_AV1", c.av1),
            ("numera-codec-aac", "NUMERA_CODEC_AAC", c.aac),
            ("numera-codec-opus", "NUMERA_CODEC_OPUS", c.opus),
        ] {
            if let Some(v) = value {
                out.put(switch, env, u8::from(v));
            }
        }
    }
    if let Some(b) = &identity.battery {
        if let Some(charging) = b.charging {
            out.put(
                "numera-battery-charging",
                "NUMERA_BATTERY_CHARGING",
                u8::from(charging),
            );
        }
        if let Some(t) = b.charging_time_secs {
            if !t.is_finite() || t < 0.0 {
                return Err(invalid(
                    "Chromium battery charging_time_secs is invalid.".into(),
                ));
            }
            out.put(
                "numera-battery-charging-time",
                "NUMERA_BATTERY_CHARGING_TIME",
                t,
            );
        }
        if let Some(t) = b.discharging_time_secs {
            if !t.is_finite() || t < 0.0 {
                return Err(invalid(
                    "Chromium battery discharging_time_secs is invalid.".into(),
                ));
            }
            out.put(
                "numera-battery-discharging-time",
                "NUMERA_BATTERY_DISCHARGING_TIME",
                t,
            );
        }
        if let Some(level) = b.level {
            if !level.is_finite() || !(0.0..=1.0).contains(&level) {
                return Err(invalid("Chromium battery level is out of range.".into()));
            }
            out.put("numera-battery-level", "NUMERA_BATTERY_LEVEL", level);
        }
    }
    if let Some(n) = &identity.network_info {
        if let Some(et) = &n.effective_type {
            check_text("network effective_type", et)?;
            if !matches!(et.as_str(), "slow-2g" | "2g" | "3g" | "4g") {
                return Err(invalid(
                    "Chromium network effective_type is invalid.".into(),
                ));
            }
            out.put(
                "numera-network-effective-type",
                "NUMERA_NETWORK_EFFECTIVE_TYPE",
                et,
            );
        }
        if let Some(dl) = n.downlink_mbps {
            if !dl.is_finite() || dl < 0.0 {
                return Err(invalid("Chromium network downlink_mbps is invalid.".into()));
            }
            out.put(
                "numera-network-downlink-mbps",
                "NUMERA_NETWORK_DOWNLINK_MBPS",
                dl,
            );
        }
        if let Some(rtt) = n.rtt_ms {
            if rtt > 60_000 {
                return Err(invalid("Chromium network rtt_ms is out of range.".into()));
            }
            out.put("numera-network-rtt-ms", "NUMERA_NETWORK_RTT_MS", rtt);
        }
        if let Some(sd) = n.save_data {
            out.put(
                "numera-network-save-data",
                "NUMERA_NETWORK_SAVE_DATA",
                u8::from(sd),
            );
        }
    }
    if let Some(m) = &identity.match_media {
        for (name, switch, env, value) in [
            (
                "color_scheme",
                "numera-media-color-scheme",
                "NUMERA_MEDIA_COLOR_SCHEME",
                &m.color_scheme,
            ),
            (
                "pointer",
                "numera-media-pointer",
                "NUMERA_MEDIA_POINTER",
                &m.pointer,
            ),
            (
                "hover",
                "numera-media-hover",
                "NUMERA_MEDIA_HOVER",
                &m.hover,
            ),
            (
                "color_gamut",
                "numera-media-color-gamut",
                "NUMERA_MEDIA_COLOR_GAMUT",
                &m.color_gamut,
            ),
            (
                "dynamic_range",
                "numera-media-dynamic-range",
                "NUMERA_MEDIA_DYNAMIC_RANGE",
                &m.dynamic_range,
            ),
            (
                "reduced_motion",
                "numera-media-reduced-motion",
                "NUMERA_MEDIA_REDUCED_MOTION",
                &m.reduced_motion,
            ),
        ] {
            if let Some(v) = value {
                check_text(name, v)?;
                out.put(switch, env, v);
            }
        }
    }
    if let Some(s) = &identity.screen_orientation {
        if let Some(kind) = &s.orientation_type {
            check_text("screen orientation_type", kind)?;
            out.put(
                "numera-screen-orientation-type",
                "NUMERA_SCREEN_ORIENTATION_TYPE",
                kind,
            );
        }
        if let Some(angle) = s.angle {
            if !matches!(angle, 0 | 90 | 180 | 270) {
                return Err(invalid(
                    "Chromium screen orientation angle is invalid.".into(),
                ));
            }
            out.put(
                "numera-screen-orientation-angle",
                "NUMERA_SCREEN_ORIENTATION_ANGLE",
                angle,
            );
        }
        if let Some(dpr) = s.device_pixel_ratio {
            if !dpr.is_finite() || !(0.5..=5.0).contains(&dpr) {
                return Err(invalid("Chromium screen dpr is out of range.".into()));
            }
            out.put("numera-screen-dpr", "NUMERA_SCREEN_DPR", dpr);
        }
    }
    if let Some(ip_str) = &identity.webrtc_public_ip {
        check_text("webrtc_public_ip", ip_str)?;
        let ip = ip_str
            .parse::<std::net::IpAddr>()
            .map_err(|_| invalid("Chromium webrtc_public_ip is invalid.".into()))?;
        if ip.is_unspecified() || ip.is_multicast() {
            return Err(invalid(
                "Chromium webrtc_public_ip cannot be unspecified or multicast.".into(),
            ));
        }
        out.put("numera-webrtc-public-ip", "NUMERA_WEBRTC_PUBLIC_IP", ip_str);
    }
    if let Some(seed) = &identity.client_rects_seed {
        check_text("client_rects_seed", seed)?;
        if seed.is_empty() || seed.len() > 128 || !seed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("Chromium client_rects_seed is invalid.".into()));
        }
        out.put("numera-client-rects-seed", "NUMERA_CLIENT_RECTS_SEED", seed);
    }
    if let Some(font) = &identity.system_ui_font {
        check_text("system_ui_font", font)?;
        if font.trim().is_empty() || font.chars().count() > 128 || font.contains([',', ';']) {
            return Err(invalid("Chromium system_ui_font is invalid.".into()));
        }
        out.put("numera-system-ui-font", "NUMERA_SYSTEM_UI_FONT", font);
    }
    if let Some(uvpaa) = identity.webauthn_uvpaa {
        out.put(
            "numera-webauthn-uvpaa",
            "NUMERA_WEBAUTHN_UVPAA",
            u8::from(uvpaa),
        );
    }
    if let Some(bt) = identity.bluetooth_available {
        out.put(
            "numera-bluetooth-available",
            "NUMERA_BLUETOOTH_AVAILABLE",
            u8::from(bt),
        );
    }
    if let Some(quota) = identity.storage_quota_mib {
        if !(16..=1_048_576).contains(&quota) {
            return Err(invalid(
                "Chromium storage_quota_mib is out of range.".into(),
            ));
        }
        out.put(
            "numera-storage-quota-mib",
            "NUMERA_STORAGE_QUOTA_MIB",
            quota,
        );
    }
    if let Some(style) = identity.line_break_style {
        let crlf = u8::from(matches!(style, core_contracts::LineBreakStyle::Crlf));
        out.put("numera-line-break-crlf", "NUMERA_LINE_BREAK_CRLF", crlf);
    }
    if let Some(font) = &identity.emoji_fallback_font {
        check_text("emoji_fallback_font", font)?;
        if font.trim().is_empty() || font.chars().count() > 128 || font.contains([',', ';']) {
            return Err(invalid("Chromium emoji_fallback_font is invalid.".into()));
        }
        out.put("numera-emoji-font", "NUMERA_EMOJI_FONT", font);
    }
    if let Some(frame) = &identity.headless_window_frame {
        let encoded = format!(
            "{},{},{}",
            frame.inset_top_px.unwrap_or(0),
            frame.inset_side_px.unwrap_or(0),
            frame.inset_bottom_px.unwrap_or(0)
        );
        out.put("numera-headless-frame", "NUMERA_HEADLESS_FRAME", encoded);
    }
    if identity.telemetry_disabled.unwrap_or(false) {
        out.push_arg("--disable-background-networking");
        out.push_arg("--disable-domain-reliability");
        out.push_arg("--disable-component-update");
        out.push_arg("--metrics-recording-only");
        out.push_arg("--no-pings");
        out.push_arg("--disable-sync");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use core_contracts::{
        AudioProfileRequest, BatteryRequest, HttpClientHintsRequest, MatchMediaRequest,
        MediaCodecsRequest, NetworkInfoRequest, ScreenOrientationRequest, WebGlParamsRequest,
    };
    use core_domain::{DesktopOsProfile, ErrorCode};
    use core_identity::{GraphicsBackend, GraphicsBackendReport, ScreenGeometry};

    use super::*;
    use crate::build_chromium_identity_policy;

    fn sample_identity() -> EffectiveIdentity {
        EffectiveIdentity {
            profile_seed_digest: "b".repeat(64),
            derivation_revision: Default::default(),
            desktop_os_profile: DesktopOsProfile::Windows,
            language: "en-US".into(),
            timezone: "UTC".into(),
            user_agent: "Mozilla/5.0".into(),
            geometry: ScreenGeometry {
                screen_width: 1920,
                screen_height: 1080,
                avail_width: 1920,
                avail_height: 1040,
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
                sec_ch_ua: Some("\"Chromium\";v=\"158\"".into()),
                sec_ch_ua_mobile: Some(false),
                sec_ch_ua_platform: Some("\"Windows\"".into()),
                sec_ch_ua_full_version_list: Some("\"Chromium\";v=\"158.0.0.0\"".into()),
            }),
            webgl_params: Some(WebGlParamsRequest {
                max_viewport_dims: Some([16384, 16384]),
                max_anisotropy: Some(16.0),
                shader_precision_high_float: Some(23),
                extensions_allowlist: Some(vec!["OES_texture_float".into()]),
            }),
            audio_profile: Some(AudioProfileRequest {
                sample_rate: Some(48_000),
                channel_count: Some(2),
                base_latency_ms: Some(10.0),
            }),
            media_codecs: Some(MediaCodecsRequest {
                h264: Some(true),
                vp9: Some(true),
                av1: Some(false),
                aac: Some(true),
                opus: Some(true),
            }),
            battery: Some(BatteryRequest {
                charging: Some(true),
                charging_time_secs: Some(0.0),
                discharging_time_secs: Some(3600.0),
                level: Some(0.95),
            }),
            network_info: Some(NetworkInfoRequest {
                effective_type: Some("4g".into()),
                downlink_mbps: Some(20.0),
                rtt_ms: Some(35),
                save_data: Some(false),
            }),
            match_media: Some(MatchMediaRequest {
                color_scheme: Some("dark".into()),
                pointer: Some("fine".into()),
                hover: Some("hover".into()),
                color_gamut: Some("p3".into()),
                dynamic_range: Some("high".into()),
                reduced_motion: Some("no-preference".into()),
            }),
            screen_orientation: Some(ScreenOrientationRequest {
                orientation_type: Some("landscape-primary".into()),
                angle: Some(0),
                device_pixel_ratio: Some(2.0),
            }),
            webrtc_public_ip: Some("198.51.100.42".into()),
            client_rects_seed: Some("a".repeat(64)),
            system_ui_font: Some("Segoe UI".into()),
            webauthn_uvpaa: Some(true),
            bluetooth_available: Some(false),
            storage_quota_mib: Some(2048),
            line_break_style: Some(core_contracts::LineBreakStyle::Crlf),
            emoji_fallback_font: Some("Segoe UI Emoji".into()),
            headless_window_frame: Some(core_contracts::WindowFrameConfig {
                inset_top_px: Some(32),
                inset_side_px: Some(8),
                inset_bottom_px: Some(8),
            }),
            telemetry_disabled: Some(true),
        }
    }

    #[test]
    fn emits_v050_parity_switches_and_rejects_crlf() -> Result<(), CoreError> {
        let policy = build_chromium_identity_policy(&sample_identity())?;
        for expected in [
            "--numera-http-accept-language=en-US,en;q=0.9",
            "--numera-sec-ch-ua-mobile=0",
            "--numera-webgl-max-viewport-width=16384",
            "--numera-webgl-extensions-allowlist=OES_texture_float",
            "--numera-audio-sample-rate=48000",
            "--numera-codec-av1=0",
            "--numera-battery-level=0.95",
            "--numera-network-effective-type=4g",
            "--numera-media-color-scheme=dark",
            "--numera-screen-orientation-type=landscape-primary",
            "--numera-screen-dpr=2",
            "--numera-webrtc-public-ip=198.51.100.42",
            "--numera-system-ui-font=Segoe UI",
            "--numera-webauthn-uvpaa=1",
            "--numera-bluetooth-available=0",
            "--numera-storage-quota-mib=2048",
        ] {
            assert!(
                policy.cli_args.iter().any(|a| a == expected),
                "missing {expected}"
            );
        }
        assert!(
            policy
                .cli_args
                .iter()
                .any(|a| a.starts_with("--numera-client-rects-seed="))
        );
        assert_eq!(
            policy
                .env_overrides
                .get("NUMERA_WEBRTC_PUBLIC_IP")
                .map(String::as_str),
            Some("198.51.100.42")
        );
        let mut bad = sample_identity();
        if let Some(h) = bad.http_client_hints.as_mut() {
            h.accept_language = Some("en-US\r\nX-Injected: 1".into());
        }
        assert_eq!(
            build_chromium_identity_policy(&bad).err().map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_ip = sample_identity();
        bad_ip.webrtc_public_ip = Some("0.0.0.0".into());
        assert_eq!(
            build_chromium_identity_policy(&bad_ip)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_font = sample_identity();
        bad_font.system_ui_font = Some("Segoe UI;Arial".into());
        assert_eq!(
            build_chromium_identity_policy(&bad_font)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        let mut bad_quota = sample_identity();
        bad_quota.storage_quota_mib = Some(8);
        assert_eq!(
            build_chromium_identity_policy(&bad_quota)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::InvalidConfiguration)
        );
        Ok(())
    }
}
