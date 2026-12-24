use std::collections::BTreeMap;

use core_contracts::{CoreError, MediaDevicesMode, WebRtcIpPolicy};
use core_domain::{DesktopOsProfile, ErrorCode};
use core_identity::{EffectiveIdentity, GraphicsBackendReport};
use serde::{Deserialize, Serialize};

use crate::{FirefoxPrefValue, contains_line_break_or_control, core_error};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirefoxIdentityPrefs {
    pub prefs: BTreeMap<String, FirefoxPrefValue>,
    pub env_overrides: BTreeMap<String, String>,
    pub graphics: GraphicsBackendReport,
    /// This configuration leaves acceleration enabled; actual status is in `graphics`.
    pub gpu_acceleration_preserved: bool,
}

fn invalid(message: &'static str) -> CoreError {
    core_error(ErrorCode::InvalidConfiguration, message)
}

fn validate_wave_fields(identity: &EffectiveIdentity) -> Result<(), CoreError> {
    let hint_platform = identity
        .ua_client_hints
        .as_ref()
        .and_then(|hints| hints.platform.as_deref());
    if [
        identity.canvas_seed.as_deref(),
        identity.audio_seed.as_deref(),
        identity.webgl_vendor.as_deref(),
        identity.webgl_renderer.as_deref(),
        hint_platform,
    ]
    .into_iter()
    .flatten()
    .any(contains_line_break_or_control)
    {
        return Err(invalid(
            "Firefox identity fields cannot contain control characters or line breaks.",
        ));
    }
    if let Some(geo) = &identity.geolocation
        && !((-90.0..=90.0).contains(&geo.latitude)
            && (-180.0..=180.0).contains(&geo.longitude)
            && geo.accuracy_meters > 0.0
            && geo.accuracy_meters <= 100_000.0)
    {
        // Range checks are false for NaN and infinities, so finiteness is covered.
        return Err(invalid("Firefox geolocation values are out of range."));
    }
    let list_ok = |list: &Option<Vec<String>>, banned: &[char]| {
        list.iter().flatten().all(|item| {
            !item.is_empty() && !contains_line_break_or_control(item) && !item.contains(banned)
        })
    };
    if !list_ok(&identity.font_allowlist, &[',', ';']) || !list_ok(&identity.speech_voices, &[','])
    {
        return Err(invalid(
            "Firefox font and voice lists cannot hold empty, control, or separator characters.",
        ));
    }
    Ok(())
}

