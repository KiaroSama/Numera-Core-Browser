//! Chromium launch arguments for validated profile identity settings.

use std::collections::BTreeMap;

use core_contracts::CoreError;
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
        if value.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
            return Err(CoreError {
                code: ErrorCode::InvalidConfiguration,
                message: format!("Chromium {name} contains a control character or line break."),
                retry_hint: RetryHint::Never,
                operation_id: None,
                safe_details: BTreeMap::new(),
            });
        }
    }
    Ok(ChromiumIdentityPolicy {
        cli_args: vec![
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
        env_overrides: BTreeMap::from([("TZ".to_owned(), identity.timezone.clone())]),
        graphics: identity.graphics.clone(),
        gpu_acceleration_preserved: true,
    })
}

#[cfg(test)]
mod tests {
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
            ]
        );
        assert_eq!(
            policy.env_overrides,
            BTreeMap::from([("TZ".into(), "Europe/London".into())])
        );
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
}
