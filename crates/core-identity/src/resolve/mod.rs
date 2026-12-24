//! Deterministic identity resolution and clean-room coherence checks.

#[cfg(test)]
mod tests;
mod types;
mod validation;

pub use types::{
    EffectiveIdentity, EngineCapabilities, FieldProvenance, GraphicsBackend, GraphicsBackendReport,
    HostFacts, ScreenGeometry, cohesive_os_fonts,
};
pub use validation::{
    desktop_touch_pointer_warnings, identity_coherence_warnings, is_software_renderer_name,
    normalize_font_allowlist, validate_timezone, webgl_coherence_warnings,
};

use std::collections::BTreeMap;

use core_contracts::{CoreError, IdentityRequest};
use core_domain::{DesktopOsProfile, EngineFamily, ErrorCode, HostPlatform, IdentitySeed};

use crate::{
    DerivationRevision, FieldDomain, derive::derive_digest, derive_profile_value, error,
    seed_commitment,
};
use validation::{normalize_setting, validate_wave_fields};

pub fn resolve_identity(
    request: &IdentityRequest,
    capabilities: &EngineCapabilities,
    host: &HostFacts,
    required_capabilities: &[String],
) -> Result<EffectiveIdentity, CoreError> {
    use FieldProvenance::{Configured, Derived, RealHost, Unsupported};

    let revision = DerivationRevision::new(request.schema_revision)?;
    if required_capabilities
        .iter()
        .any(|surface| !capabilities.supported_surfaces.contains(surface))
    {
        return Err(error(
            ErrorCode::UnsupportedCapability,
            "The engine does not support a required identity surface.",
        ));
    }
    host.graphics.validate()?;
    validate_wave_fields(request)?;
    let native_desktop = match host.host_platform {
        HostPlatform::WindowsX8664 => DesktopOsProfile::Windows,
        HostPlatform::LinuxX8664 => DesktopOsProfile::Linux,
    };
    let desktop_os_profile = request.desktop_os_profile.unwrap_or(native_desktop);
    let language = normalize_setting(request.language.as_deref(), &host.default_language)?;
    let timezone = match request.timezone.as_deref() {
        Some(tz) => validate_timezone(tz)?,
        None => normalize_setting(None, &host.default_timezone)?,
    };
    let font_allowlist = request
        .font_allowlist
        .as_deref()
        .map(normalize_font_allowlist)
        .transpose()?;
    let geometry = geometry(request)?;
    let seed = &request.seed;
    let hardware_concurrency = request.hardware_concurrency.map_or_else(
        || 4 * (1 + selector(seed, revision, FieldDomain::HardwareConcurrency) % 4),
        u32::from,
    );
    let device_memory_gib = request.device_memory_gib.map_or_else(
        || 4 << (selector(seed, revision, FieldDomain::DeviceMemory) % 3),
        u32::from,
    );
    let noise_seed = |enabled: Option<bool>, domain| {
        (enabled == Some(true)).then(|| derive_profile_value(seed, revision, domain).digest_hex)
    };
    let canvas_seed = noise_seed(request.canvas_noise, FieldDomain::CanvasNoise);
    let audio_seed = noise_seed(request.audio_noise, FieldDomain::AudioNoise);
    let client_rects_seed = (request.client_rects_noise == Some(true))
        .then(|| derive_client_rects_seed(seed, revision));
    let derived_fingerprints = [
        FieldDomain::CanvasNoise,
        FieldDomain::WebglNoise,
        FieldDomain::AudioNoise,
    ]
    .into_iter()
    .map(|domain| {
        (
            domain.as_str().into(),
            derive_profile_value(seed, revision, domain).digest_hex,
        )
    })
    .collect();

    let origin = |configured| if configured { Configured } else { RealHost };
    let mut provenance: BTreeMap<String, FieldProvenance> = [
        ("profile_seed_digest", Derived),
        ("derivation_revision", Configured),
        (
            "desktop_os_profile",
            origin(request.desktop_os_profile.is_some()),
        ),
        ("language", origin(request.language.is_some())),
        ("timezone", origin(request.timezone.is_some())),
        ("user_agent", Derived),
        (
            "geometry",
            if request.screen.is_some()
                || request.viewport.is_some()
                || request.device_pixel_ratio.is_some()
            {
                Configured
            } else {
                Derived
            },
        ),
        (
            "hardware_concurrency",
            if request.hardware_concurrency.is_some() {
                Configured
            } else {
                Derived
            },
        ),
        (
            "device_memory_gib",
            if request.device_memory_gib.is_some() {
                Configured
            } else {
                Derived
            },
        ),
        (
            "graphics",
            if host.graphics.backend == GraphicsBackend::Unknown {
                Unsupported
            } else {
                RealHost
            },
        ),
        ("derived_fingerprints", Derived),
    ]
    .into_iter()
    .map(|(field, source)| (field.into(), source))
    .collect();
    let configured = [
        ("geolocation", request.geolocation.is_some()),
        ("webrtc_policy", request.webrtc_policy.is_some()),
        ("font_allowlist", font_allowlist.is_some()),
        ("canvas_seed", canvas_seed.is_some()),
        ("audio_seed", audio_seed.is_some()),
        (
            "webgl",
            request.webgl_vendor.is_some()
                || request.webgl_renderer.is_some()
                || request.webgl_max_texture_size.is_some(),
        ),
        ("media_devices_mode", request.media_devices_mode.is_some()),
        ("speech_voices", request.speech_voices.is_some()),
        (
            "window_geometry",
            request.window_outer.is_some()
                || request.window_position.is_some()
                || request.screen_avail_offset.is_some(),
        ),
        ("ua_client_hints", request.ua_client_hints.is_some()),
        ("http_client_hints", request.http_client_hints.is_some()),
        ("webgl_params", request.webgl_params.is_some()),
        ("audio_profile", request.audio_profile.is_some()),
        ("media_codecs", request.media_codecs.is_some()),
        ("battery", request.battery.is_some()),
        ("network_info", request.network_info.is_some()),
        ("match_media", request.match_media.is_some()),
        ("screen_orientation", request.screen_orientation.is_some()),
        ("webrtc_public_ip", request.webrtc_public_ip.is_some()),
        ("client_rects_seed", client_rects_seed.is_some()),
        ("system_ui_font", request.system_ui_font.is_some()),
        ("webauthn_uvpaa", request.webauthn_uvpaa.is_some()),
        ("bluetooth_available", request.bluetooth_available.is_some()),
        ("storage_quota_mib", request.storage_quota_mib.is_some()),
        ("line_break_style", request.line_break_style.is_some()),
        ("emoji_fallback_font", request.emoji_fallback_font.is_some()),
        (
            "headless_window_frame",
            request.headless_window_frame.is_some(),
        ),
        ("telemetry_disabled", request.telemetry_disabled.is_some()),
    ];
    for (field, present) in configured {
        if present {
            let source = if field.ends_with("_seed") {
                Derived
            } else {
                Configured
            };
            provenance.insert(field.into(), source);
        }
    }

    Ok(EffectiveIdentity {
        profile_seed_digest: seed_commitment(seed),
        derivation_revision: revision,
        desktop_os_profile,
        language,
        timezone,
        user_agent: user_agent(capabilities.engine_family, desktop_os_profile),
        geometry,
        hardware_concurrency,
        device_memory_gib,
        graphics: host.graphics.clone(),
        provenance,
        derived_fingerprints,
        geolocation: request.geolocation.clone(),
        webrtc_policy: request.webrtc_policy,
        font_allowlist,
        canvas_seed,
        audio_seed,
        webgl_vendor: request.webgl_vendor.clone(),
        webgl_renderer: request.webgl_renderer.clone(),
        webgl_max_texture_size: request.webgl_max_texture_size,
        media_devices_mode: request.media_devices_mode,
        speech_voices: request.speech_voices.clone(),
        color_depth: request.color_depth,
        screen_avail_offset: request.screen_avail_offset,
        window_outer: request.window_outer.clone(),
        window_position: request.window_position,
        max_touch_points: request.max_touch_points,
        ua_client_hints: request.ua_client_hints.clone(),
        http_client_hints: request.http_client_hints.clone(),
        webgl_params: request.webgl_params.clone(),
        audio_profile: request.audio_profile.clone(),
        media_codecs: request.media_codecs.clone(),
        battery: request.battery.clone(),
        network_info: request.network_info.clone(),
        match_media: request.match_media.clone(),
        screen_orientation: request.screen_orientation.clone(),
        webrtc_public_ip: request.webrtc_public_ip.clone(),
        client_rects_seed,
        system_ui_font: request.system_ui_font.clone(),
        webauthn_uvpaa: request.webauthn_uvpaa,
        bluetooth_available: request.bluetooth_available,
        storage_quota_mib: request.storage_quota_mib,
        line_break_style: request.line_break_style,
        emoji_fallback_font: request.emoji_fallback_font.clone(),
        headless_window_frame: request.headless_window_frame.clone(),
        telemetry_disabled: request.telemetry_disabled,
    })
}

