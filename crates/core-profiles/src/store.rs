use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, ProfileId};
use serde::{Deserialize, Serialize};

use crate::error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal(pub String);

impl Principal {
    pub fn parse(value: &str) -> Result<Self, CoreError> {
        let trimmed = value.trim();
        if !(1..=128).contains(&trimmed.chars().count()) || trimmed.chars().any(char::is_control) {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Invalid principal identifier.",
            ));
        }
        Ok(Self(trimmed.into()))
    }
}

/// Canonical storage and owner fields follow `specs/003-g03-durable-daemon-host/data-model.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisteredProfile {
    pub profile_id: ProfileId,
    pub engine_family: EngineFamily,
    pub canonical_data_dir: PathBuf,
    pub canonical_cache_dir: PathBuf,
    pub native_profile_format: String,
    pub owner_principal: String,
}

#[derive(Debug, Default)]
pub struct ProfileService {
    profiles: BTreeMap<ProfileId, RegisteredProfile>,
}

impl ProfileService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        mut profile: RegisteredProfile,
    ) -> Result<RegisteredProfile, CoreError> {
        profile.owner_principal = Principal::parse(&profile.owner_principal)?.0;
        validate_profile_format(&profile)?;
        let data = resolve_profile_path(&profile.canonical_data_dir)?;
        let cache = resolve_profile_path(&profile.canonical_cache_dir)?;
        self.check_conflicts(&profile.profile_id, &data, &cache)?;
        profile.canonical_data_dir = canonicalize_profile_dir(&data)?;
        profile.canonical_cache_dir = canonicalize_profile_dir(&cache)?;
        self.check_conflicts(
            &profile.profile_id,
            &profile.canonical_data_dir,
            &profile.canonical_cache_dir,
        )?;
        self.profiles
            .insert(profile.profile_id.clone(), profile.clone());
        Ok(profile)
    }

    pub fn inspect(
        &self,
        profile_id: &ProfileId,
        principal: &Principal,
    ) -> Result<&RegisteredProfile, CoreError> {
        self.profiles
            .get(profile_id)
            .filter(|profile| profile.owner_principal == principal.0)
            .ok_or_else(|| {
                error(
                    ErrorCode::AuthorizationDenied,
                    "Profile is not available to this principal.",
                )
            })
    }

    fn check_conflicts(&self, id: &ProfileId, data: &Path, cache: &Path) -> Result<(), CoreError> {
        if self.profiles.contains_key(id)
            || paths_overlap(data, cache)
            || self.profiles.values().any(|profile| {
                [&profile.canonical_data_dir, &profile.canonical_cache_dir]
                    .iter()
                    .any(|dir| paths_overlap(dir, data) || paths_overlap(dir, cache))
            })
        {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "Profile identifier or storage overlaps registered storage.",
            ));
        }
        Ok(())
    }
}

pub fn canonicalize_profile_dir(path: &Path) -> Result<PathBuf, CoreError> {
    let resolved = resolve_profile_path(path)?;
    fs::create_dir_all(&resolved).map_err(|_| invalid_path())?;
    canonical_existing_dir(&resolved)
}

pub(crate) fn canonical_existing_dir(path: &Path) -> Result<PathBuf, CoreError> {
    validate_absolute(path)?;
    let canonical = fs::canonicalize(path).map_err(|_| invalid_path())?;
    if canonical.is_dir() && canonical.parent().is_some() {
        Ok(canonical)
    } else {
        Err(invalid_path())
    }
}

/// Resolve existing ancestors and lexical missing suffixes without creating any storage.
pub fn resolve_profile_path(path: &Path) -> Result<PathBuf, CoreError> {
    validate_absolute(path)?;
    let mut existing = path;
    let mut missing = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => {
                let mut result = fs::canonicalize(existing).map_err(|_| invalid_path())?;
                if !result.is_dir() {
                    return Err(invalid_path());
                }
                result.extend(missing.into_iter().rev());
                if result.parent().is_none() {
                    return Err(invalid_path());
                }
                return Ok(result);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(existing.file_name().ok_or_else(invalid_path)?);
                existing = existing.parent().ok_or_else(invalid_path)?;
            }
            Err(_) => return Err(invalid_path()),
        }
    }
}

