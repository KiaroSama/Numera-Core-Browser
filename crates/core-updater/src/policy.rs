//! Independent per-component update selection, persisted policy, and profile pin guards.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use core_contracts::CoreError;
use core_domain::{BuildPolicy, ErrorCode, PackageDigest, RetryHint};
use serde::{Deserialize, Serialize};

/// Independently managed update component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateComponent {
    Core,
    Chromium,
    Firefox,
}

impl UpdateComponent {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Chromium => "chromium",
            Self::Firefox => "firefox",
        }
    }

    pub const ALL: [Self; 3] = [Self::Core, Self::Chromium, Self::Firefox];
}

impl fmt::Display for UpdateComponent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Caller request selecting a single component, channel, and optional explicit digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSelection {
    pub component: UpdateComponent,
    pub channel: String,
    pub target_digest: Option<PackageDigest>,
}

impl UpdateSelection {
    pub fn validate(&self) -> Result<(), CoreError> {
        let ch = self.channel.trim();
        if ch.is_empty()
            || ch.len() > 32
            || !ch
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(updater_error(
                ErrorCode::InvalidConfiguration,
                "update selection channel must be 1..=32 ASCII lowercase kebab characters",
            ));
        }
        Ok(())
    }
}

/// Persisted independent policy for one installed component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentPolicy {
    pub component: UpdateComponent,
    pub auto_stable_enabled: bool,
    pub startup_check_enabled: bool,
    pub periodic_check_hours: u32,
}

impl ComponentPolicy {
    #[must_use]
    pub const fn default_for(component: UpdateComponent) -> Self {
        Self {
            component,
            auto_stable_enabled: true,
            startup_check_enabled: true,
            periodic_check_hours: 24,
        }
    }
}

/// Honest update status distinguishing installed, active, upstream, approved, staged, and blocked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateReport {
    pub component: UpdateComponent,
    pub channel: String,
    pub installed: Option<PackageDigest>,
    pub active: Option<PackageDigest>,
    pub latest_upstream_stable: Option<String>,
    pub latest_approved_compatible: Option<PackageDigest>,
    pub staged: Option<PackageDigest>,
    pub blocked_reason: Option<String>,
    pub auto_stable_enabled: bool,
    pub manual_update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyFile {
    schema_version: u32,
    components: BTreeMap<UpdateComponent, ComponentPolicy>,
}

/// Persisted independent component update policy store.
#[derive(Debug, Clone)]
pub struct UpdatePolicyStore {
    path: PathBuf,
    components: BTreeMap<UpdateComponent, ComponentPolicy>,
}

impl UpdatePolicyStore {
    /// Loads persisted policy from `<state_dir>/update-policy.json` or initializes defaults.
    pub fn load_or_default(state_dir: &Path) -> Result<Self, CoreError> {
        let path = state_dir.join("update-policy.json");
        let mut components = BTreeMap::new();
        for comp in UpdateComponent::ALL {
            components.insert(comp, ComponentPolicy::default_for(comp));
        }
        if path.is_file() {
            let raw = fs::read_to_string(&path).map_err(|err| {
                updater_error(
                    ErrorCode::UpdateBlocked,
                    &format!("failed to read update policy {}: {err}", path.display()),
                )
            })?;
            let parsed: PolicyFile = serde_json::from_str(&raw).map_err(|err| {
                updater_error(
                    ErrorCode::InvalidConfiguration,
                    &format!("corrupt update policy {}: {err}", path.display()),
                )
            })?;
            if parsed.schema_version != 1 {
                return Err(updater_error(
                    ErrorCode::InvalidConfiguration,
                    "unsupported update-policy.json schema_version",
                ));
            }
            for (comp, pol) in parsed.components {
                if pol.component != comp || pol.periodic_check_hours == 0 {
                    return Err(updater_error(
                        ErrorCode::InvalidConfiguration,
                        "invalid component policy entry in update-policy.json",
                    ));
                }
                components.insert(comp, pol);
            }
        }
        Ok(Self { path, components })
    }

    #[must_use]
    pub fn policy_for(&self, component: UpdateComponent) -> ComponentPolicy {
        self.components
            .get(&component)
            .cloned()
            .unwrap_or_else(|| ComponentPolicy::default_for(component))
    }

    /// Sets and atomically persists `auto_stable_enabled` for one component without disabling manual updates.
    pub fn set_auto_stable(
        &mut self,
        component: UpdateComponent,
        enabled: bool,
    ) -> Result<ComponentPolicy, CoreError> {
        let mut policy = self.policy_for(component);
        policy.auto_stable_enabled = enabled;
        self.components.insert(component, policy.clone());
        self.save()?;
        Ok(policy)
    }

