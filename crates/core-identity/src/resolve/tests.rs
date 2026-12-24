use core_contracts::{
    AudioProfileRequest, BatteryRequest, CoreError, GeolocationRequest, HttpClientHintsRequest,
    IdentityRequest, MatchMediaRequest, MediaCodecsRequest, NetworkInfoRequest,
    ScreenOrientationRequest, ScreenPositionRequest, ScreenRequest, UserAgentClientHintsRequest,
    WebGlParamsRequest,
};
use core_domain::{HostPlatform, IdentitySeed};

use super::resolve_identity;
use super::types::{
    EffectiveIdentity, EngineCapabilities, GraphicsBackend, GraphicsBackendReport, HostFacts,
};
use super::validation::{
    desktop_touch_pointer_warnings, identity_coherence_warnings, is_software_renderer_name,
    normalize_font_allowlist, validate_timezone, webgl_coherence_warnings,
};

fn request(seed: u8) -> IdentityRequest {
    IdentityRequest {
        schema_revision: 1,
        seed: IdentitySeed::from_raw_bytes([seed; 32]),
        desktop_os_profile: None,
        language: Some("en-US".into()),
        timezone: Some("UTC".into()),
        screen: None,
        viewport: None,
        device_pixel_ratio: None,
        touch: None,
        pointer: None,
        hover: None,
        orientation: None,
        strict: true,
        geolocation: None,
        webrtc_policy: None,
        font_allowlist: None,
        canvas_noise: None,
        audio_noise: None,
        webgl_vendor: None,
        webgl_renderer: None,
        webgl_max_texture_size: None,
        media_devices_mode: None,
        speech_voices: None,
        color_depth: None,
        screen_avail_offset: None,
        window_outer: None,
        window_position: None,
        hardware_concurrency: None,
        device_memory_gib: None,
        max_touch_points: None,
        ua_client_hints: None,
        http_client_hints: None,
        webgl_params: None,
        audio_profile: None,
        media_codecs: None,
        battery: None,
        network_info: None,
        match_media: None,
        screen_orientation: None,
        webrtc_public_ip: None,
        client_rects_noise: None,
        system_ui_font: None,
        webauthn_uvpaa: None,
        bluetooth_available: None,
        storage_quota_mib: None,
        line_break_style: None,
        emoji_fallback_font: None,
        headless_window_frame: None,
        telemetry_disabled: None,
    }
}

fn resolve(request: &IdentityRequest) -> Result<EffectiveIdentity, CoreError> {
    resolve_identity(
        request,
        &EngineCapabilities::chromium_default(),
        &HostFacts::for_current_host(),
        &[],
    )
}

#[test]
fn default_engines_do_not_promise_unverified_surfaces() {
    for caps in [
        EngineCapabilities::chromium_default(),
        EngineCapabilities::firefox_default(),
    ] {
        for surface in [
            "geolocation",
            "webrtc_policy",
            "font_allowlist",
            "canvas_noise",
            "audio_noise",
            "webgl_override",
            "media_devices",
            "speech_voices",
            "window_geometry",
            "hardware_override",
            "ua_client_hints",
        ] {
            assert!(!caps.supported_surfaces.contains(surface), "{surface}");
        }
    }
}

#[test]
fn unset_wave_fields_add_no_json_keys() -> Result<(), Box<dyn std::error::Error>> {
    let value = serde_json::to_value(resolve(&request(1))?)?;
    let object = value.as_object().ok_or("not an object")?;
    for key in [
        "geolocation",
        "webrtc_policy",
        "font_allowlist",
        "canvas_seed",
        "audio_seed",
        "webgl_vendor",
        "webgl_renderer",
        "webgl_max_texture_size",
        "media_devices_mode",
        "speech_voices",
        "color_depth",
        "screen_avail_offset",
        "window_outer",
        "window_position",
        "max_touch_points",
        "ua_client_hints",
        "http_client_hints",
        "webgl_params",
        "audio_profile",
        "media_codecs",
        "battery",
        "network_info",
        "match_media",
        "screen_orientation",
        "webrtc_public_ip",
        "client_rects_seed",
        "system_ui_font",
        "webauthn_uvpaa",
        "bluetooth_available",
        "storage_quota_mib",
    ] {
        assert!(!object.contains_key(key), "{key} leaked");
    }
    assert_eq!(object["provenance"].as_object().map(|p| p.len()), Some(11));
    Ok(())
}

