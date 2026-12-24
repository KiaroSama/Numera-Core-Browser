use core_contracts::{ErrorEnvelope, MAX_FRAME_BYTES, OperationPayload, decode_request};
use core_domain::{DesktopOsProfile, ErrorCode, RequestId};
use serde_json::Value;

const ID: &str = "f9871396-69cc-4092-af79-6d5fc28d30aa";

fn frame(major: u32, payload: &str, extra: &str) -> String {
    format!(
        r#"{{"namespace":"numera.core","wire_major":{major},"schema_revision":1,"request_id":"{ID}","deadline_ms":1,"operation":"engines.list","payload":{payload}{extra}}}"#
    )
}

fn rejected(bytes: &[u8]) -> Result<ErrorEnvelope, &'static str> {
    let mut mutations = 0;
    let result = decode_request(bytes).inspect(|_| mutations += 1);
    assert_eq!(mutations, 0);
    result.err().ok_or("invalid request accepted")
}

#[test]
fn rejects_duplicate_nested_keys() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "extensions":{"nested":[{"a":0,"a":1}]}"#).as_bytes())?;
    Ok(())
}

#[test]
fn rejects_unicode_escaped_duplicate_keys() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "extensions":{"nested":[{"a":0,"\u0061":1}]}"#).as_bytes())?;
    Ok(())
}

#[test]
fn rejects_oversized_frame() -> Result<(), &'static str> {
    let base = frame(2, "{}", r#", "extensions":{"padding":""}"#);
    let padding = "x".repeat(MAX_FRAME_BYTES - base.len());
    let exact = base.replace(r#""padding":"""#, &format!(r#""padding":"{padding}""#));
    assert_eq!(exact.len(), MAX_FRAME_BYTES);
    assert!(decode_request(exact.as_bytes()).is_ok());
    rejected(format!("{exact}\n").as_bytes())?;
    Ok(())
}

#[test]
fn rejects_wrong_major_before_mutation() -> Result<(), &'static str> {
    let error = rejected(frame(3, "{}", "").as_bytes())?;
    assert_eq!(error.error.code, ErrorCode::ProtocolMismatch);
    Ok(())
}