fn validate_absolute(path: &Path) -> Result<(), CoreError> {
    let has_traversal = path.components().any(|component| match component {
        Component::ParentDir => true,
        Component::Normal(part) => part
            .to_string_lossy()
            .split(['/', '\\'])
            .any(|seg| seg == ".." || seg == "."),
        _ => false,
    });
    if !path.is_absolute() || has_traversal {
        return Err(invalid_path());
    }
    Ok(())
}

fn invalid_path() -> CoreError {
    error(
        ErrorCode::InvalidConfiguration,
        "Profile storage requires an absolute directory without parent traversal.",
    )
}

pub fn paths_overlap(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let a = windows_comparison_path(a);
        let b = windows_comparison_path(b);
        a.starts_with(&b) || b.starts_with(&a)
    }
    #[cfg(not(windows))]
    {
        a.starts_with(b) || b.starts_with(a)
    }
}

#[cfg(windows)]
fn windows_comparison_path(path: &Path) -> PathBuf {
    let value = path.to_string_lossy().replace('/', "\\").to_uppercase();
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(local) = value.strip_prefix(r"\\?\") {
        PathBuf::from(local)
    } else {
        PathBuf::from(value)
    }
}

pub(crate) fn validate_profile_format(profile: &RegisteredProfile) -> Result<(), CoreError> {
    let format = match profile.engine_family {
        EngineFamily::Chromium => "chromium-v1",
        EngineFamily::Firefox => "firefox-v1",
    };
    if profile.native_profile_format != format {
        return Err(error(
            ErrorCode::IncompatibleProfileData,
            "Profile format does not match the engine.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_service_conflicts_and_overlap_checks() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let data_a = temp.path().join("a/data");
        let cache_a = temp.path().join("a/cache");
        let data_b = temp.path().join("b/data");
        let cache_b = temp.path().join("b/cache");
        fs::create_dir_all(&data_a)?;
        fs::create_dir_all(&cache_a)?;
        fs::create_dir_all(&data_b)?;
        fs::create_dir_all(&cache_b)?;

        let alice = Principal::parse("alice")?;
        let bob = Principal::parse("bob")?;
        let mut svc = ProfileService::new();
        let id_a = ProfileId::new_v4();
        let id_b = ProfileId::new_v4();
        assert!(svc.inspect(&id_a, &alice).is_err());

        let prof_a = RegisteredProfile {
            profile_id: id_a.clone(),
            engine_family: EngineFamily::Chromium,
            canonical_data_dir: data_a.clone(),
            canonical_cache_dir: cache_a,
            native_profile_format: "chromium-v1".into(),
            owner_principal: alice.0.clone(),
        };
        assert!(validate_profile_format(&prof_a).is_ok());
        svc.register(prof_a)?;
        assert!(svc.inspect(&id_a, &alice).is_ok());
        assert!(svc.inspect(&id_a, &bob).is_err());

        let prof_b_overlap = RegisteredProfile {
            profile_id: id_b,
            engine_family: EngineFamily::Chromium,
            canonical_data_dir: data_a.clone(),
            canonical_cache_dir: cache_b,
            native_profile_format: "chromium-v1".into(),
            owner_principal: alice.0.clone(),
        };
        assert!(svc.register(prof_b_overlap).is_err());
        assert!(paths_overlap(&data_a, &data_a.join("sub")));
        assert!(!paths_overlap(&data_a, &data_b));
        assert!(validate_absolute(Path::new("relative/path")).is_err());
        assert!(Principal::parse("   ").is_err());
        Ok(())
    }
}
