use core_contracts::CoreError;
use core_domain::ErrorCode;
use serde::{Deserialize, Serialize};

use crate::{EffectiveIdentity, GraphicsBackend, error};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionContextKind {
    TopDocument,
    CrossOriginFrame,
    Popup,
    DedicatedWorker,
    SharedWorker,
    ServiceWorker,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextObservation {
    pub context: ExecutionContextKind,
    pub language: String,
    pub timezone: String,
    pub user_agent: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub device_pixel_ratio: f64,
    pub hardware_concurrency: u32,
    pub device_memory_gib: u32,
    pub graphics_backend: GraphicsBackend,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationSet {
    pub observations: Vec<ContextObservation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityMismatch {
    pub context: ExecutionContextKind,
    pub field: String,
    pub expected: String,
    pub observed: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityEvidence {
    pub passed: bool,
    pub checked_contexts: usize,
    pub mismatches: Vec<IdentityMismatch>,
}

pub fn verify_observed_identity(
    expected: &EffectiveIdentity,
    observed: &ObservationSet,
) -> Result<IdentityEvidence, CoreError> {
    if observed.observations.is_empty() {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "At least one identity observation is required.",
        ));
    }

    let geometry = &expected.geometry;
    let mut mismatches = Vec::new();
    for actual in &observed.observations {
        let mut mismatch = |field: &str, expected: String, observed: String| {
            mismatches.push(IdentityMismatch {
                context: actual.context,
                field: field.into(),
                expected,
                observed,
            });
        };
        for (field, expected, observed) in [
            ("language", &expected.language, &actual.language),
            ("timezone", &expected.timezone, &actual.timezone),
            ("user_agent", &expected.user_agent, &actual.user_agent),
        ] {
            if expected != observed {
                mismatch(field, expected.clone(), observed.clone());
            }
        }
        for (field, expected, observed) in [
            ("screen_width", geometry.screen_width, actual.screen_width),
            (
                "screen_height",
                geometry.screen_height,
                actual.screen_height,
            ),
            (
                "viewport_width",
                geometry.viewport_width,
                actual.viewport_width,
            ),
            (
                "viewport_height",
                geometry.viewport_height,
                actual.viewport_height,
            ),
            (
                "hardware_concurrency",
                expected.hardware_concurrency,
                actual.hardware_concurrency,
            ),
            (
                "device_memory_gib",
                expected.device_memory_gib,
                actual.device_memory_gib,
            ),
        ] {
            if expected != observed {
                mismatch(field, expected.to_string(), observed.to_string());
            }
        }
        if !actual.device_pixel_ratio.is_finite()
            || !geometry.device_pixel_ratio.is_finite()
            || (actual.device_pixel_ratio - geometry.device_pixel_ratio).abs() > 1e-6
        {
            mismatch(
                "device_pixel_ratio",
                geometry.device_pixel_ratio.to_string(),
                actual.device_pixel_ratio.to_string(),
            );
        }
        if expected.graphics.backend != actual.graphics_backend {
            mismatch(
                "graphics_backend",
                format!("{:?}", expected.graphics.backend),
                format!("{:?}", actual.graphics_backend),
            );
        }
    }
    Ok(IdentityEvidence {
        passed: mismatches.is_empty(),
        checked_contexts: observed.observations.len(),
        mismatches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EngineCapabilities, HostFacts, resolve_identity};
    use core_contracts::IdentityRequest;
    use core_domain::IdentitySeed;

    #[test]
    fn records_drift_in_each_observation() -> Result<(), CoreError> {
        let request = IdentityRequest {
            schema_revision: 1,
            seed: IdentitySeed::from_raw_bytes([1; 32]),
            desktop_os_profile: None,
            language: Some("en-US".into()),
            timezone: Some("UTC".into()),
            screen: None,
            viewport: None,
            device_pixel_ratio: Some(1.5),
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
        };
        let expected = resolve_identity(
            &request,
            &EngineCapabilities::chromium_default(),
            &HostFacts::for_current_host(),
            &[],
        )?;
        let geometry = &expected.geometry;
        let top = ContextObservation {
            context: ExecutionContextKind::TopDocument,
            language: expected.language.clone(),
            timezone: expected.timezone.clone(),
            user_agent: expected.user_agent.clone(),
            screen_width: geometry.screen_width,
            screen_height: geometry.screen_height,
            viewport_width: geometry.viewport_width,
            viewport_height: geometry.viewport_height,
            device_pixel_ratio: geometry.device_pixel_ratio + 0.000_000_1,
            hardware_concurrency: expected.hardware_concurrency,
            device_memory_gib: expected.device_memory_gib,
            graphics_backend: expected.graphics.backend,
        };
        let worker = ContextObservation {
            context: ExecutionContextKind::ServiceWorker,
            timezone: "Etc/GMT+1".into(),
            device_pixel_ratio: f64::NAN,
            ..top.clone()
        };
        let evidence = verify_observed_identity(
            &expected,
            &ObservationSet {
                observations: vec![top, worker],
            },
        )?;
        assert!(!evidence.passed);
        assert_eq!(evidence.checked_contexts, 2);
        assert_eq!(evidence.mismatches.len(), 2);
        assert!(
            evidence
                .mismatches
                .iter()
                .all(|mismatch| mismatch.context == ExecutionContextKind::ServiceWorker)
        );
        assert!(
            verify_observed_identity(
                &expected,
                &ObservationSet {
                    observations: Vec::new()
                }
            )
            .is_err()
        );
        Ok(())
    }
}