pub fn build_firefox_identity_prefs(
    identity: &EffectiveIdentity,
) -> Result<FirefoxIdentityPrefs, CoreError> {
    identity.geometry.validate()?;
    identity.graphics.validate()?;
    if [&identity.language, &identity.timezone, &identity.user_agent]
        .into_iter()
        .any(|value| contains_line_break_or_control(value))
    {
        return Err(invalid(
            "Firefox identity fields cannot contain control characters or line breaks.",
        ));
    }
    validate_wave_fields(identity)?;
    use FirefoxPrefValue::{Bool, Int, Str};
    let geometry = &identity.geometry;
    let (platform, oscpu) = match identity.desktop_os_profile {
        DesktopOsProfile::Windows => ("Win32", "Windows NT 10.0; Win64; x64"),
        DesktopOsProfile::Linux => ("Linux x86_64", "Linux x86_64"),
        DesktopOsProfile::Macos => ("MacIntel", "Intel Mac OS X 10.15"),
    };
    let platform = identity
        .ua_client_hints
        .as_ref()
        .and_then(|hints| hints.platform.clone())
        .unwrap_or_else(|| platform.into());
    let mut prefs: BTreeMap<String, FirefoxPrefValue> = BTreeMap::from([
        (
            "intl.accept_languages".into(),
            Str(identity.language.clone()),
        ),
        ("layers.acceleration.disabled".into(), Bool(false)),
        (
            "gfx.webrender.software".into(),
            Bool(!identity.graphics.hardware_accelerated),
        ),
        (
            "layout.css.devPixelsPerPx".into(),
            Str(format!("{:.2}", geometry.device_pixel_ratio)),
        ),
        (
            "general.useragent.override".into(),
            Str(identity.user_agent.clone()),
        ),
        (
            "numera.identity.timezone".into(),
            Str(identity.timezone.clone()),
        ),
        (
            "numera.identity.locale".into(),
            Str(identity.language.clone()),
        ),
        (
            "intl.locale.requested".into(),
            Str(identity.language.clone()),
        ),
        (
            "numera.identity.screen.width".into(),
            Int(i64::from(geometry.screen_width)),
        ),
        (
            "numera.identity.screen.height".into(),
            Int(i64::from(geometry.screen_height)),
        ),
        (
            "numera.identity.screen.availWidth".into(),
            Int(i64::from(geometry.avail_width)),
        ),
        (
            "numera.identity.screen.availHeight".into(),
            Int(i64::from(geometry.avail_height)),
        ),
        (
            "numera.identity.hardwareConcurrency".into(),
            Int(i64::from(identity.hardware_concurrency)),
        ),
        ("general.platform.override".into(), Str(platform)),
        ("general.oscpu.override".into(), Str(oscpu.into())),
    ]);
    let mut set = |key: &str, value: FirefoxPrefValue| {
        prefs.insert(key.into(), value);
    };
    if let Some(geo) = &identity.geolocation {
        set("geo.enabled", Bool(true));
        set("geo.provider.ms-windows-location", Bool(false));
        set("geo.provider.use_geoclue", Bool(false));
        set(
            "geo.provider.network.url",
            Str(format!(
                "data:application/json,{{\"location\":{{\"lat\":{},\"lng\":{}}},\"accuracy\":{}}}",
                geo.latitude, geo.longitude, geo.accuracy_meters
            )),
        );
    }
    if let Some(policy) = &identity.webrtc_policy {
        let ice = "media.peerconnection.ice";
        set(&format!("{ice}.obfuscate_host_addresses"), Bool(true));
        if !matches!(policy, WebRtcIpPolicy::Default) {
            set(&format!("{ice}.no_host"), Bool(true));
            set(&format!("{ice}.default_address_only"), Bool(true));
        }
        if matches!(policy, WebRtcIpPolicy::DisableNonProxiedUdp) {
            set(&format!("{ice}.proxy_only_if_behind_proxy"), Bool(true));
        }
    }
    if let Some(list) = identity.font_allowlist.as_ref().filter(|l| !l.is_empty()) {
        set("font.system.whitelist", Str(list.join(",")));
    }
    if let Some(seed) = &identity.canvas_seed {
        set("numera.identity.canvas.seed", Str(seed.clone()));
        set("privacy.fingerprintingProtection", Bool(true));
        set(
            "privacy.fingerprintingProtection.overrides",
            Str("-AllTargets,+CanvasRandomization,+WebGLRandomization".into()),
        );
    }
    if let Some(seed) = &identity.audio_seed {
        set("numera.identity.audio.seed", Str(seed.clone()));
    }
    if let Some(vendor) = &identity.webgl_vendor {
        set("numera.identity.webgl.vendor", Str(vendor.clone()));
        set("webgl.override-unmasked-vendor", Str(vendor.clone()));
        set("webgl.sanitize-unmasked-renderer", Bool(false));
    }
    if let Some(renderer) = &identity.webgl_renderer {
        set("numera.identity.webgl.renderer", Str(renderer.clone()));
        set("webgl.override-unmasked-renderer", Str(renderer.clone()));
        set("webgl.sanitize-unmasked-renderer", Bool(false));
    }
    if let Some(n) = identity.webgl_max_texture_size {
        set("numera.identity.webgl.maxTextureSize", Int(i64::from(n)));
    }
    if let Some(mode) = &identity.media_devices_mode {
        let mode = match mode {
            MediaDevicesMode::Default => "default",
            MediaDevicesMode::MinimalLabels => "minimal_labels",
            MediaDevicesMode::Empty => "empty",
        };
        set("numera.identity.mediaDevices.mode", Str(mode.into()));
    }
    if let Some(list) = identity.speech_voices.as_ref().filter(|l| !l.is_empty()) {
        set("numera.identity.speech.voices", Str(list.join(",")));
    }
    if let Some(d) = identity.color_depth {
        set("numera.identity.screen.colorDepth", Int(i64::from(d)));
    }
    if let Some(pos) = &identity.screen_avail_offset {
        set("numera.identity.screen.availLeft", Int(i64::from(pos.x)));
        set("numera.identity.screen.availTop", Int(i64::from(pos.y)));
    }
    if let Some(w) = &identity.window_outer {
        set("numera.identity.window.outerWidth", Int(i64::from(w.width)));
        set(
            "numera.identity.window.outerHeight",
            Int(i64::from(w.height)),
        );
    }
    if let Some(p) = &identity.window_position {
        set("numera.identity.window.screenX", Int(i64::from(p.x)));
        set("numera.identity.window.screenY", Int(i64::from(p.y)));
    }
    if let Some(n) = identity.max_touch_points {
        set("numera.identity.maxTouchPoints", Int(i64::from(n)));
    }
    crate::identity_parity::validate_and_emit_parity(identity, &mut prefs)?;
    Ok(FirefoxIdentityPrefs {
        prefs,
        env_overrides: BTreeMap::from([("TZ".into(), identity.timezone.clone())]),
        graphics: identity.graphics.clone(),
        gpu_acceleration_preserved: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_user_js;
    use core_contracts::{
        GeolocationRequest, ScreenPositionRequest, ScreenRequest, UserAgentClientHintsRequest,
    };
    use core_identity::{DerivationRevision, GraphicsBackend, ScreenGeometry};

    fn identity() -> EffectiveIdentity {
        EffectiveIdentity {
            profile_seed_digest: "0".repeat(64),
            derivation_revision: DerivationRevision::default(),
            desktop_os_profile: DesktopOsProfile::Linux,
            language: "en-US".into(),
            timezone: "Etc/UTC".into(),
            user_agent: "Firefox fixture".into(),
            geometry: ScreenGeometry {
                screen_width: 1920,
                screen_height: 1080,
                avail_width: 1920,
                avail_height: 1080,
                viewport_width: 1280,
                viewport_height: 720,
                device_pixel_ratio: 1.5,
            },
            hardware_concurrency: 8,
            device_memory_gib: 8,
            graphics: GraphicsBackendReport {
                backend: GraphicsBackend::Unknown,
                vendor: String::new(),
                renderer: String::new(),
                hardware_accelerated: false,
                fallback_reason: Some("graphics_probe_not_attached_to_gpu_host".into()),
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
            http_client_hints: None,
            webgl_params: None,
            audio_profile: None,
            media_codecs: None,
            battery: None,
            network_info: None,
            match_media: None,
            screen_orientation: None,
            webrtc_public_ip: None,
            client_rects_seed: None,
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

    fn str_pref(prefs: &BTreeMap<String, FirefoxPrefValue>, key: &str) -> Option<String> {
        match prefs.get(key) {
            Some(FirefoxPrefValue::Str(value)) => Some(value.clone()),
            _ => None,
        }
    }

    #[test]
    fn user_js_is_sorted_typed_and_escaped() -> Result<(), CoreError> {
        let mut identity = identity();
        identity.user_agent = r#"Firefox "fixture""#.into();
        let configured = build_firefox_identity_prefs(&identity)?;
        assert_eq!(
            render_user_js(&configured.prefs)?,
            concat!(
                "user_pref(\"general.oscpu.override\", \"Linux x86_64\");\n",
                "user_pref(\"general.platform.override\", \"Linux x86_64\");\n",
                "user_pref(\"general.useragent.override\", \"Firefox \\\"fixture\\\"\");\n",
                "user_pref(\"gfx.webrender.software\", true);\n",
                "user_pref(\"intl.accept_languages\", \"en-US\");\n",
                "user_pref(\"intl.locale.requested\", \"en-US\");\n",
                "user_pref(\"layers.acceleration.disabled\", false);\n",
                "user_pref(\"layout.css.devPixelsPerPx\", \"1.50\");\n",
                "user_pref(\"numera.identity.hardwareConcurrency\", 8);\n",
                "user_pref(\"numera.identity.locale\", \"en-US\");\n",
                "user_pref(\"numera.identity.screen.availHeight\", 1080);\n",
                "user_pref(\"numera.identity.screen.availWidth\", 1920);\n",
                "user_pref(\"numera.identity.screen.height\", 1080);\n",
                "user_pref(\"numera.identity.screen.width\", 1920);\n",
                "user_pref(\"numera.identity.timezone\", \"Etc/UTC\");\n",
            )
        );
        assert_eq!(
            configured.env_overrides.get("TZ").map(String::as_str),
            Some("Etc/UTC")
        );
        Ok(())
    }

    #[test]
    fn identity_and_user_js_reject_control_characters() {
        let mut identity = identity();
        identity.timezone = "Etc/UTC\nother".into();
        let error = build_firefox_identity_prefs(&identity)
            .err()
            .map(|error| error.code);
        assert_eq!(error, Some(ErrorCode::InvalidConfiguration));
        for (name, value) in [("bad name", "plain"), ("valid.name", "bad\u{2028}value")] {
            let prefs = BTreeMap::from([(name.into(), FirefoxPrefValue::Str(value.into()))]);
            assert!(render_user_js(&prefs).is_err());
        }
    }

    #[test]
    fn graphics_report_is_forwarded_and_acceleration_is_not_disabled() -> Result<(), CoreError> {
        let mut identity = identity();
        for accelerated in [false, true] {
            if accelerated {
                identity.graphics.backend = GraphicsBackend::Vulkan;
                identity.graphics.hardware_accelerated = true;
                identity.graphics.fallback_reason = None;
            }
            let configured = build_firefox_identity_prefs(&identity)?;
            assert!(configured.gpu_acceleration_preserved);
            assert_eq!(configured.graphics, identity.graphics);
            assert_eq!(
                configured.prefs.get("layers.acceleration.disabled"),
                Some(&FirefoxPrefValue::Bool(false))
            );
            assert_eq!(
                configured.prefs.get("gfx.webrender.software"),
                Some(&FirefoxPrefValue::Bool(!accelerated))
            );
        }
        Ok(())
    }

    #[test]
    fn os_profiles_map_platform_and_client_hints_override() -> Result<(), CoreError> {
        for (os, platform, oscpu) in [
            (
                DesktopOsProfile::Windows,
                "Win32",
                "Windows NT 10.0; Win64; x64",
            ),
            (DesktopOsProfile::Macos, "MacIntel", "Intel Mac OS X 10.15"),
        ] {
            let mut identity = identity();
            identity.desktop_os_profile = os;
            let prefs = build_firefox_identity_prefs(&identity)?.prefs;
            assert_eq!(
                str_pref(&prefs, "general.platform.override").as_deref(),
                Some(platform)
            );
            assert_eq!(
                str_pref(&prefs, "general.oscpu.override").as_deref(),
                Some(oscpu)
            );
        }
        let mut identity = identity();
        identity.ua_client_hints = Some(UserAgentClientHintsRequest {
            platform: Some("Hint".into()),
            platform_version: None,
            architecture: None,
            model: None,
            bitness: None,
            wow64: None,
            mobile: None,
        });
        let prefs = build_firefox_identity_prefs(&identity)?.prefs;
        assert_eq!(
            str_pref(&prefs, "general.platform.override").as_deref(),
            Some("Hint")
        );
        Ok(())
    }

    #[test]
    fn wave_prefs_are_emitted_only_when_set() -> Result<(), CoreError> {
        use FirefoxPrefValue::{Bool, Int, Str};
        let mut identity = identity();
        identity.geolocation = Some(GeolocationRequest {
            latitude: 35.5,
            longitude: -10.25,
            accuracy_meters: 20.0,
        });
        identity.webrtc_policy = Some(WebRtcIpPolicy::DisableNonProxiedUdp);
        identity.font_allowlist = Some(vec!["Arial".into(), "Noto Sans".into()]);
        identity.canvas_seed = Some("c".repeat(64));
        identity.audio_seed = Some("a".repeat(64));
        identity.webgl_vendor = Some("Vendor".into());
        identity.webgl_renderer = Some("Renderer".into());
        identity.webgl_max_texture_size = Some(16384);
        identity.media_devices_mode = Some(MediaDevicesMode::MinimalLabels);
        identity.speech_voices = Some(vec!["Anna".into(), "Bob".into()]);
        identity.color_depth = Some(24);
        identity.screen_avail_offset = Some(ScreenPositionRequest { x: 0, y: 40 });
        identity.window_outer = Some(ScreenRequest {
            width: 1280,
            height: 800,
        });
        identity.window_position = Some(ScreenPositionRequest { x: 10, y: -5 });
        identity.max_touch_points = Some(5);
        let prefs = build_firefox_identity_prefs(&identity)?.prefs;
        let expected = [
            ("geo.enabled", Bool(true)),
            ("geo.provider.ms-windows-location", Bool(false)),
            ("geo.provider.use_geoclue", Bool(false)),
            (
                "geo.provider.network.url",
                Str(
                    "data:application/json,{\"location\":{\"lat\":35.5,\"lng\":-10.25},\"accuracy\":20}"
                        .into(),
                ),
            ),
            ("media.peerconnection.ice.no_host", Bool(true)),
            ("media.peerconnection.ice.default_address_only", Bool(true)),
            (
                "media.peerconnection.ice.obfuscate_host_addresses",
                Bool(true),
            ),
            (
                "media.peerconnection.ice.proxy_only_if_behind_proxy",
                Bool(true),
            ),
            ("font.system.whitelist", Str("Arial,Noto Sans".into())),
            ("numera.identity.canvas.seed", Str("c".repeat(64))),
            ("privacy.fingerprintingProtection", Bool(true)),
            (
                "privacy.fingerprintingProtection.overrides",
                Str("-AllTargets,+CanvasRandomization,+WebGLRandomization".into()),
            ),
            ("numera.identity.audio.seed", Str("a".repeat(64))),
            ("numera.identity.webgl.vendor", Str("Vendor".into())),
            ("webgl.override-unmasked-vendor", Str("Vendor".into())),
            ("webgl.sanitize-unmasked-renderer", Bool(false)),
            ("numera.identity.webgl.renderer", Str("Renderer".into())),
            ("webgl.override-unmasked-renderer", Str("Renderer".into())),
            ("numera.identity.webgl.maxTextureSize", Int(16384)),
            (
                "numera.identity.mediaDevices.mode",
                Str("minimal_labels".into()),
            ),
            ("numera.identity.speech.voices", Str("Anna,Bob".into())),
            ("numera.identity.screen.colorDepth", Int(24)),
            ("numera.identity.screen.availLeft", Int(0)),
            ("numera.identity.screen.availTop", Int(40)),
            ("numera.identity.window.outerWidth", Int(1280)),
            ("numera.identity.window.outerHeight", Int(800)),
            ("numera.identity.window.screenX", Int(10)),
            ("numera.identity.window.screenY", Int(-5)),
            ("numera.identity.maxTouchPoints", Int(5)),
        ];
        for (key, value) in expected {
            assert_eq!(prefs.get(key), Some(&value), "{key}");
        }
        assert!(render_user_js(&prefs)?.contains("user_pref(\"geo.enabled\", true);"));
        let base = build_firefox_identity_prefs(&self::identity())?.prefs;
        assert!(
            !base
                .keys()
                .any(|k| k.starts_with("geo.") || k.starts_with("webgl."))
        );
        Ok(())
    }

    #[test]
    fn webrtc_policy_levels_map_to_ice_prefs() -> Result<(), CoreError> {
        let count = |policy| -> Result<usize, CoreError> {
            let mut identity = identity();
            identity.webrtc_policy = Some(policy);
            Ok(build_firefox_identity_prefs(&identity)?
                .prefs
                .keys()
                .filter(|k| k.starts_with("media.peerconnection.ice."))
                .count())
        };
        assert_eq!(count(WebRtcIpPolicy::Default)?, 1);
        assert_eq!(count(WebRtcIpPolicy::DefaultPublicInterfaceOnly)?, 3);
        assert_eq!(count(WebRtcIpPolicy::DisableNonProxiedUdp)?, 4);
        Ok(())
    }

    #[test]
    fn wave_fields_reject_invalid_values() {
        fn geo(latitude: f64, accuracy_meters: f64) -> GeolocationRequest {
            GeolocationRequest {
                latitude,
                longitude: 0.0,
                accuracy_meters,
            }
        }
        let cases: [fn(&mut EffectiveIdentity); 9] = [
            |i| i.webgl_vendor = Some("a\nb".into()),
            |i| i.canvas_seed = Some("a\u{0}".into()),
            |i| i.font_allowlist = Some(vec!["a,b".into()]),
            |i| i.font_allowlist = Some(vec!["a;b".into()]),
            |i| i.speech_voices = Some(vec!["a,b".into()]),
            |i| i.speech_voices = Some(vec![String::new()]),
            |i| i.geolocation = Some(geo(f64::NAN, 1.0)),
            |i| i.geolocation = Some(geo(91.0, 1.0)),
            |i| i.geolocation = Some(geo(0.0, 0.0)),
        ];
        for mutate in cases {
            let mut identity = identity();
            mutate(&mut identity);
            assert_eq!(
                build_firefox_identity_prefs(&identity)
                    .err()
                    .map(|e| e.code),
                Some(ErrorCode::InvalidConfiguration)
            );
        }
    }
}
