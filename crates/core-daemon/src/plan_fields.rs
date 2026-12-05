use crate::{error, journal_error};
use core_contracts::{CoreError, LaunchSnapshot, NetworkPolicy};
use core_domain::{EffectiveFieldValue, EngineFamily, ErrorCode};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) fn network_fields(
    policy: &NetworkPolicy,
    warnings: &mut Vec<String>,
) -> Result<(BTreeMap<String, EffectiveFieldValue>, &'static str), CoreError> {
    let mut network = BTreeMap::new();
    let mut field = |key: &str, value, origin| {
        network.insert(
            key.into(),
            core_domain::EffectiveFieldValue {
                value,
                origin,
                limitation: None,
            },
        );
    };
    use core_domain::{
        EffectiveFieldOrigin::{Configured, SeedDerived},
        ProxyDnsMode, ProxyScheme,
    };
    field(
        "network_transport_class",
        "browser_session_proxy".into(),
        SeedDerived,
    );
    let supported = match policy {
        core_contracts::NetworkPolicy::Direct => {
            field("network_policy", "direct".into(), Configured);
            "direct networking"
        }
        core_contracts::NetworkPolicy::RequiredProxy(spec) => {
            let validated = core_network::validate_proxy_spec(
                spec,
                core_network::UnencryptedAuthPolicy::Reject,
            )?;
            core_network::plan_dns(&validated)?;
            let scheme = match validated.scheme {
                ProxyScheme::Http => "http",
                ProxyScheme::Https => "https",
                ProxyScheme::Socks5 => "socks5",
                ProxyScheme::Socks5h => "socks5h",
            };
            let dns = match validated.dns_mode {
                ProxyDnsMode::Remote => "remote",
                ProxyDnsMode::Local => "local",
            };
            field("network_policy", "required_proxy".into(), Configured);
            field("proxy_scheme", scheme.into(), Configured);
            field(
                "proxy_endpoint",
                validated.host.authority(validated.port),
                Configured,
            );
            field("proxy_dns_mode", dns.into(), Configured);
            field("network_excluded_transports", "webrtc_udp_unproxied,quic_udp_unproxied,sdk_http_separate,manager_scraper_http_separate".into(), SeedDerived);
            if !validated.limitations.is_empty() {
                field(
                    "network_limitations",
                    validated.limitations.join("; "),
                    SeedDerived,
                );
            }
            warnings.push("Required proxy policy validated; live Chromium relay enforcement awaits native browser launch.".into());
            "required_proxy_policy_validated"
        }
    };
    Ok((network, supported))
}

