//! Chromium launch arguments for validated profile identity settings.

use std::collections::BTreeMap;

use core_contracts::{CoreError, MediaDevicesMode, WebRtcIpPolicy};
use core_domain::{ErrorCode, RetryHint};
use core_identity::{EffectiveIdentity, GraphicsBackendReport};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChromiumIdentityPolicy {
    pub cli_args: Vec<String>,
    pub env_overrides: BTreeMap<String, String>,
    pub graphics: GraphicsBackendReport,
    /// The policy does not disable hardware acceleration; see `graphics` for observed status.
    pub gpu_acceleration_preserved: bool,
}

pub(crate) fn invalid(message: String) -> CoreError {
    CoreError {
        code: ErrorCode::InvalidConfiguration,
        message,
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: BTreeMap::new(),
    }
}

pub(crate) fn check_text(name: &str, value: &str) -> Result<(), CoreError> {
    if value.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err(invalid(format!(
            "Chromium {name} contains a control character or line break."
        )));
    }
    Ok(())
}

pub(crate) fn check_list(
    name: &str,
    items: &[String],
    forbidden: &[char],
) -> Result<(), CoreError> {
    for item in items {
        check_text(name, item)?;
        if item.is_empty() || item.contains(forbidden) {
            return Err(invalid(format!("Chromium {name} has an invalid entry.")));
        }
    }
    Ok(())
}

fn navigator_platform(platform: &str) -> &str {
    match platform {
        "Windows" => "Win32",
        "Linux" => "Linux x86_64",
        "macOS" => "MacIntel",
        other => other,
    }
}

