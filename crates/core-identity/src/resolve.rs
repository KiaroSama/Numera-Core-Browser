use std::collections::{BTreeMap, BTreeSet};

use core_contracts::{CoreError, IdentityRequest};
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
        Self {
            engine_family: EngineFamily::Chromium,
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
    let native_desktop = match host.host_platform {
        HostPlatform::WindowsX8664 => DesktopOsProfile::Windows,
        HostPlatform::LinuxX8664 => DesktopOsProfile::Linux,
    };
    let desktop_os_profile = request.desktop_os_profile.unwrap_or(native_desktop);
    let language = setting(request.language.as_deref(), &host.default_language)?;
    let timezone = setting(request.timezone.as_deref(), &host.default_timezone)?;
    let geometry = geometry(request)?;
    let seed = &request.seed;
    let hardware_concurrency =
        4 * (1 + selector(seed, revision, FieldDomain::HardwareConcurrency) % 4);
    let device_memory_gib = 4 << (selector(seed, revision, FieldDomain::DeviceMemory) % 3);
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
    let provenance = [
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
        ("hardware_concurrency", Derived),
        ("device_memory_gib", Derived),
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

fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}