fn map_origin(source: core_identity::FieldProvenance) -> core_domain::EffectiveFieldOrigin {
    match source {
        core_identity::FieldProvenance::RealHost => core_domain::EffectiveFieldOrigin::RealHost,
        core_identity::FieldProvenance::Configured => core_domain::EffectiveFieldOrigin::Configured,
        core_identity::FieldProvenance::Derived => core_domain::EffectiveFieldOrigin::SeedDerived,
        core_identity::FieldProvenance::Unsupported => {
            core_domain::EffectiveFieldOrigin::Unsupported
        }
    }
}
pub(crate) fn effective_identity_fields(
    identity: &core_identity::EffectiveIdentity,
) -> Result<BTreeMap<String, core_domain::EffectiveFieldValue>, CoreError> {
    let origin_for = |key: &str| {
        identity
            .provenance
            .get(key)
            .copied()
            .map_or(core_domain::EffectiveFieldOrigin::SeedDerived, map_origin)
    };
    let mut fields = BTreeMap::new();
    let mut put =
        |key: &str, val: String, origin: core_domain::EffectiveFieldOrigin, limit: Option<&str>| {
            fields.insert(
                key.into(),
                core_domain::EffectiveFieldValue {
                    value: val,
                    origin,
                    limitation: limit.map(str::to_owned),
                },
            );
        };
    put(
        "profile_seed_digest",
        identity.profile_seed_digest.clone(),
        core_domain::EffectiveFieldOrigin::SeedDerived,
        None,
    );
    put(
        "language",
        identity.language.clone(),
        origin_for("language"),
        None,
    );
    put(
        "timezone",
        identity.timezone.clone(),
        origin_for("timezone"),
        None,
    );
    put(
        "user_agent",
        identity.user_agent.clone(),
        origin_for("user_agent"),
        None,
    );
    put(
        "screen_width",
        identity.geometry.screen_width.to_string(),
        origin_for("screen"),
        None,
    );
    put(
        "screen_height",
        identity.geometry.screen_height.to_string(),
        origin_for("screen"),
        None,
    );
    put(
        "viewport_width",
        identity.geometry.viewport_width.to_string(),
        origin_for("viewport"),
        None,
    );
    put(
        "viewport_height",
        identity.geometry.viewport_height.to_string(),
        origin_for("viewport"),
        None,
    );
    put(
        "device_pixel_ratio",
        identity.geometry.device_pixel_ratio.to_string(),
        origin_for("device_pixel_ratio"),
        None,
    );
    put(
        "hardware_concurrency",
        identity.hardware_concurrency.to_string(),
        origin_for("hardware_concurrency"),
        None,
    );
    put(
        "device_memory_gib",
        identity.device_memory_gib.to_string(),
        origin_for("device_memory_gib"),
        None,
    );
    put(
        "graphics_backend",
        serde_json::to_string(&identity.graphics.backend)
            .map_err(|_| journal_error())?
            .trim_matches('"')
            .to_owned(),
        origin_for("graphics_backend"),
        identity.graphics.fallback_reason.as_deref(),
    );
    put(
        "graphics_hardware_accelerated",
        identity.graphics.hardware_accelerated.to_string(),
        origin_for("graphics_backend"),
        identity.graphics.fallback_reason.as_deref(),
    );
    // Waves 1-3 fields are recorded only when present, so older plans stay byte-stable.
    fn json_text<T: serde::Serialize>(value: &T) -> Result<String, CoreError> {
        Ok(serde_json::to_string(value)
            .map_err(|_| journal_error())?
            .trim_matches('"')
            .to_owned())
    }
    if let Some(geo) = &identity.geolocation {
        put(
            "geolocation",
            format!(
                "{},{} accuracy_m={}",
                geo.latitude, geo.longitude, geo.accuracy_meters
            ),
            origin_for("geolocation"),
            None,
        );
    }
    if let Some(policy) = &identity.webrtc_policy {
        put(
            "webrtc_policy",
            json_text(policy)?,
            origin_for("webrtc_policy"),
            None,
        );
    }
    if let Some(mode) = &identity.media_devices_mode {
        put(
            "media_devices_mode",
            json_text(mode)?,
            origin_for("media_devices_mode"),
            None,
        );
    }
    for (key, value) in [
        ("canvas_seed", &identity.canvas_seed),
        ("audio_seed", &identity.audio_seed),
        ("webgl_vendor", &identity.webgl_vendor),
        ("webgl_renderer", &identity.webgl_renderer),
    ] {
        if let Some(value) = value {
            put(key, value.clone(), origin_for(key), None);
        }
    }
    for (domain, digest) in &identity.derived_fingerprints {
        put(
            &format!("derived.{domain}"),
            digest.clone(),
            core_domain::EffectiveFieldOrigin::SeedDerived,
            Some("planned_not_verified_in_engine"),
        );
    }
    put(
        "effective_identity",
        serde_json::to_string(identity).map_err(|_| journal_error())?,
        core_domain::EffectiveFieldOrigin::SeedDerived,
        Some("planned_not_verified_in_engine"),
    );
    Ok(fields)
}

pub(crate) fn registration_engine(
    extensions: Option<&BTreeMap<String, Value>>,
) -> Result<EngineFamily, CoreError> {
    match extensions.and_then(|values| values.get("numera.engine_family")) {
        None => Ok(EngineFamily::Chromium),
        Some(Value::String(engine)) if engine == "chromium" => Ok(EngineFamily::Chromium),
        Some(Value::String(engine)) if engine == "firefox" => Ok(EngineFamily::Firefox),
        _ => Err(error(
            ErrorCode::InvalidConfiguration,
            "Invalid numera.engine_family registration extension.",
        )),
    }
}

pub(crate) fn validate_profile_family(
    engine: EngineFamily,
    data: &std::path::Path,
) -> Result<(), CoreError> {
    match engine {
        EngineFamily::Firefox => engine_firefox::validate_firefox_profile_dir(data),
        EngineFamily::Chromium
            if data.join("prefs.js").exists() && data.join("compatibility.ini").exists() =>
        {
            Err(error(
                ErrorCode::IncompatibleProfileData,
                "Firefox profile data cannot be used with Chromium.",
            ))
        }
        EngineFamily::Chromium => Ok(()),
    }
}

pub(crate) fn native_profile_format(engine: EngineFamily) -> &'static str {
    match engine {
        EngineFamily::Chromium => "chromium-v1",
        EngineFamily::Firefox => "firefox-v1",
    }
}