/// Collects each value as both a `--numera-*` switch and its `NUMERA_*` env fallback.
pub(crate) struct Emitter {
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl Emitter {
    pub(crate) fn put(&mut self, switch: &str, env: &str, value: impl ToString) {
        let value = value.to_string();
        self.args.push(format!("--{switch}={value}"));
        self.env.insert(env.to_owned(), value);
    }

    pub(crate) fn push_arg(&mut self, arg: impl Into<String>) {
        self.args.push(arg.into());
    }
}

pub fn build_chromium_identity_policy(
    identity: &EffectiveIdentity,
) -> Result<ChromiumIdentityPolicy, CoreError> {
    identity.geometry.validate()?;
    identity.graphics.validate()?;
    let geometry = &identity.geometry;
    for (name, value) in [
        ("language", identity.language.as_str()),
        ("timezone", identity.timezone.as_str()),
        ("user agent", identity.user_agent.as_str()),
    ] {
        check_text(name, value)?;
    }
    for (name, value) in [
        ("canvas seed", &identity.canvas_seed),
        ("audio seed", &identity.audio_seed),
        ("WebGL vendor", &identity.webgl_vendor),
        ("WebGL renderer", &identity.webgl_renderer),
    ] {
        if let Some(value) = value {
            check_text(name, value)?;
        }
    }
    if let Some(fonts) = &identity.font_allowlist {
        check_list("font allowlist", fonts, &[',', ';'])?;
    }
    if let Some(voices) = &identity.speech_voices {
        check_list("speech voices", voices, &[','])?;
    }
    if let Some(hints) = &identity.ua_client_hints {
        for value in [
            &hints.platform,
            &hints.platform_version,
            &hints.architecture,
            &hints.model,
            &hints.bitness,
        ]
        .into_iter()
        .flatten()
        {
            check_text("client hint", value)?;
        }
    }
    if let Some(geo) = &identity.geolocation {
        let ok = geo.latitude.is_finite()
            && (-90.0..=90.0).contains(&geo.latitude)
            && geo.longitude.is_finite()
            && (-180.0..=180.0).contains(&geo.longitude)
            && geo.accuracy_meters.is_finite()
            && geo.accuracy_meters > 0.0;
        if !ok {
            return Err(invalid("Chromium geolocation is out of range.".into()));
        }
    }

    let mut out = Emitter {
        args: vec![
            format!("--lang={}", identity.language),
            format!(
                "--window-size={},{}",
                geometry.viewport_width, geometry.viewport_height
            ),
            format!(
                "--force-device-scale-factor={}",
                geometry.device_pixel_ratio
            ),
            format!("--user-agent={}", identity.user_agent),
        ],
        env: BTreeMap::from([("TZ".to_owned(), identity.timezone.clone())]),
    };
    out.put("numera-timezone", "NUMERA_TIMEZONE", &identity.timezone);
    out.put("numera-languages", "NUMERA_LANGUAGES", &identity.language);
    out.put(
        "numera-screen-width",
        "NUMERA_SCREEN_WIDTH",
        geometry.screen_width,
    );
    out.put(
        "numera-screen-height",
        "NUMERA_SCREEN_HEIGHT",
        geometry.screen_height,
    );
    out.put(
        "numera-screen-avail-width",
        "NUMERA_SCREEN_AVAIL_WIDTH",
        geometry.avail_width,
    );
    out.put(
        "numera-screen-avail-height",
        "NUMERA_SCREEN_AVAIL_HEIGHT",
        geometry.avail_height,
    );
    out.put(
        "numera-hardware-concurrency",
        "NUMERA_HARDWARE_CONCURRENCY",
        identity.hardware_concurrency,
    );
    out.put(
        "numera-device-memory",
        "NUMERA_DEVICE_MEMORY",
        identity.device_memory_gib,
    );

    if let Some(policy) = identity.webrtc_policy {
        let value = match policy {
            WebRtcIpPolicy::Default => "default",
            WebRtcIpPolicy::DefaultPublicInterfaceOnly => "default_public_interface_only",
            WebRtcIpPolicy::DisableNonProxiedUdp => "disable_non_proxied_udp",
        };
        out.args
            .push(format!("--force-webrtc-ip-handling-policy={value}"));
    }
    if let Some(geo) = &identity.geolocation {
        out.put("numera-geo-lat", "NUMERA_GEO_LAT", geo.latitude);
        out.put("numera-geo-lon", "NUMERA_GEO_LON", geo.longitude);
        out.put(
            "numera-geo-accuracy",
            "NUMERA_GEO_ACCURACY",
            geo.accuracy_meters,
        );
    }
    if let Some(fonts) = identity.font_allowlist.as_ref().filter(|f| !f.is_empty()) {
        out.put(
            "numera-font-allowlist",
            "NUMERA_FONT_ALLOWLIST",
            fonts.join(","),
        );
    }
    if let Some(seed) = &identity.canvas_seed {
        out.put("numera-canvas-seed", "NUMERA_CANVAS_SEED", seed);
    }
    if let Some(seed) = &identity.audio_seed {
        out.put("numera-audio-seed", "NUMERA_AUDIO_SEED", seed);
    }
    if let Some(value) = &identity.webgl_vendor {
        out.put("numera-webgl-vendor", "NUMERA_WEBGL_VENDOR", value);
    }
    if let Some(value) = &identity.webgl_renderer {
        out.put("numera-webgl-renderer", "NUMERA_WEBGL_RENDERER", value);
    }
    if let Some(value) = identity.webgl_max_texture_size {
        out.put(
            "numera-webgl-max-texture-size",
            "NUMERA_WEBGL_MAX_TEXTURE_SIZE",
            value,
        );
    }
    if let Some(mode) = identity.media_devices_mode {
        let value = match mode {
            MediaDevicesMode::Default => "default",
            MediaDevicesMode::MinimalLabels => "minimal_labels",
            MediaDevicesMode::Empty => "empty",
        };
        out.put(
            "numera-media-devices-mode",
            "NUMERA_MEDIA_DEVICES_MODE",
            value,
        );
    }
    if let Some(voices) = identity.speech_voices.as_ref().filter(|v| !v.is_empty()) {
        out.put(
            "numera-speech-voices",
            "NUMERA_SPEECH_VOICES",
            voices.join(","),
        );
    }
    if let Some(depth) = identity.color_depth {
        out.put(
            "numera-screen-color-depth",
            "NUMERA_SCREEN_COLOR_DEPTH",
            depth,
        );
    }
    if let Some(offset) = &identity.screen_avail_offset {
        out.put(
            "numera-screen-avail-left",
            "NUMERA_SCREEN_AVAIL_LEFT",
            offset.x,
        );
        out.put(
            "numera-screen-avail-top",
            "NUMERA_SCREEN_AVAIL_TOP",
            offset.y,
        );
    }
    if let Some(outer) = &identity.window_outer {
        out.put(
            "numera-window-outer-width",
            "NUMERA_WINDOW_OUTER_WIDTH",
            outer.width,
        );
        out.put(
            "numera-window-outer-height",
            "NUMERA_WINDOW_OUTER_HEIGHT",
            outer.height,
        );
    }
    if let Some(position) = &identity.window_position {
        out.put(
            "numera-window-screen-x",
            "NUMERA_WINDOW_SCREEN_X",
            position.x,
        );
        out.put(
            "numera-window-screen-y",
            "NUMERA_WINDOW_SCREEN_Y",
            position.y,
        );
    }
    if let Some(points) = identity.max_touch_points {
        out.put("numera-max-touch-points", "NUMERA_MAX_TOUCH_POINTS", points);
    }
    if let Some(hints) = &identity.ua_client_hints {
        if let Some(platform) = &hints.platform {
            out.put("numera-ua-platform", "NUMERA_UA_PLATFORM", platform);
            out.put(
                "numera-navigator-platform",
                "NUMERA_NAVIGATOR_PLATFORM",
                navigator_platform(platform),
            );
        }
        for (switch, env, value) in [
            (
                "numera-ua-platform-version",
                "NUMERA_UA_PLATFORM_VERSION",
                &hints.platform_version,
            ),
            (
                "numera-ua-architecture",
                "NUMERA_UA_ARCHITECTURE",
                &hints.architecture,
            ),
            ("numera-ua-model", "NUMERA_UA_MODEL", &hints.model),
            ("numera-ua-bitness", "NUMERA_UA_BITNESS", &hints.bitness),
        ] {
            if let Some(value) = value {
                out.put(switch, env, value);
            }
        }
        if let Some(value) = hints.wow64 {
            out.put("numera-ua-wow64", "NUMERA_UA_WOW64", u8::from(value));
        }
        if let Some(value) = hints.mobile {
            out.put("numera-ua-mobile", "NUMERA_UA_MOBILE", u8::from(value));
        }
    }
    crate::identity_parity::validate_and_emit_parity(identity, &mut out)?;
    Ok(ChromiumIdentityPolicy {
        cli_args: out.args,
        env_overrides: out.env,
        graphics: identity.graphics.clone(),
        gpu_acceleration_preserved: true,
    })
}

#[cfg(test)]
mod tests {
    use core_contracts::{
        GeolocationRequest, ScreenPositionRequest, ScreenRequest, UserAgentClientHintsRequest,
    };
    use core_domain::DesktopOsProfile;
    use core_identity::{GraphicsBackend, ScreenGeometry};