    fn save(&self) -> Result<(), CoreError> {
        let file = PolicyFile {
            schema_version: 1,
            components: self.components.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|err| {
            updater_error(
                ErrorCode::InvalidConfiguration,
                &format!("failed to serialize update policy: {err}"),
            )
        })?;
        atomic_write_bytes(&self.path, &bytes)
    }
}

/// Enforces that pinned profiles never silently advance when a newer approved-stable package activates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePinGuard;

impl ProfilePinGuard {
    /// Resolves the effective package digest for a profile, keeping pinned digests immutable.
    pub fn resolve_effective_digest(
        build_policy: BuildPolicy,
        pinned_digest: Option<&PackageDigest>,
        active_approved_stable: &PackageDigest,
    ) -> Result<PackageDigest, CoreError> {
        match build_policy {
            BuildPolicy::PinnedDigest => pinned_digest.cloned().ok_or_else(|| {
                updater_error(
                    ErrorCode::InvalidConfiguration,
                    "pinned_digest build policy requires an explicit pinned PackageDigest",
                )
            }),
            BuildPolicy::ApprovedStable => {
                if let Some(pinned) = pinned_digest {
                    Ok(pinned.clone())
                } else {
                    Ok(active_approved_stable.clone())
                }
            }
        }
    }
}

pub(crate) fn updater_error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.to_owned(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: BTreeMap::new(),
    }
}

pub(crate) fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            updater_error(
                ErrorCode::UpdateBlocked,
                &format!("failed to create directory {}: {err}", parent.display()),
            )
        })?;
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("updater"),
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = dest.with_file_name(tmp_name);
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(updater_error(
            ErrorCode::UpdateBlocked,
            &format!(
                "failed to write and sync temporary file {}: {err}",
                tmp_path.display()
            ),
        ));
    }
    fs::rename(&tmp_path, dest).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        updater_error(
            ErrorCode::UpdateBlocked,
            &format!("failed to atomically replace {}: {err}", dest.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_policy_store_and_pin_guard() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(UpdateComponent::Core.to_string(), "core");
        assert_eq!(UpdateComponent::Chromium.to_string(), "chromium");
        assert_eq!(UpdateComponent::Firefox.to_string(), "firefox");

        let valid = UpdateSelection {
            component: UpdateComponent::Chromium,
            channel: "approved-stable-1".into(),
            target_digest: None,
        };
        assert!(valid.validate().is_ok());
        for bad in ["", "Stable", "bad_channel", &"a".repeat(33)] {
            let sel = UpdateSelection {
                channel: bad.into(),
                ..valid.clone()
            };
            assert!(sel.validate().is_err(), "accepted {bad:?}");
        }

        let temp = tempfile::tempdir()?;
        let mut store = UpdatePolicyStore::load_or_default(temp.path())?;
        assert!(store.policy_for(UpdateComponent::Core).auto_stable_enabled);
        let updated = store.set_auto_stable(UpdateComponent::Firefox, false)?;
        assert!(!updated.auto_stable_enabled);
        let reloaded = UpdatePolicyStore::load_or_default(temp.path())?;
        assert!(
            !reloaded
                .policy_for(UpdateComponent::Firefox)
                .auto_stable_enabled
        );
        assert!(
            reloaded
                .policy_for(UpdateComponent::Chromium)
                .auto_stable_enabled
        );

        let policy_path = temp.path().join("update-policy.json");
        fs::write(&policy_path, "{invalid")?;
        assert!(UpdatePolicyStore::load_or_default(temp.path()).is_err());
        fs::write(&policy_path, r#"{"schema_version":2,"components":{}}"#)?;
        assert!(UpdatePolicyStore::load_or_default(temp.path()).is_err());
        fs::write(
            &policy_path,
            r#"{"schema_version":1,"components":{"core":{"component":"core","auto_stable_enabled":true,"startup_check_enabled":true,"periodic_check_hours":0}}}"#,
        )?;
        assert!(UpdatePolicyStore::load_or_default(temp.path()).is_err());

        let pinned = PackageDigest::from_bytes(b"pinned");
        let active = PackageDigest::from_bytes(b"active");
        assert!(
            ProfilePinGuard::resolve_effective_digest(BuildPolicy::PinnedDigest, None, &active)
                .is_err()
        );
        assert_eq!(
            ProfilePinGuard::resolve_effective_digest(
                BuildPolicy::PinnedDigest,
                Some(&pinned),
                &active,
            )?,
            pinned
        );
        assert_eq!(
            ProfilePinGuard::resolve_effective_digest(
                BuildPolicy::ApprovedStable,
                Some(&pinned),
                &active,
            )?,
            pinned
        );
        assert_eq!(
            ProfilePinGuard::resolve_effective_digest(BuildPolicy::ApprovedStable, None, &active)?,
            active
        );
        Ok(())
    }
}