pub(crate) fn resolve_device_fields(
    snapshot: &LaunchSnapshot,
    extensions: &BTreeMap<String, Value>,
    engine_family: EngineFamily,
    warnings: &mut Vec<String>,
) -> Result<BTreeMap<String, EffectiveFieldValue>, CoreError> {
    use core_domain::{DeviceMode, EffectiveFieldOrigin, HostPlatform};
    use core_identity::device_catalog::{
        DeviceOrientation, DevicePresetId, DeviceStrictness, EngineBuild, HoverCapability,
        PointerAccuracy, builtin_catalog, resolve_device_with_overrides,
    };
    let invalid = |message| error(ErrorCode::InvalidConfiguration, message);
    let catalog = builtin_catalog()?;
    let host_platform = HostPlatform::current().unwrap_or(HostPlatform::LinuxX8664);
    let preset_id = match extensions.get("numera.device_preset_id") {
        Some(Value::String(id)) => DevicePresetId::parse(id.as_str())?,
        Some(_) => return Err(invalid("Device preset ID must be a string.")),
        None => catalog.default_preset_id(snapshot.device_mode, host_platform)?,
    };
    let preset = catalog
        .preset(&preset_id)
        .ok_or_else(|| invalid("Unknown device preset ID."))?;
    if preset.device_mode != snapshot.device_mode {
        return Err(invalid(
            "Device preset does not match the requested device mode.",
        ));
    }
    let engine_build = EngineBuild {
        engine_family,
        engine_version: match engine_family {
            EngineFamily::Chromium if cfg!(windows) => "159.0.8154.34",
            EngineFamily::Chromium => "158.0.8127.88",
            EngineFamily::Firefox => "161.0",
        }
        .into(),
        host_platform,
    };
    let identity = &snapshot.identity;
    let (strictness, strictness_name) = if identity.strict {
        (DeviceStrictness::Strict, "strict")
    } else {
        (DeviceStrictness::TestingOnly, "testing_only")
    };
    let orientation = identity
        .orientation
        .as_deref()
        .map(DeviceOrientation::parse_str)
        .transpose()?;
    let interaction =
        if identity.touch.is_some() || identity.pointer.is_some() || identity.hover.is_some() {
            let mut interaction = preset.interaction;
            match identity.touch {
                Some(false) => interaction.max_touch_points = 0,
                Some(true) if interaction.max_touch_points == 0 => interaction.max_touch_points = 5,
                _ => {}
            }
            if let Some(pointer) = identity.pointer.as_deref() {
                let pointer = PointerAccuracy::parse_str(pointer)?;
                interaction.pointer = pointer;
                interaction.any_pointer = pointer;
            }
            if let Some(hover) = identity.hover {
                let hover = if hover {
                    HoverCapability::Hover
                } else {
                    HoverCapability::None
                };
                interaction.hover = hover;
                interaction.any_hover = hover;
            }
            Some(interaction)
        } else {
            None
        };
    let device = resolve_device_with_overrides(
        &catalog,
        &preset_id,
        &engine_build,
        strictness,
        orientation,
        interaction,
    )?;
    if device.testing_only_accepted {
        warnings.push("testing_only device simulation is active; it does not provide an Apple Safari or WebKit runtime.".into());
    }
    let mode = match device.device_mode {
        DeviceMode::Desktop => "desktop",
        DeviceMode::AndroidEmulated => "android-emulated",
        DeviceMode::IosEmulated => "ios-emulated",
    };
    let interaction = device.interaction;
    let evidence = device.evidence;
    Ok([
        ("device_preset_id", device.preset_id.as_str().into()),
        ("device_catalog_version", evidence.catalog_version),
        ("device_mode", mode.into()),
        ("device_strictness", strictness_name.into()),
        (
            "device_orientation",
            device.orientation.css_media_orientation().into(),
        ),
        (
            "device_orientation_type",
            device.orientation.screen_orientation_type().into(),
        ),
        (
            "device_orientation_angle",
            device.orientation.screen_orientation_angle().to_string(),
        ),
        (
            "device_pointer",
            interaction.pointer.as_css_keyword().into(),
        ),
        (
            "device_any_pointer",
            interaction.any_pointer.as_css_keyword().into(),
        ),
        ("device_hover", interaction.hover.as_css_keyword().into()),
        (
            "device_any_hover",
            interaction.any_hover.as_css_keyword().into(),
        ),
        (
            "device_max_touch_points",
            interaction.max_touch_points.to_string(),
        ),
        ("device_runtime_claim", evidence.runtime_identity_claim),
        (
            "device_claims_safari_runtime",
            evidence.claims_safari_webkit_runtime.to_string(),
        ),
        (
            "device_claims_genuine_phone",
            evidence.claims_genuine_phone.to_string(),
        ),
        (
            "device_ua_client_hints_supported",
            evidence.ua_client_hints_supported.to_string(),
        ),
        ("device_limitations", evidence.limitations.join("; ")),
    ]
    .into_iter()
    .map(|(key, value)| {
        (
            key.into(),
            EffectiveFieldValue {
                value,
                origin: EffectiveFieldOrigin::Configured,
                limitation: None,
            },
        )
    })
    .collect())
}
