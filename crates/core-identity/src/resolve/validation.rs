//! Validation, normalization, and clean-room coherence helpers for identity resolution.

use std::collections::BTreeSet;

use core_contracts::{CoreError, IdentityRequest, ScreenPositionRequest};
use core_domain::ErrorCode;

use super::types::{GraphicsBackend, HostFacts};
use crate::error;

const MAX_TIMEZONE_LEN: usize = 64;

pub(crate) fn normalize_setting(value: Option<&str>, default: &str) -> Result<String, CoreError> {
    let value = value.unwrap_or(default).trim();
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return Err(invalid("Invalid language or timezone setting."));
    }
    Ok(value.into())
}

/// Fail-closed validation for explicit IANA-like timezone identifiers.
pub fn validate_timezone(tz: &str) -> Result<String, CoreError> {
    if tz.is_empty()
        || tz.len() > MAX_TIMEZONE_LEN
        || tz.chars().any(|c| c.is_whitespace() || c.is_control())
        || tz.starts_with('/')
        || tz.ends_with('/')
        || tz.contains("//")
        || !tz
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'+' | b'-'))
        || (tz.eq_ignore_ascii_case("utc") && tz != "UTC")
    {
        return Err(invalid(
            "Timezone must be a valid IANA-like identifier without whitespace or malformed separators.",
        ));
    }
    Ok(tz.to_owned())
}

/// Trims and deduplicates `font_allowlist` entries while preserving first-seen order and CSS generic families.
pub fn normalize_font_allowlist(raw: &[String]) -> Result<Vec<String>, CoreError> {
    if !list_ok(raw, 256, &[',', ';']) {
        return Err(invalid("font_allowlist contains invalid entries."));
    }
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::with_capacity(raw.len());
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            return Err(invalid("font_allowlist entry cannot be whitespace-only."));
        }
        if seen.insert(trimmed.to_owned()) {
            normalized.push(trimmed.to_owned());
        }
    }
    Ok(normalized)
}

/// Returns `true` when a renderer descriptor refers to a known software rasterizer.
#[must_use]
pub fn is_software_renderer_name(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    lowered.contains("swiftshader") || lowered.contains("llvmpipe") || lowered.contains("software")
}

/// Emits non-breaking honesty warnings when WebGL overrides contradict host graphics state.
#[must_use]
pub fn webgl_coherence_warnings(request: &IdentityRequest, host: &HostFacts) -> Vec<String> {
    let mut warnings = Vec::new();
    let host_software = matches!(
        host.graphics.backend,
        GraphicsBackend::SwiftShader | GraphicsBackend::SoftwareCpu
    );
    if let Some(renderer) = request.webgl_renderer.as_deref() {
        let req_software = is_software_renderer_name(renderer);
        if host_software && !req_software {
            warnings.push(
                "webgl_renderer describes hardware rendering while host graphics backend is software-only.".into(),
            );
        } else if host.graphics.hardware_accelerated && req_software {
            warnings.push(
                "webgl_renderer describes a software rasterizer while host graphics reports hardware acceleration.".into(),
            );
        }
    }
    if let Some(max_tex) = request.webgl_max_texture_size {
        if !max_tex.is_power_of_two() {
            warnings.push(
                "webgl_max_texture_size is not a power of two; real GPU drivers normally report powers of two.".into(),
            );
        } else if host_software && max_tex > 16_384 {
            warnings.push(
                "webgl_max_texture_size exceeds typical software rasterizer limits on this host."
                    .into(),
            );
        }
    }
    warnings
}

/// Emits non-breaking warnings when desktop touch/pointer/hover settings contradict each other.
#[must_use]
pub fn desktop_touch_pointer_warnings(request: &IdentityRequest) -> Vec<String> {
    let mut warnings = Vec::new();
    if request.touch == Some(true) {
        let pointer = request
            .pointer
            .as_deref()
            .map(|p| p.trim().to_ascii_lowercase());
        if pointer.as_deref() == Some("none") {
            warnings.push(
                "touch=true with pointer=none is incoherent for an interactive desktop session."
                    .into(),
            );
        }
        if pointer.as_deref() == Some("coarse") && request.hover == Some(false) {
            warnings.push(
                "touch=true with pointer=coarse and hover=false conflicts with typical desktop primary pointer semantics.".into(),
            );
        }
    }
    warnings
}