    use super::*;

    fn identity() -> EffectiveIdentity {
        EffectiveIdentity {
            profile_seed_digest: "a".repeat(64),
            derivation_revision: Default::default(),
            desktop_os_profile: DesktopOsProfile::Linux,
            language: "en-GB".into(),
            timezone: "Europe/London".into(),
            user_agent: "Chromium fixture UA".into(),
            geometry: ScreenGeometry {
                screen_width: 1920,
                screen_height: 1080,
                avail_width: 1920,
                avail_height: 1040,
                viewport_width: 1440,
                viewport_height: 900,
                device_pixel_ratio: 1.25,
            },
            hardware_concurrency: 8,
            device_memory_gib: 8,
            graphics: GraphicsBackendReport {
                backend: GraphicsBackend::SwiftShader,
                vendor: "fixture vendor".into(),
                renderer: "fixture renderer".into(),
                hardware_accelerated: false,
                fallback_reason: Some("No hardware device in fixture.".into()),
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

    #[test]
    fn preserves_gpu_policy_and_copies_the_actual_graphics_report() -> Result<(), CoreError> {
        let mut identity = identity();
        for hardware in [false, true] {
            if hardware {
                identity.graphics.backend = GraphicsBackend::Vulkan;
                identity.graphics.hardware_accelerated = true;
                identity.graphics.fallback_reason = None;
            }
            let policy = build_chromium_identity_policy(&identity)?;
            assert!(policy.gpu_acceleration_preserved);
            assert_eq!(policy.graphics, identity.graphics);
            assert!(policy.cli_args.iter().all(|arg| {
                !["--disable-gpu", "--disable-gpu-compositing", "--no-sandbox"]
                    .contains(&arg.split('=').next().unwrap_or_default())
            }));
        }
        Ok(())
    }

    #[test]
    fn maps_coherent_identity_to_chromium_args_and_environment() -> Result<(), CoreError> {
        let policy = build_chromium_identity_policy(&identity())?;
        assert_eq!(
            policy.cli_args,
            [
                "--lang=en-GB",
                "--window-size=1440,900",
                "--force-device-scale-factor=1.25",
                "--user-agent=Chromium fixture UA",
                "--numera-timezone=Europe/London",
                "--numera-languages=en-GB",
                "--numera-screen-width=1920",
                "--numera-screen-height=1080",
                "--numera-screen-avail-width=1920",
                "--numera-screen-avail-height=1040",
                "--numera-hardware-concurrency=8",
                "--numera-device-memory=8",
            ]
        );
        assert_eq!(
            policy.env_overrides.get("TZ").map(String::as_str),
            Some("Europe/London")
        );
        assert_eq!(
            policy
                .env_overrides
                .get("NUMERA_SCREEN_AVAIL_HEIGHT")
                .map(String::as_str),
            Some("1040")
        );
        assert_eq!(policy.env_overrides.len(), 9);
        Ok(())
    }

    #[test]
    fn rejects_invalid_geometry_and_fabricated_hardware_acceleration() {
        let mut bad_geometry = identity();
        bad_geometry.geometry.viewport_width = bad_geometry.geometry.screen_width + 1;
        assert!(build_chromium_identity_policy(&bad_geometry).is_err());

        let mut bad_graphics = identity();
        bad_graphics.graphics.hardware_accelerated = true;
        bad_graphics.graphics.fallback_reason = None;
        assert!(build_chromium_identity_policy(&bad_graphics).is_err());
    }

    #[test]
    fn rejects_control_characters_and_line_breaks_in_identity_fields() {
        for mutate in [
            (|identity: &mut EffectiveIdentity| identity.language.push('\n'))
                as fn(&mut EffectiveIdentity),
            |identity| identity.timezone.push('\0'),
            |identity| identity.user_agent.push('\u{2028}'),
        ] {
            let mut identity = identity();
            mutate(&mut identity);
            let error = build_chromium_identity_policy(&identity).err();
            assert!(error.is_some_and(|error| error.code == ErrorCode::InvalidConfiguration));
        }
    }

    fn full() -> EffectiveIdentity {
        let mut id = identity();
        id.geolocation = Some(GeolocationRequest {
            latitude: 51.5,
            longitude: -0.12,
            accuracy_meters: 30.0,
        });
        id.webrtc_policy = Some(WebRtcIpPolicy::DisableNonProxiedUdp);
        id.font_allowlist = Some(vec!["Arial".into(), "Noto Sans".into()]);
        id.canvas_seed = Some("ab".repeat(32));
        id.audio_seed = Some("cd".repeat(32));
        id.webgl_vendor = Some("Vendor".into());
        id.webgl_renderer = Some("Renderer".into());
        id.webgl_max_texture_size = Some(16384);
        id.media_devices_mode = Some(MediaDevicesMode::MinimalLabels);
        id.speech_voices = Some(vec!["Voice A".into(), "Voice B".into()]);
        id.color_depth = Some(24);
        id.screen_avail_offset = Some(ScreenPositionRequest { x: 0, y: 40 });
        id.window_outer = Some(ScreenRequest {
            width: 1440,
            height: 980,
        });
        id.window_position = Some(ScreenPositionRequest { x: 10, y: 20 });
        id.max_touch_points = Some(5);
        id.ua_client_hints = Some(UserAgentClientHintsRequest {
            platform: Some("Windows".into()),
            platform_version: Some("15.0.0".into()),
            architecture: Some("x86".into()),
            model: Some("Model X".into()),
            bitness: Some("64".into()),
            wow64: Some(false),
            mobile: Some(true),
        });
        id
    }

    #[test]
    fn emits_all_optional_switches_with_matching_env() -> Result<(), CoreError> {
        let policy = build_chromium_identity_policy(&full())?;
        for expected in [
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--numera-geo-lat=51.5",
            "--numera-geo-lon=-0.12",
            "--numera-geo-accuracy=30",
            "--numera-font-allowlist=Arial,Noto Sans",
            "--numera-webgl-max-texture-size=16384",
            "--numera-media-devices-mode=minimal_labels",
            "--numera-speech-voices=Voice A,Voice B",
            "--numera-screen-color-depth=24",
            "--numera-screen-avail-left=0",
            "--numera-screen-avail-top=40",
            "--numera-window-outer-width=1440",
            "--numera-window-outer-height=980",
            "--numera-window-screen-x=10",
            "--numera-window-screen-y=20",
            "--numera-max-touch-points=5",
            "--numera-ua-platform=Windows",
            "--numera-navigator-platform=Win32",
            "--numera-ua-bitness=64",
            "--numera-ua-wow64=0",
            "--numera-ua-mobile=1",
        ] {
            assert!(
                policy.cli_args.iter().any(|a| a == expected),
                "missing {expected}"
            );
        }
        // Every --numera-* switch has a NUMERA_* env twin with the same value.
        for arg in policy
            .cli_args
            .iter()
            .filter(|a| a.starts_with("--numera-"))
        {
            let (flag, value) = arg.split_once('=').unwrap_or_default();
            let key = flag
                .trim_start_matches("--")
                .to_uppercase()
                .replace('-', "_");
            assert_eq!(
                policy.env_overrides.get(&key).map(String::as_str),
                Some(value),
                "{key}"
            );
        }
        assert_eq!(
            policy.env_overrides.get("NUMERA_CANVAS_SEED"),
            Some(&"ab".repeat(32))
        );
        Ok(())
    }

    #[test]
    fn maps_navigator_platform_names() {
        assert_eq!(navigator_platform("Linux"), "Linux x86_64");
        assert_eq!(navigator_platform("macOS"), "MacIntel");
        assert_eq!(navigator_platform("Other"), "Other");
    }

    #[test]
    fn rejects_unsafe_optional_fields() {
        type Mutate = fn(&mut EffectiveIdentity);
        let cases: [Mutate; 12] = [
            |i| i.canvas_seed = Some("a\nb".into()),
            |i| i.audio_seed = Some("a\u{2029}".into()),
            |i| i.webgl_vendor = Some("v\0".into()),
            |i| i.webgl_renderer = Some("r\u{2028}".into()),
            |i| i.font_allowlist = Some(vec!["a,b".into()]),
            |i| i.font_allowlist = Some(vec!["a;b".into()]),
            |i| i.speech_voices = Some(vec!["a,b".into()]),
            |i| i.speech_voices = Some(vec!["a\r".into()]),
            |i| {
                if let Some(h) = i.ua_client_hints.as_mut() {
                    h.model = Some("m\n".into());
                }
            },
            |i| {
                i.geolocation = Some(GeolocationRequest {
                    latitude: 91.0,
                    longitude: 0.0,
                    accuracy_meters: 1.0,
                })
            },
            |i| {
                i.geolocation = Some(GeolocationRequest {
                    latitude: 0.0,
                    longitude: f64::NAN,
                    accuracy_meters: 1.0,
                })
            },
            |i| {
                i.geolocation = Some(GeolocationRequest {
                    latitude: 0.0,
                    longitude: 0.0,
                    accuracy_meters: 0.0,
                })
            },
        ];
        for mutate in cases {
            let mut id = full();
            mutate(&mut id);
            let error = build_chromium_identity_policy(&id).err();
            assert!(error.is_some_and(|e| e.code == ErrorCode::InvalidConfiguration));
        }
    }
}