#[test]
fn preserves_request_correlation() -> Result<(), Box<dyn std::error::Error>> {
    let expected = RequestId::parse(ID)?;
    for payload in ["[]", r#"{"unknown":"do not print me"}"#] {
        let error = rejected(frame(2, payload, "").as_bytes())?;
        assert_eq!(error.request_id.as_ref(), Some(&expected));
        assert!(!serde_json::to_string(&error)?.contains("do not print me"));
    }
    let ambiguous = frame(2, "{}", &format!(r#", "request_id":"{ID}""#));
    assert!(rejected(ambiguous.as_bytes())?.request_id.is_none());
    Ok(())
}

#[test]
fn rejects_positional_arrays() -> Result<(), &'static str> {
    rejected(b"[]")?;
    rejected(frame(2, "[]", "").as_bytes())?;
    let nested = frame(2, r#"{"theme":["1","dark"]}"#, "").replace("engines.list", "theme.set");
    rejected(nested.as_bytes())?;
    Ok(())
}

#[test]
fn rejects_trailing_and_embedded_bytes() -> Result<(), &'static str> {
    let good = frame(2, "{}", "");
    assert!(decode_request(format!("{good}\n").as_bytes()).is_ok());
    for end in [" ", "\t", "\r\n", "\n\n", " {}", "\n{}", "\0"] {
        rejected(format!("{good}{end}").as_bytes())?;
    }
    rejected(frame(2, "{\n}", "").as_bytes())?;
    rejected(b"\xff")?;
    Ok(())
}

#[test]
fn rejects_unknown_fields_and_mismatched_payloads() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "surprise":true"#).as_bytes())?;
    rejected(frame(2, r#"{"client_name":"client"}"#, "").as_bytes())?;
    Ok(())
}

#[test]
fn desktop_os_profile_round_trips_in_launch_requests() -> Result<(), Box<dyn std::error::Error>> {
    let mut frame: Value = serde_json::from_str(include_str!(
        "../../../contracts/ncb-2/fixtures/positive/04-launch-plan.json"
    ))?;
    for (name, expected) in [
        ("windows", DesktopOsProfile::Windows),
        ("macos", DesktopOsProfile::Macos),
        ("linux", DesktopOsProfile::Linux),
    ] {
        frame["payload"]["identity"]["desktop_os_profile"] = Value::from(name);
        let request = decode_request(&serde_json::to_vec(&frame)?).map_err(|error| error.error)?;
        let OperationPayload::LaunchPlan(snapshot) = &request.payload else {
            return Err("expected launch.plan payload".into());
        };
        assert_eq!(snapshot.identity.desktop_os_profile, Some(expected));
        let encoded = serde_json::to_value(request)?;
        assert_eq!(encoded["payload"]["identity"]["desktop_os_profile"], name);
    }
    frame["payload"]["identity"]["desktop_os_profile"] = Value::from("invalid");
    let error = rejected(&serde_json::to_vec(&frame)?)?;
    assert_eq!(error.error.code, ErrorCode::InvalidConfiguration);
    Ok(())
}

fn launch_frame(extra: Value) -> Result<Value, Box<dyn std::error::Error>> {
    let mut frame: Value = serde_json::from_str(include_str!(
        "../../../contracts/ncb-2/fixtures/positive/04-launch-plan.json"
    ))?;
    if let (Some(identity), Some(extra)) = (
        frame["payload"]["identity"].as_object_mut(),
        extra.as_object(),
    ) {
        identity.extend(extra.clone());
    }
    Ok(frame)
}

#[test]
fn identity_parity_fields_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let extra = serde_json::json!({
        "geolocation": {"latitude": 35.7, "longitude": 51.4, "accuracy_meters": 25.0},
        "webrtc_policy": "disable_non_proxied_udp",
        "font_allowlist": ["Arial", "Vazirmatn"],
        "canvas_noise": true,
        "audio_noise": false,
        "webgl_vendor": "Google Inc.",
        "webgl_renderer": "ANGLE",
        "webgl_max_texture_size": 16384,
        "media_devices_mode": "minimal_labels",
        "speech_voices": ["Microsoft David"],
        "color_depth": 24,
        "screen_avail_offset": {"x": 0, "y": 40},
        "window_outer": {"width": 1280, "height": 760},
        "window_position": {"x": -8, "y": 0},
        "hardware_concurrency": 8,
        "device_memory_gib": 8,
        "max_touch_points": 0,
        "ua_client_hints": {"platform": "Windows", "bitness": "64", "wow64": false},
        "http_client_hints": {"accept_language": "en-US,en;q=0.9", "sec_ch_ua_mobile": false, "sec_ch_ua_platform": "\"Windows\""},
        "webgl_params": {"max_viewport_dims": [16384, 16384], "max_anisotropy": 16.0, "shader_precision_high_float": 23, "extensions_allowlist": ["OES_texture_float"]},
        "audio_profile": {"sample_rate": 48000, "channel_count": 2, "base_latency_ms": 10.0},
        "media_codecs": {"h264": true, "vp9": true, "av1": false, "aac": true, "opus": true},
        "battery": {"charging": true, "charging_time_secs": 0.0, "discharging_time_secs": 3600.0, "level": 0.85},
        "network_info": {"effective_type": "4g", "downlink_mbps": 10.0, "rtt_ms": 50, "save_data": false},
        "match_media": {"color_scheme": "dark", "pointer": "fine", "hover": "hover", "color_gamut": "srgb", "dynamic_range": "standard", "reduced_motion": "no-preference"},
        "screen_orientation": {"orientation_type": "landscape-primary", "angle": 0, "device_pixel_ratio": 2.0},
        "webrtc_public_ip": "198.51.100.42",
        "client_rects_noise": true,
        "system_ui_font": "Segoe UI",
        "webauthn_uvpaa": true,
        "bluetooth_available": false,
        "storage_quota_mib": 2048
    });
    let frame = launch_frame(extra.clone())?;
    let request = decode_request(&serde_json::to_vec(&frame)?).map_err(|error| error.error)?;
    let encoded = serde_json::to_value(request)?;
    for key in [
        "geolocation",
        "ua_client_hints",
        "webrtc_policy",
        "http_client_hints",
        "webgl_params",
        "audio_profile",
        "media_codecs",
        "battery",
        "network_info",
        "match_media",
        "screen_orientation",
        "webrtc_public_ip",
        "client_rects_noise",
        "system_ui_font",
        "webauthn_uvpaa",
        "bluetooth_available",
        "storage_quota_mib",
    ] {
        assert_eq!(encoded["payload"]["identity"][key], extra[key], "{key}");
    }
    Ok(())
}

#[test]
fn identity_parity_fields_reject_invalid_values() -> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        serde_json::json!({"geolocation": {"latitude": 91.0, "longitude": 0.0, "accuracy_meters": 1.0}}),
        serde_json::json!({"geolocation": {"latitude": 0.0, "longitude": 0.0, "accuracy_meters": 0.0}}),
        serde_json::json!({"geolocation": {"latitude": 0.0, "longitude": 0.0}}),
        serde_json::json!({"font_allowlist": ["Arial,Bold"]}),
        serde_json::json!({"webgl_vendor": ""}),
        serde_json::json!({"webgl_max_texture_size": 128}),
        serde_json::json!({"speech_voices": ["a,b"]}),
        serde_json::json!({"color_depth": 4}),
        serde_json::json!({"window_outer": {"width": 100, "height": 700}}),
        serde_json::json!({"window_position": {"x": 20000, "y": 0}}),
        serde_json::json!({"hardware_concurrency": 0}),
        serde_json::json!({"device_memory_gib": 3}),
        serde_json::json!({"max_touch_points": 33}),
        serde_json::json!({"ua_client_hints": {"bitness": "16"}}),
        serde_json::json!({"ua_client_hints": {"unknown": true}}),
        serde_json::json!({"webrtc_policy": "invalid"}),
        serde_json::json!({"http_client_hints": {"accept_language": "en-US\r\nX-Injected: 1"}}),
        serde_json::json!({"http_client_hints": {"sec_ch_ua": "a\nb"}}),
        serde_json::json!({"webgl_params": {"max_viewport_dims": [0, 1024]}}),
        serde_json::json!({"webgl_params": {"extensions_allowlist": ["a,b"]}}),
        serde_json::json!({"audio_profile": {"sample_rate": 4000}}),
        serde_json::json!({"audio_profile": {"channel_count": 9}}),
        serde_json::json!({"audio_profile": {"base_latency_ms": -1.0}}),
        serde_json::json!({"battery": {"level": 1.2}}),
        serde_json::json!({"battery": {"charging_time_secs": -5.0}}),
        serde_json::json!({"network_info": {"effective_type": "5g"}}),
        serde_json::json!({"network_info": {"rtt_ms": 60001}}),
        serde_json::json!({"match_media": {"color_scheme": "sepia"}}),
        serde_json::json!({"match_media": {"color_gamut": "adobe"}}),
        serde_json::json!({"match_media": {"dynamic_range": "hdr10"}}),
        serde_json::json!({"screen_orientation": {"orientation_type": "tilted"}}),
        serde_json::json!({"screen_orientation": {"angle": 45}}),
        serde_json::json!({"screen_orientation": {"device_pixel_ratio": 6.0}}),
        serde_json::json!({"webrtc_public_ip": "0.0.0.0"}),
        serde_json::json!({"webrtc_public_ip": "::"}),
        serde_json::json!({"webrtc_public_ip": "224.0.0.1"}),
        serde_json::json!({"webrtc_public_ip": "not-an-ip"}),
        serde_json::json!({"webrtc_public_ip": "198.51.100.1\n"}),
        serde_json::json!({"system_ui_font": "Segoe UI;Arial"}),
        serde_json::json!({"system_ui_font": "Segoe UI,Tahoma"}),
        serde_json::json!({"system_ui_font": "Segoe\rUI"}),
        serde_json::json!({"system_ui_font": "   "}),
        serde_json::json!({"storage_quota_mib": 15}),
        serde_json::json!({"storage_quota_mib": 1048577}),
    ];
    for extra in cases {
        let frame = launch_frame(extra)?;
        let error = rejected(&serde_json::to_vec(&frame)?)?;
        assert_eq!(error.error.code, ErrorCode::InvalidConfiguration);
    }
    Ok(())
}
