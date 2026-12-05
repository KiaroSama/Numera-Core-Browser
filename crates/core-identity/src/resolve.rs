use std::collections::{BTreeMap, BTreeSet};

use core_contracts::{
    CoreError, GeolocationRequest, IdentityRequest, MediaDevicesMode, ScreenPositionRequest,
    ScreenRequest, UserAgentClientHintsRequest, WebRtcIpPolicy,
};
use core_domain::{DesktopOsProfile, EngineFamily, ErrorCode, HostPlatform, IdentitySeed};
use serde::{Deserialize, Serialize};

use crate::{
    DerivationRevision, FieldDomain, derive::derive_digest, derive_profile_value, error,
    seed_commitment,
};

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
}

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
    let language = setting(request.language.as_deref(), &host.default_language)?;
    let timezone = setting(request.timezone.as_deref(), &host.default_timezone)?;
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
        ("font_allowlist", request.font_allowlist.is_some()),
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
        font_allowlist: request.font_allowlist.clone(),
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
    })
}

fn selector(seed: &IdentitySeed, revision: DerivationRevision, domain: FieldDomain) -> u32 {
    let [first, ..] = derive_digest(seed, revision, domain);
    u32::from(first)
}

fn setting(value: Option<&str>, default: &str) -> Result<String, CoreError> {
    let value = value.unwrap_or(default).trim();
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return Err(invalid("Invalid language or timezone setting."));
    }
    Ok(value.into())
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

fn validate_wave_fields(request: &IdentityRequest) -> Result<(), CoreError> {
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
        Ok(())
    } else {
        Err(invalid(
            "A Wave 1-3 identity field is out of bounds or malformed.",
        ))
    }
}

fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}

#[cfg(test)]
mod wave_tests {
    use super::*;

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
        let geo = |latitude, longitude, accuracy_meters| GeolocationRequest {
            latitude,
            longitude,
            accuracy_meters,
        };
        let cases: Vec<Box<dyn Fn(&mut IdentityRequest)>> = vec![
            Box::new(move |r| r.geolocation = Some(geo(f64::NAN, 0.0, 1.0))),
            Box::new(move |r| r.geolocation = Some(geo(91.0, 0.0, 1.0))),
            Box::new(move |r| r.geolocation = Some(geo(0.0, 181.0, 1.0))),
            Box::new(move |r| r.geolocation = Some(geo(0.0, 0.0, 0.0))),
            Box::new(move |r| r.geolocation = Some(geo(0.0, 0.0, f64::INFINITY))),
            Box::new(|r| r.font_allowlist = Some(vec!["Arial,Bold".into()])),
            Box::new(|r| r.font_allowlist = Some(vec!["Ar\nial".into()])),
            Box::new(|r| r.font_allowlist = Some(vec![String::new()])),
            Box::new(|r| r.speech_voices = Some(vec!["a,b".into()])),
            Box::new(|r| r.device_memory_gib = Some(3)),
            Box::new(|r| r.hardware_concurrency = Some(0)),
            Box::new(|r| r.hardware_concurrency = Some(129)),
            Box::new(|r| r.webgl_max_texture_size = Some(255)),
            Box::new(|r| r.webgl_vendor = Some("v\u{7}".into())),
            Box::new(|r| r.color_depth = Some(7)),
            Box::new(|r| r.max_touch_points = Some(33)),
            Box::new(|r| {
                r.window_outer = Some(ScreenRequest {
                    width: 100,
                    height: 400,
                })
            }),
            Box::new(|r| r.window_position = Some(ScreenPositionRequest { x: 16385, y: 0 })),
            Box::new(|r| {
                r.ua_client_hints = Some(UserAgentClientHintsRequest {
                    platform: None,
                    platform_version: None,
                    architecture: None,
                    model: None,
                    bitness: Some("16".into()),
                    wow64: None,
                    mobile: None,
                });
            }),
        ];
        for (index, mutate) in cases.iter().enumerate() {
            let mut r = request(1);
            mutate(&mut r);
            assert!(resolve(&r).is_err(), "case {index} was accepted");
        }
    }
}