#[test]
fn noise_seeds_are_deterministic_and_seed_specific() -> Result<(), CoreError> {
    let mut a = request(1);
    a.canvas_noise = Some(true);
    a.audio_noise = Some(true);
    let first = resolve(&a)?;
    assert_eq!(first, resolve(&a)?);
    assert!(first.canvas_seed.is_some() && first.audio_seed.is_some());
    let mut b = request(2);
    b.canvas_noise = Some(true);
    b.audio_noise = Some(true);
    let second = resolve(&b)?;
    assert_ne!(first.canvas_seed, second.canvas_seed);
    assert_ne!(first.audio_seed, second.audio_seed);
    a.canvas_noise = Some(false);
    assert!(resolve(&a)?.canvas_seed.is_none());
    Ok(())
}

#[test]
fn explicit_hardware_overrides_are_honored() -> Result<(), CoreError> {
    let mut r = request(1);
    r.hardware_concurrency = Some(6);
    r.device_memory_gib = Some(2);
    let identity = resolve(&r)?;
    assert_eq!(
        (identity.hardware_concurrency, identity.device_memory_gib),
        (6, 2)
    );
    Ok(())
}

#[test]
fn invalid_wave_fields_are_rejected() {
    fn geo(latitude: f64, longitude: f64, accuracy_meters: f64) -> GeolocationRequest {
        GeolocationRequest {
            latitude,
            longitude,
            accuracy_meters,
        }
    }
    let cases: [fn(&mut IdentityRequest); 19] = [
        |r| r.geolocation = Some(geo(f64::NAN, 0.0, 1.0)),
        |r| r.geolocation = Some(geo(91.0, 0.0, 1.0)),
        |r| r.geolocation = Some(geo(0.0, 181.0, 1.0)),
        |r| r.geolocation = Some(geo(0.0, 0.0, 0.0)),
        |r| r.geolocation = Some(geo(0.0, 0.0, f64::INFINITY)),
        |r| r.font_allowlist = Some(vec!["Arial,Bold".into()]),
        |r| r.font_allowlist = Some(vec!["Ar\nial".into()]),
        |r| r.font_allowlist = Some(vec![String::new()]),
        |r| r.speech_voices = Some(vec!["a,b".into()]),
        |r| r.device_memory_gib = Some(3),
        |r| r.hardware_concurrency = Some(0),
        |r| r.hardware_concurrency = Some(129),
        |r| r.webgl_max_texture_size = Some(255),
        |r| r.webgl_vendor = Some("v\u{7}".into()),
        |r| r.color_depth = Some(7),
        |r| r.max_touch_points = Some(33),
        |r| {
            r.window_outer = Some(ScreenRequest {
                width: 100,
                height: 400,
            })
        },
        |r| r.window_position = Some(ScreenPositionRequest { x: 16385, y: 0 }),
        |r| {
            r.ua_client_hints = Some(UserAgentClientHintsRequest {
                platform: None,
                platform_version: None,
                architecture: None,
                model: None,
                bitness: Some("16".into()),
                wow64: None,
                mobile: None,
            });
        },
    ];
    for (index, mutate) in cases.iter().enumerate() {
        let mut r = request(1);
        mutate(&mut r);
        assert!(resolve(&r).is_err(), "case {index} was accepted");
    }
}

#[test]
fn timezone_validation_fails_closed() {
    for valid in ["UTC", "America/New_York", "Etc/GMT+5", "Asia/Tehran"] {
        assert_eq!(validate_timezone(valid).ok().as_deref(), Some(valid));
    }
    for invalid in [
        "",
        " UTC",
        "UTC ",
        "America/New York",
        "/UTC",
        "UTC/",
        "America//New_York",
        "utc",
        "UTC\n",
        "America/Sao$Paulo",
    ] {
        assert!(validate_timezone(invalid).is_err(), "accepted {invalid:?}");
    }
    let long_tz = "A".repeat(65);
    assert!(validate_timezone(&long_tz).is_err());
}

