use crate::{
    CoreError, ErrorEnvelope, HelloRequest, HelloResult, IdentityRequest, MAX_DEADLINE_MS,
    MIN_DEADLINE_MS, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationPayload,
    RequestEnvelope, UserAgentClientHintsRequest, codec, request::RawRequest,
};
use core_domain::ErrorCode;

// Keep the complete correlated error envelope in the public result.
#[allow(clippy::result_large_err)]
pub fn decode_request(bytes: &[u8]) -> Result<RequestEnvelope, ErrorEnvelope> {
    decode_request_raw(bytes)
        .map_err(|error| ErrorEnvelope::new(codec::extract_request_id(bytes), error))
}

pub fn decode_request_raw(bytes: &[u8]) -> Result<RequestEnvelope, CoreError> {
    let raw: RawRequest = codec::parse(codec::frame_text(bytes)?)?;
    if raw.namespace != NCB_NAMESPACE || raw.wire_major != NCB_WIRE_MAJOR {
        return Err(CoreError::new(
            ErrorCode::ProtocolMismatch,
            "Unsupported namespace or wire major.",
        ));
    }
    if raw.schema_revision < NCB_SCHEMA_REVISION
        || !(MIN_DEADLINE_MS..=MAX_DEADLINE_MS).contains(&raw.deadline_ms)
    {
        return Err(codec::invalid("Invalid schema revision or deadline."));
    }
    let request = RequestEnvelope::try_from(raw)
        .map_err(|_| codec::invalid("Invalid payload for operation."))?;
    match &request.payload {
        OperationPayload::Hello(hello) => {
            negotiate(hello)?;
        }
        OperationPayload::LaunchPlan(snapshot) => check_identity(&snapshot.identity)?,
        OperationPayload::SessionLaunch(launch) => check_identity(&launch.snapshot.identity)?,
        _ => {}
    }
    Ok(request)
}

fn check_identity(identity: &IdentityRequest) -> Result<(), CoreError> {
    validate_identity_request(identity).map_err(|_| codec::invalid("Invalid identity settings."))
}

fn text(name: &str, value: &str, min: usize, max: usize, banned: &[char]) -> Result<(), String> {
    let len = value.chars().count();
    let bad =
        |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || banned.contains(&c);
    if !(min..=max).contains(&len) || value.chars().any(bad) {
        return Err(format!("{name} is invalid."));
    }
    Ok(())
}

fn list(name: &str, items: &[String], max: usize, banned: &[char]) -> Result<(), String> {
    if items.len() > max {
        return Err(format!("{name} has too many entries."));
    }
    items
        .iter()
        .try_for_each(|item| text(name, item, 1, 128, banned))
}

fn in_range<T: PartialOrd>(name: &str, value: T, low: T, high: T) -> Result<(), String> {
    if value < low || value > high {
        return Err(format!("{name} is out of range."));
    }
    Ok(())
}

fn hints(h: &UserAgentClientHintsRequest) -> Result<(), String> {
    for (name, value, min, max) in [
        ("ua_client_hints.platform", &h.platform, 1, 64),
        (
            "ua_client_hints.platform_version",
            &h.platform_version,
            1,
            64,
        ),
        ("ua_client_hints.architecture", &h.architecture, 1, 32),
        ("ua_client_hints.model", &h.model, 0, 128),
    ] {
        if let Some(value) = value {
            text(name, value, min, max, &[])?;
        }
    }
    if h.bitness
        .as_deref()
        .is_some_and(|b| !matches!(b, "32" | "64"))
    {
        return Err("ua_client_hints.bitness is invalid.".into());
    }
    Ok(())
}

