use std::collections::BTreeMap;

use core_contracts::CoreError;
use core_domain::ErrorCode;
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

pub fn build_firefox_identity_prefs(
    identity: &EffectiveIdentity,
) -> Result<FirefoxIdentityPrefs, CoreError> {
    identity.geometry.validate()?;
    identity.graphics.validate()?;
    if [&identity.language, &identity.timezone, &identity.user_agent]
        .into_iter()
        .any(|value| contains_line_break_or_control(value))
    {
        return Err(core_error(
            ErrorCode::InvalidConfiguration,
            "Firefox identity fields cannot contain control characters or line breaks.",
        ));
    }
    use FirefoxPrefValue::{Bool, Str};
    let prefs = BTreeMap::from([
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
            Str(format!("{:.2}", identity.geometry.device_pixel_ratio)),
        ),
        (
            "general.useragent.override".into(),
            Str(identity.user_agent.clone()),
        ),
    ]);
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
    use core_domain::DesktopOsProfile;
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
                "user_pref(\"general.useragent.override\", \"Firefox \\\"fixture\\\"\");\n",
                "user_pref(\"gfx.webrender.software\", true);\n",
                "user_pref(\"intl.accept_languages\", \"en-US\");\n",
                "user_pref(\"layers.acceleration.disabled\", false);\n",
                "user_pref(\"layout.css.devPixelsPerPx\", \"1.50\");\n",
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
}