#[test]
fn font_allowlist_deduplicates_trims_and_preserves_generics() -> Result<(), CoreError> {
    let input = vec![
        " Arial ".to_owned(),
        "Vazirmatn".to_owned(),
        "Arial".to_owned(),
        "sans-serif".to_owned(),
        " system-ui ".to_owned(),
    ];
    let normalized = normalize_font_allowlist(&input)?;
    assert_eq!(
        normalized,
        vec!["Arial", "Vazirmatn", "sans-serif", "system-ui"]
    );
    assert!(normalize_font_allowlist(&["   ".to_owned()]).is_err());
    Ok(())
}

#[test]
fn coherence_warnings_flag_software_webgl_and_touch_conflicts() {
    assert!(is_software_renderer_name("Google SwiftShader"));
    assert!(is_software_renderer_name("llvmpipe (LLVM 19)"));
    assert!(!is_software_renderer_name("NVIDIA GeForce RTX 4080"));

    let sw_host = HostFacts {
        host_platform: HostPlatform::LinuxX8664,
        default_language: "en-US".into(),
        default_timezone: "UTC".into(),
        graphics: GraphicsBackendReport {
            backend: GraphicsBackend::SwiftShader,
            vendor: "Google Inc.".into(),
            renderer: "SwiftShader".into(),
            hardware_accelerated: false,
            fallback_reason: Some("no_gpu".into()),
        },
    };
    let mut r = request(1);
    r.webgl_renderer = Some("ANGLE (NVIDIA GeForce RTX 4080)".into());
    r.webgl_max_texture_size = Some(32_768);
    r.touch = Some(true);
    r.pointer = Some("coarse".into());
    r.hover = Some(false);
    assert_eq!(webgl_coherence_warnings(&r, &sw_host).len(), 2);
    assert_eq!(desktop_touch_pointer_warnings(&r).len(), 1);
    assert_eq!(identity_coherence_warnings(&r, &sw_host).len(), 3);
}

#[test]
fn v050_parity_fields_resolve_and_reject_invalid() -> Result<(), CoreError> {
    let mut r = request(9);
    r.http_client_hints = Some(HttpClientHintsRequest {
        accept_language: Some("en-US,en;q=0.9".into()),
        sec_ch_ua: Some("\"Chromium\";v=\"158\"".into()),
        sec_ch_ua_mobile: Some(false),
        sec_ch_ua_platform: Some("\"Windows\"".into()),
        sec_ch_ua_full_version_list: None,
    });
    r.webgl_params = Some(WebGlParamsRequest {
        max_viewport_dims: Some([16384, 16384]),
        max_anisotropy: Some(16.0),
        shader_precision_high_float: Some(23),
        extensions_allowlist: Some(vec!["OES_texture_float".into()]),
    });
    r.audio_profile = Some(AudioProfileRequest {
        sample_rate: Some(48_000),
        channel_count: Some(2),
        base_latency_ms: Some(10.0),
    });
    r.media_codecs = Some(MediaCodecsRequest {
        h264: Some(true),
        vp9: Some(true),
        av1: Some(false),
        aac: Some(true),
        opus: Some(true),
    });
    r.battery = Some(BatteryRequest {
        charging: Some(true),
        charging_time_secs: Some(0.0),
        discharging_time_secs: Some(3600.0),
        level: Some(0.9),
    });
    r.network_info = Some(NetworkInfoRequest {
        effective_type: Some("4g".into()),
        downlink_mbps: Some(25.0),
        rtt_ms: Some(40),
        save_data: Some(false),
    });
    r.match_media = Some(MatchMediaRequest {
        color_scheme: Some("dark".into()),
        pointer: Some("fine".into()),
        hover: Some("hover".into()),
        color_gamut: Some("srgb".into()),
        dynamic_range: Some("standard".into()),
        reduced_motion: Some("no-preference".into()),
    });
    r.screen_orientation = Some(ScreenOrientationRequest {
        orientation_type: Some("landscape-primary".into()),
        angle: Some(0),
        device_pixel_ratio: Some(2.0),
    });
    let resolved = resolve(&r)?;
    assert_eq!(resolved, resolve(&r)?);
    assert!(resolved.provenance.contains_key("http_client_hints"));
    assert!(resolved.provenance.contains_key("screen_orientation"));

    let mut bad = r.clone();
    bad.http_client_hints = Some(HttpClientHintsRequest {
        accept_language: Some("en-US\r\nX-Evil: 1".into()),
        ..Default::default()
    });
    assert!(resolve(&bad).is_err());

    let mut bad_net = r.clone();
    bad_net.network_info = Some(NetworkInfoRequest {
        effective_type: Some("5g".into()),
        ..Default::default()
    });
    assert!(resolve(&bad_net).is_err());

    let mut bad_bat = r.clone();
    bad_bat.battery = Some(BatteryRequest {
        level: Some(1.5),
        ..Default::default()
    });
    assert!(resolve(&bad_bat).is_err());

    let mut conflict = r;
    conflict.screen_orientation = Some(ScreenOrientationRequest {
        orientation_type: Some("landscape-primary".into()),
        angle: Some(90),
        device_pixel_ratio: Some(1.0),
    });
    assert!(
        identity_coherence_warnings(&conflict, &HostFacts::for_current_host())
            .iter()
            .any(|w| w.contains("screen_orientation"))
    );
    Ok(())
}

