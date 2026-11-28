use core_domain::{CapabilityStatus, DeviceMode, EngineFamily, HostPlatform, PackageDigest};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityQuery {
    pub engine_family: EngineFamily,
    pub package_digest: Option<PackageDigest>,
    pub host_platform: HostPlatform,
    pub device_mode: DeviceMode,
    pub transport: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilitySet {
    pub engine_family: EngineFamily,
    pub package_digest: Option<PackageDigest>,
    pub host_platform: HostPlatform,
    pub device_mode: DeviceMode,
    pub transport: String,
    pub features: Vec<CapabilityEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEntry {
    pub name: String,
    pub status: CapabilityStatus,
    pub limitations: Vec<String>,
    pub implementation_revision: u32,
    pub evidence_refs: Vec<String>,
}