/// Collects all non-breaking clean-room identity coherence warnings for a launch request.
#[must_use]
pub fn identity_coherence_warnings(request: &IdentityRequest, host: &HostFacts) -> Vec<String> {
    let mut warnings = webgl_coherence_warnings(request, host);
    warnings.extend(desktop_touch_pointer_warnings(request));
    if let Some(s) = &request.screen_orientation
        && let (Some(kind), Some(angle)) = (s.orientation_type.as_deref(), s.angle)
    {
        let landscape_angle = matches!(angle, 0 | 180);
        let is_portrait = kind.starts_with("portrait-");
        let is_landscape = kind.starts_with("landscape-");
        if (is_landscape && !landscape_angle) || (is_portrait && landscape_angle) {
            warnings.push(
                "screen_orientation.orientation_type and angle may conflict on standard desktop panels.".into(),
            );
        }
    }
    warnings
}

fn text_ok(value: &str, max: usize, banned: &[char]) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|c| c.is_control() || banned.contains(&c))
}

fn list_ok(list: &[String], max_len: usize, banned: &[char]) -> bool {
    list.len() <= max_len && list.iter().all(|item| text_ok(item, 128, banned))
}

fn pos_ok(pos: &ScreenPositionRequest) -> bool {
    (-16384..=16384).contains(&pos.x) && (-16384..=16384).contains(&pos.y)
}

fn opt_ok(value: Option<&str>, max: usize) -> bool {
    value.is_none_or(|v| text_ok(v, max, &[]))
}

pub(crate) fn validate_wave_fields(request: &IdentityRequest) -> Result<(), CoreError> {
    let geo_ok = request.geolocation.as_ref().is_none_or(|g| {
        g.latitude.is_finite()
            && g.longitude.is_finite()
            && g.accuracy_meters.is_finite()
            && (-90.0..=90.0).contains(&g.latitude)
            && (-180.0..=180.0).contains(&g.longitude)
            && g.accuracy_meters > 0.0
            && g.accuracy_meters <= 100_000.0
    });
    let hints_ok = request.ua_client_hints.as_ref().is_none_or(|h| {
        opt_ok(h.platform.as_deref(), 64)
            && opt_ok(h.platform_version.as_deref(), 64)
            && opt_ok(h.architecture.as_deref(), 32)
            && h.model
                .as_deref()
                .is_none_or(|m| m.chars().count() <= 128 && !m.chars().any(char::is_control))
            && h.bitness
                .as_deref()
                .is_none_or(|b| matches!(b, "32" | "64"))
    });
    let ok = geo_ok
        && hints_ok
        && request
            .font_allowlist
            .as_ref()
            .is_none_or(|l| list_ok(l, 256, &[',', ';']))
        && request
            .speech_voices
            .as_ref()
            .is_none_or(|l| list_ok(l, 128, &[',']))
        && opt_ok(request.webgl_vendor.as_deref(), 256)
        && opt_ok(request.webgl_renderer.as_deref(), 256)
        && request
            .webgl_max_texture_size
            .is_none_or(|v| (256..=65536).contains(&v))
        && request.color_depth.is_none_or(|v| (8..=48).contains(&v))
        && request.screen_avail_offset.as_ref().is_none_or(pos_ok)
        && request.window_position.as_ref().is_none_or(pos_ok)
        && request
            .window_outer
            .as_ref()
            .is_none_or(|w| (320..=16384).contains(&w.width) && (320..=16384).contains(&w.height))
        && request
            .hardware_concurrency
            .is_none_or(|v| (1..=128).contains(&v))
        && request
            .device_memory_gib
            .is_none_or(|v| matches!(v, 1 | 2 | 4 | 8))
        && request.max_touch_points.is_none_or(|v| v <= 32);
    if ok {
        core_contracts::validate_identity_request(request)
            .map_err(|_| invalid("A v0.5.0 identity parity field is out of bounds or malformed."))
    } else {
        Err(invalid(
            "A Wave 1-3 identity field is out of bounds or malformed.",
        ))
    }
}

pub(crate) fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}