/// Validates the optional identity parity fields; the first violation wins.
pub fn validate_identity_request(identity: &IdentityRequest) -> Result<(), String> {
    if let Some(g) = &identity.geolocation {
        if !g.latitude.is_finite() || !g.longitude.is_finite() || !g.accuracy_meters.is_finite() {
            return Err("geolocation must be finite.".into());
        }
        in_range("geolocation.latitude", g.latitude, -90.0, 90.0)?;
        in_range("geolocation.longitude", g.longitude, -180.0, 180.0)?;
        if g.accuracy_meters <= 0.0 {
            return Err("geolocation.accuracy_meters must be positive.".into());
        }
        in_range(
            "geolocation.accuracy_meters",
            g.accuracy_meters,
            0.0,
            100_000.0,
        )?;
    }
    if let Some(fonts) = &identity.font_allowlist {
        list("font_allowlist", fonts, 256, &[',', ';'])?;
    }
    for (name, value) in [
        ("webgl_vendor", &identity.webgl_vendor),
        ("webgl_renderer", &identity.webgl_renderer),
    ] {
        if let Some(value) = value {
            text(name, value, 1, 256, &[])?;
        }
    }
    if let Some(v) = identity.webgl_max_texture_size {
        in_range("webgl_max_texture_size", v, 256, 65_536)?;
    }
    if let Some(voices) = &identity.speech_voices {
        list("speech_voices", voices, 128, &[','])?;
    }
    if let Some(v) = identity.color_depth {
        in_range("color_depth", v, 8, 48)?;
    }
    for (name, pos) in [
        ("screen_avail_offset", &identity.screen_avail_offset),
        ("window_position", &identity.window_position),
    ] {
        if let Some(p) = pos {
            in_range(name, p.x, -16_384, 16_384)?;
            in_range(name, p.y, -16_384, 16_384)?;
        }
    }
    if let Some(w) = &identity.window_outer {
        in_range("window_outer.width", w.width, 320, 16_384)?;
        in_range("window_outer.height", w.height, 320, 16_384)?;
    }
    if let Some(v) = identity.hardware_concurrency {
        in_range("hardware_concurrency", v, 1, 128)?;
    }
    if identity
        .device_memory_gib
        .is_some_and(|v| !matches!(v, 1 | 2 | 4 | 8))
    {
        return Err("device_memory_gib is invalid.".into());
    }
    if let Some(v) = identity.max_touch_points {
        in_range("max_touch_points", v, 0, 32)?;
    }
    identity.ua_client_hints.as_ref().map_or(Ok(()), hints)?;
    crate::identity_parity::validate_parity_fields(
        &identity.http_client_hints,
        &identity.webgl_params,
        &identity.audio_profile,
        &identity.battery,
        &identity.network_info,
        &identity.match_media,
        &identity.screen_orientation,
    )?;
    crate::identity_parity::validate_extended_parity_fields(
        identity.webrtc_public_ip.as_deref(),
        identity.system_ui_font.as_deref(),
        identity.storage_quota_mib,
    )?;
    crate::identity_parity::validate_v060_parity_fields(
        identity.emoji_fallback_font.as_deref(),
        &identity.headless_window_frame,
    )
}

pub fn negotiate(req: &HelloRequest) -> Result<HelloResult, CoreError> {
    if req.min_wire_major > req.max_wire_major
        || req.min_schema_revision == 0
        || req.min_schema_revision > req.max_schema_revision
        || !(1..=128).contains(&req.client_name.chars().count())
        || !(1..=64).contains(&req.client_version.chars().count())
    {
        return Err(codec::invalid("Invalid hello range or client identity."));
    }
    if !(req.min_wire_major..=req.max_wire_major).contains(&NCB_WIRE_MAJOR)
        || !(req.min_schema_revision..=req.max_schema_revision).contains(&NCB_SCHEMA_REVISION)
    {
        return Err(CoreError::new(
            ErrorCode::ProtocolMismatch,
            "No common wire major or schema revision.",
        ));
    }
    Ok(HelloResult {
        selected_wire_major: NCB_WIRE_MAJOR,
        selected_schema_revision: NCB_SCHEMA_REVISION,
        server_version: env!("CARGO_PKG_VERSION").into(),
        negotiated_features: Vec::new(),
    })
}