fn derive_client_rects_seed(seed: &IdentitySeed, revision: DerivationRevision) -> String {
    use sha2::{Digest, Sha256};

    let mut hash = Sha256::new();
    hash.update(b"numera.identity.v1\0");
    hash.update(revision.value().to_be_bytes());
    hash.update(b"\0client_rects_noise\0");
    hash.update(seed.as_hex());
    hex::encode(hash.finalize())
}

fn selector(seed: &IdentitySeed, revision: DerivationRevision, domain: FieldDomain) -> u32 {
    let [first, ..] = derive_digest(seed, revision, domain);
    u32::from(first)
}

fn geometry(request: &IdentityRequest) -> Result<ScreenGeometry, CoreError> {
    let (screen_width, screen_height) = request
        .screen
        .as_ref()
        .map_or((1920, 1080), |screen| (screen.width, screen.height));
    let (viewport_width, viewport_height) = request.viewport.as_ref().map_or(
        (screen_width.min(1280), screen_height.min(720)),
        |viewport| (viewport.width, viewport.height),
    );
    let geometry = ScreenGeometry {
        screen_width,
        screen_height,
        avail_width: screen_width,
        avail_height: screen_height,
        viewport_width,
        viewport_height,
        device_pixel_ratio: request.device_pixel_ratio.unwrap_or(1.0),
    };
    geometry.validate()?;
    Ok(geometry)
}

fn user_agent(engine: EngineFamily, desktop: DesktopOsProfile) -> String {
    let platform = match desktop {
        DesktopOsProfile::Windows => "Windows NT 10.0; Win64; x64",
        DesktopOsProfile::Macos => "Macintosh; Intel Mac OS X 10_15_7",
        DesktopOsProfile::Linux => "X11; Linux x86_64",
    };
    match engine {
        EngineFamily::Chromium => format!(
            "Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36"
        ),
        EngineFamily::Firefox => format!("Mozilla/5.0 ({platform}) Gecko/20100101 Firefox"),
    }
}