#[test]
fn extended_parity_fields_and_cohesive_fonts() -> Result<(), CoreError> {
    let mut r = request(12);
    r.webrtc_public_ip = Some("198.51.100.42".into());
    r.client_rects_noise = Some(true);
    r.system_ui_font = Some("Segoe UI".into());
    r.webauthn_uvpaa = Some(true);
    r.bluetooth_available = Some(false);
    r.storage_quota_mib = Some(2048);

    let first = resolve(&r)?;
    assert_eq!(first, resolve(&r)?);
    assert!(first.client_rects_seed.is_some());
    assert_eq!(first.client_rects_seed.as_ref().map(String::len), Some(64));
    for key in [
        "webrtc_public_ip",
        "client_rects_seed",
        "system_ui_font",
        "webauthn_uvpaa",
        "bluetooth_available",
        "storage_quota_mib",
    ] {
        assert!(first.provenance.contains_key(key), "missing {key}");
    }

    let mut other = r.clone();
    other.seed = IdentitySeed::from_raw_bytes([13; 32]);
    assert_ne!(first.client_rects_seed, resolve(&other)?.client_rects_seed);

    let mut disabled = r.clone();
    disabled.client_rects_noise = Some(false);
    assert!(resolve(&disabled)?.client_rects_seed.is_none());

    for bad_ip in ["0.0.0.0", "::", "224.0.0.1", "invalid"] {
        let mut bad = r.clone();
        bad.webrtc_public_ip = Some(bad_ip.into());
        assert!(resolve(&bad).is_err(), "accepted {bad_ip}");
    }
    for bad_font in ["Segoe UI,Tahoma", "Segoe UI;Arial", "Segoe\nUI", "  "] {
        let mut bad = r.clone();
        bad.system_ui_font = Some(bad_font.into());
        assert!(resolve(&bad).is_err(), "accepted {bad_font:?}");
    }
    for bad_quota in [15, 1_048_577] {
        let mut bad = r.clone();
        bad.storage_quota_mib = Some(bad_quota);
        assert!(resolve(&bad).is_err(), "accepted {bad_quota}");
    }

    let win_fonts = super::cohesive_os_fonts("windows");
    assert!(win_fonts.contains(&"Segoe UI"));
    assert!(win_fonts.contains(&"Vazirmatn"));
    assert!(win_fonts.contains(&"Noto Sans Arabic"));
    assert!(super::cohesive_os_fonts("macos").contains(&"Geeza Pro"));
    assert!(super::cohesive_os_fonts("linux").contains(&"DejaVu Sans"));
    Ok(())
}
