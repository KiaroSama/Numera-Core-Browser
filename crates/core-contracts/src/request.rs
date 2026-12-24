use crate::{CapabilityQuery, codec::from_value};
use core_domain::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, num::NonZeroU16};

macro_rules! operations {
    ($($variant:ident, $name:literal, $payload:ty;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        pub enum OperationName { $(#[serde(rename = $name)] $variant,)+ }

        #[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
        #[serde(untagged)]
        pub enum OperationPayload { $($variant($payload),)+ }

        impl OperationPayload {
            pub fn operation(&self) -> OperationName {
                match self { $(Self::$variant(_) => OperationName::$variant,)+ }
            }

            fn decode(operation: OperationName, value: Value) -> Result<Self, serde_json::Error> {
                match operation { $(OperationName::$variant => from_value::<$payload>(value).map(Self::$variant),)+ }
            }
        }
    };
}

operations! {
    Hello, "hello", HelloRequest;
    CapabilitiesGet, "capabilities.get", CapabilityQuery;
    EnginesList, "engines.list", EmptyRequest;
    EnginesVerify, "engines.verify", PackageRequest;
    EnginesInstall, "engines.install", PackageRequest;
    EnginesRemove, "engines.remove", PackageRequest;
    ProfileRegister, "profile.register", ProfileRegistration;
    ProfileInspect, "profile.inspect", ProfileRequest;
    ProfileSnapshot, "profile.snapshot", ProfileSnapshotRequest;
    LaunchPlan, "launch.plan", LaunchSnapshot;
    SessionLaunch, "session.launch", SessionLaunchRequest;
    SessionGet, "session.get", SessionRequest;
    SessionList, "session.list", SessionFilter;
    SessionAttach, "session.attach", SessionAttachRequest;
    SessionDetach, "session.detach", SessionRequest;
    SessionStop, "session.stop", SessionStopRequest;
    OperationGet, "operation.get", OperationRequest;
    OperationCancel, "operation.cancel", OperationRequest;
    EventsSubscribe, "events.subscribe", EventsSubscribeRequest;
    AutomationAttach, "automation.attach", AutomationAttachRequest;
    UpdatesCheck, "updates.check", UpdateSelection;
    UpdatesApply, "updates.apply", UpdateSelection;
    UpdatesRollback, "updates.rollback", UpdateSelection;
    UpdatesPolicySet, "updates.policy.set", UpdatePolicyRequest;
    ThemeSet, "theme.set", ThemeSetRequest;
    DiagnosticsCollect, "diagnostics.collect", EmptyRequest;
    CacheInspect, "cache.inspect", EmptyRequest;
    CachePurge, "cache.purge", CachePurgeRequest;
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestEnvelope {
    pub namespace: String,
    pub wire_major: u32,
    pub schema_revision: u32,
    pub request_id: RequestId,
    pub deadline_ms: u32,
    pub operation: OperationName,
    pub payload: OperationPayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<BTreeMap<String, Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawRequest {
    pub namespace: String,
    pub wire_major: u32,
    pub schema_revision: u32,
    pub request_id: RequestId,
    pub deadline_ms: u32,
    pub operation: OperationName,
    pub payload: Value,
    pub extensions: Option<BTreeMap<String, Value>>,
}

impl<'de> Deserialize<'de> for RequestEnvelope {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::try_from(RawRequest::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl TryFrom<RawRequest> for RequestEnvelope {
    type Error = serde_json::Error;

    fn try_from(raw: RawRequest) -> Result<Self, Self::Error> {
        let payload = OperationPayload::decode(raw.operation, raw.payload)?;
        Ok(Self {
            namespace: raw.namespace,
            wire_major: raw.wire_major,
            schema_revision: raw.schema_revision,
            request_id: raw.request_id,
            deadline_ms: raw.deadline_ms,
            operation: raw.operation,
            payload,
            extensions: raw.extensions,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelloRequest {
    pub min_wire_major: u32,
    pub max_wire_major: u32,
    pub min_schema_revision: u32,
    pub max_schema_revision: u32,
    pub client_name: String,
    pub client_version: String,
    #[serde(default)]
    pub requested_features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LaunchSnapshot {
    pub profile_id: ProfileId,
    pub launch_id: LaunchId,
    pub idempotency_key: String,
    pub authority_ref: String,
    pub engine: EngineFamily,
    pub build_policy: BuildPolicy,
    pub package_digest: Option<PackageDigest>,
    pub device_mode: DeviceMode,
    pub required_capabilities: Vec<String>,
    pub identity: IdentityRequest,
    pub startup_urls: Vec<String>,
    pub extension_refs: Vec<String>,
    pub chrome_theme: ChromeTheme,
    pub website_appearance: WebsiteAppearance,
    pub resource_grant: ResourceGrantRef,
    pub network_policy: NetworkPolicy,
    pub lifetime_policy: LifetimePolicy,
    pub execution_budget_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LaunchPlan {
    pub package_digest: PackageDigest,
    pub effective_config: EffectiveConfig,
    pub supported_settings: Vec<String>,
    pub unsupported_settings: Vec<String>,
    pub warnings: Vec<String>,
    pub preparation_requirements: Vec<String>,
    pub plan_digest: ConfigDigest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdentityRequest {
    pub schema_revision: u32,
    pub seed: IdentitySeed,
    /// Optional desktop identity from `specs/001-g01-core-foundation/data-model.md`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_os_profile: Option<DesktopOsProfile>,
    pub language: Option<String>,
    pub timezone: Option<String>,
    pub screen: Option<ScreenRequest>,
    pub viewport: Option<ScreenRequest>,
    pub device_pixel_ratio: Option<f64>,
    pub touch: Option<bool>,
    pub pointer: Option<String>,
    pub hover: Option<bool>,
    pub orientation: Option<String>,
    pub strict: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geolocation: Option<GeolocationRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webrtc_policy: Option<WebRtcIpPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_allowlist: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_noise: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_noise: Option<bool>,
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
    pub hardware_concurrency: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_memory_gib: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_touch_points: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ua_client_hints: Option<UserAgentClientHintsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_client_hints: Option<crate::HttpClientHintsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webgl_params: Option<crate::WebGlParamsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_profile: Option<crate::AudioProfileRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_codecs: Option<crate::MediaCodecsRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<crate::BatteryRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_info: Option<crate::NetworkInfoRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_media: Option<crate::MatchMediaRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_orientation: Option<crate::ScreenOrientationRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webrtc_public_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_rects_noise: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_ui_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webauthn_uvpaa: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_available: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_quota_mib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_break_style: Option<crate::identity_parity::LineBreakStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji_fallback_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headless_window_frame: Option<crate::identity_parity::WindowFrameConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry_disabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeolocationRequest {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WebRtcIpPolicy {
    Default,
    DefaultPublicInterfaceOnly,
    DisableNonProxiedUdp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaDevicesMode {
    Default,
    MinimalLabels,
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenPositionRequest {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserAgentClientHintsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wow64: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenRequest {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProxySpec {
    pub scheme: ProxyScheme,
    pub host: String,
    pub port: NonZeroU16,
    pub dns_mode: ProxyDnsMode,
    pub bypass_policy: ProxyBypassPolicy,
    pub secret_ref: Option<SecretRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSelection {
    pub engine_family: EngineFamily,
    pub package_digest: Option<PackageDigest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThemeSetRequest {
    pub theme: ChromeTheme,
    pub profile_id: Option<ProfileId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmptyRequest {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageRequest {
    pub package_digest: PackageDigest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileRegistration {
    pub profile_id: ProfileId,
    pub resource_grant: ResourceGrantRef,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileRequest {
    pub profile_id: ProfileId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileSnapshotRequest {
    pub profile_id: ProfileId,
    pub consistency_policy: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionLaunchRequest {
    pub snapshot: LaunchSnapshot,
    pub plan_digest: ConfigDigest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionRequest {
    pub session_id: SessionId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionFilter {
    pub profile_id: Option<ProfileId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionAttachRequest {
    pub session_id: SessionId,
    pub mode: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionStopRequest {
    pub session_id: SessionId,
    pub stop_policy: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationRequest {
    pub operation_id: OperationId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventsSubscribeRequest {
    pub stream_id: String,
    pub after_sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomationAttachRequest {
    pub session_id: SessionId,
    pub protocol: String,
    pub client_version: String,
    pub access_scope: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePolicyRequest {
    pub engine_family: EngineFamily,
    pub automatic_updates: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum NetworkPolicy {
    Direct,
    RequiredProxy(ProxySpec),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProxyBypassPolicy {
    None,
    Allowlisted(Vec<String>),
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CacheCategory {
    StagedOldPackages,
    StaleDownloads,
    TempScratch,
    OldLogs,
    OrphanedSnapshots,
}

impl CacheCategory {
    pub const ALL: [Self; 5] = [
        Self::StagedOldPackages,
        Self::StaleDownloads,
        Self::TempScratch,
        Self::OldLogs,
        Self::OrphanedSnapshots,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StagedOldPackages => "staged_old_packages",
            Self::StaleDownloads => "stale_downloads",
            Self::TempScratch => "temp_scratch",
            Self::OldLogs => "old_logs",
            Self::OrphanedSnapshots => "orphaned_snapshots",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CachePurgeRequest {
    #[serde(default)]
    pub categories: Option<Vec<CacheCategory>>,
    #[serde(default)]
    pub dry_run: bool,
}
