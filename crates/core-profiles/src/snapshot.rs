use core_contracts::{CoreError, LaunchSnapshot, MAX_DEADLINE_MS, validate_identity_request};
use core_domain::{BuildPolicy, DeviceMode, ErrorCode};

use crate::{RegisteredProfile, error, store::validate_profile_format};

pub fn validate_launch_snapshot(
    snapshot: &LaunchSnapshot,
    profile: &RegisteredProfile,
) -> Result<(), CoreError> {
    if snapshot.profile_id != profile.profile_id {
        return Err(error(
            ErrorCode::AuthorizationDenied,
            "Launch snapshot does not match the registered profile.",
        ));
    }
    if snapshot.engine != profile.engine_family {
        return Err(error(
            ErrorCode::IncompatibleEngine,
            "Launch engine does not match the registered profile.",
        ));
    }
    validate_profile_format(profile)?;
    if snapshot.idempotency_key.trim().is_empty()
        || snapshot.authority_ref.trim().is_empty()
        || snapshot.identity.schema_revision == 0
        || validate_identity_request(&snapshot.identity).is_err()
        || (snapshot.identity.desktop_os_profile.is_some()
            && snapshot.device_mode != DeviceMode::Desktop)
        || snapshot
            .execution_budget_ms
            .is_some_and(|value| !(1..=MAX_DEADLINE_MS).contains(&value))
        || (snapshot.build_policy == BuildPolicy::PinnedDigest && snapshot.package_digest.is_none())
    {
        return Err(error(
            ErrorCode::InvalidConfiguration,
            "Launch snapshot contains invalid identity, authority, package, or budget settings.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_contracts::{IdentityRequest, NetworkPolicy};
    use core_domain::{
        ChromeTheme, ChromeThemeMode, EngineFamily, IdentitySeed, LaunchId, LifetimePolicy,
        PackageDigest, ProfileId, ResourceGrantRef, WebsiteAppearance,
    };

    fn sample(profile: &RegisteredProfile) -> Result<LaunchSnapshot, core_domain::IdError> {
        Ok(LaunchSnapshot {
            profile_id: profile.profile_id.clone(),
            launch_id: LaunchId::new_v4(),
            idempotency_key: "idem-1".into(),
            authority_ref: "local".into(),
            engine: EngineFamily::Chromium,
            build_policy: BuildPolicy::ApprovedStable,
            package_digest: None,
            device_mode: DeviceMode::Desktop,
            required_capabilities: Vec::new(),
            identity: IdentityRequest {
                schema_revision: 1,
                seed: IdentitySeed::from_raw_bytes([7; 32]),
                desktop_os_profile: None,
                language: None,
                timezone: None,
                screen: None,
                viewport: None,
                device_pixel_ratio: None,
                touch: None,
                pointer: None,
                hover: None,
                orientation: None,
                strict: false,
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
            },
            startup_urls: Vec::new(),
            extension_refs: Vec::new(),
            chrome_theme: ChromeTheme {
                token_revision: "1.0.0".into(),
                mode: ChromeThemeMode::Dark,
                profile_color_hex: None,
                profile_avatar_id: None,
            },
            website_appearance: WebsiteAppearance::FollowProfileDefault,
            resource_grant: ResourceGrantRef::parse("grant")?,
            network_policy: NetworkPolicy::Direct,
            lifetime_policy: LifetimePolicy::RetainUntilExplicitStop,
            execution_budget_ms: Some(1_000),
        })
    }

    #[test]
    fn validates_snapshot_match_and_rejects_invalid_variants() -> Result<(), core_domain::IdError> {
        let profile = RegisteredProfile {
            profile_id: ProfileId::new_v4(),
            engine_family: EngineFamily::Chromium,
            canonical_data_dir: std::path::PathBuf::from("data"),
            canonical_cache_dir: std::path::PathBuf::from("cache"),
            native_profile_format: "chromium-v1".into(),
            owner_principal: "local".into(),
        };
        let valid = sample(&profile)?;
        assert!(validate_launch_snapshot(&valid, &profile).is_ok());

        let mut wrong_profile = valid.clone();
        wrong_profile.profile_id = ProfileId::new_v4();
        assert_eq!(
            validate_launch_snapshot(&wrong_profile, &profile)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::AuthorizationDenied)
        );

        let mut wrong_engine = valid.clone();
        wrong_engine.engine = EngineFamily::Firefox;
        assert_eq!(
            validate_launch_snapshot(&wrong_engine, &profile)
                .err()
                .map(|e| e.code),
            Some(ErrorCode::IncompatibleEngine)
        );

        let mut empty_idem = valid.clone();
        empty_idem.idempotency_key = "   ".into();
        assert!(validate_launch_snapshot(&empty_idem, &profile).is_err());

        let mut zero_budget = valid.clone();
        zero_budget.execution_budget_ms = Some(0);
        assert!(validate_launch_snapshot(&zero_budget, &profile).is_err());

        let mut pinned_missing = valid.clone();
        pinned_missing.build_policy = BuildPolicy::PinnedDigest;
        assert!(validate_launch_snapshot(&pinned_missing, &profile).is_err());

        pinned_missing.package_digest = Some(PackageDigest::from_bytes(b"pkg"));
        assert!(validate_launch_snapshot(&pinned_missing, &profile).is_ok());
        Ok(())
    }
}
