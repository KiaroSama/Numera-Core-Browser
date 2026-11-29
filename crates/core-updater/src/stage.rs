//! Verify and publish digest-addressed update packages.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use core_contracts::CoreError;
use core_domain::{ErrorCode, OperationId, PackageDigest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::activate::{lock_error, storage_error};
use crate::metadata::TargetArtifact;
use crate::policy::{UpdateComponent, atomic_write_bytes, updater_error};

const MANIFEST: &str = "manifest.json";
const PAYLOAD: &str = "payload.bin";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StagedPackage {
    pub component: UpdateComponent,
    pub version: String,
    pub package_digest: PackageDigest,
    pub sha256: String,
    pub length: u64,
    pub min_profile_schema: u32,
    pub max_profile_schema: u32,
    pub immutable_dir: PathBuf,
    pub payload_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct StageStore {
    state_dir: PathBuf,
}

impl StageStore {
    pub fn new(state_dir: &Path) -> Self {
        Self {
            state_dir: state_dir.to_path_buf(),
        }
    }

    fn component_dir(&self, component: UpdateComponent) -> PathBuf {
        self.state_dir.join("packages").join(component.as_str())
    }

    pub fn package_dir(&self, component: UpdateComponent, digest: &PackageDigest) -> PathBuf {
        self.component_dir(component).join(digest_name(digest))
    }

    pub fn stage_bytes(
        &self,
        target: &TargetArtifact,
        payload: &[u8],
    ) -> Result<StagedPackage, CoreError> {
        if !target.publisher_approved {
            return Err(updater_error(
                ErrorCode::UpdateBlocked,
                "The publisher has not approved this update.",
            ));
        }
        if target.min_profile_schema > target.max_profile_schema || target.version.trim().is_empty()
        {
            return Err(updater_error(
                ErrorCode::InvalidConfiguration,
                "Invalid update target metadata.",
            ));
        }
        let component = target.component;
        let digest = &target.package_digest;
        let immutable_dir = self.package_dir(component, digest);
        let package = StagedPackage {
            component,
            version: target.version.clone(),
            package_digest: digest.clone(),
            sha256: target.sha256.clone(),
            length: target.length,
            min_profile_schema: target.min_profile_schema,
            max_profile_schema: target.max_profile_schema,
            payload_path: immutable_dir.join(PAYLOAD),
            immutable_dir,
        };
        let staging = self.state_dir.join("staging").join(component.as_str());
        fs::create_dir_all(&staging).map_err(storage_error)?;
        let id = Uuid::new_v4().simple();
        let temporary = staging.join(format!("{}.tmp-{id}", digest_name(digest)));
        fs::create_dir(&temporary).map_err(storage_error)?;
        let result = self.stage_temporary(&package, &temporary, payload);
        match fs::remove_dir_all(&temporary) {
            Ok(()) => result,
            Err(error) if error.kind() == io::ErrorKind::NotFound => result,
            Err(error) => Err(storage_error(error)),
        }
    }

    fn stage_temporary(
        &self,
        package: &StagedPackage,
        temporary: &Path,
        payload: &[u8],
    ) -> Result<StagedPackage, CoreError> {
        let path = temporary.join(PAYLOAD);
        let mut file = File::create_new(&path).map_err(storage_error)?;
        file.write_all(payload)
            .and_then(|()| file.sync_all())
            .map_err(storage_error)?;
        drop(file);
        if !verify_payload(&path, package)? {
            return Err(integrity_error());
        }
        let component = package.component;
        let digest = &package.package_digest;
        if let Some(existing) = self.load_staged(component, digest)? {
            return same_package(existing, package);
        }
        let bytes = serde_json::to_vec(package).map_err(|_| integrity_error())?;
        atomic_write_bytes(&temporary.join(MANIFEST), &bytes)?;
        fs::create_dir_all(self.component_dir(component)).map_err(storage_error)?;
        match fs::rename(temporary, &package.immutable_dir) {
            Ok(()) => Ok(package.clone()),
            Err(error) => match self.load_staged(component, digest)? {
                Some(existing) => same_package(existing, package),
                None => Err(storage_error(error)),
            },
        }
    }

    pub fn load_staged(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<Option<StagedPackage>, CoreError> {
        let dir = self.package_dir(component, digest);
        match fs::symlink_metadata(&dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => {}
            _ => return Err(integrity_error()),
        }
        let mut bytes = Vec::new();
        open_regular(&dir.join(MANIFEST))?
            .take(65_537)
            .read_to_end(&mut bytes)
            .map_err(storage_error)?;
        if bytes.len() > 65_536 {
            return Err(integrity_error());
        }
        let package: StagedPackage =
            serde_json::from_slice(&bytes).map_err(|_| integrity_error())?;
        if package.component != component
            || package.package_digest != *digest
            || package.immutable_dir != dir
            || package.payload_path != dir.join(PAYLOAD)
            || package.min_profile_schema > package.max_profile_schema
            || !verify_payload(&package.payload_path, &package)?
        {
            return Err(integrity_error());
        }
        Ok(Some(package))
    }

    pub fn list_packages(
        &self,
        component: UpdateComponent,
    ) -> Result<Vec<PackageDigest>, CoreError> {
        let entries = match fs::read_dir(self.component_dir(component)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(storage_error(error)),
        };
        let mut packages = Vec::new();
        for entry in entries {
            let entry = entry.map_err(storage_error)?;
            let name = entry.file_name();
            if let Some(name) = name.to_str()
                && let Ok(digest) = PackageDigest::parse(format!("sha256:{name}"))
                && self.load_staged(component, &digest)?.is_some()
            {
                packages.push(digest);
            }
        }
        packages.sort_unstable();
        Ok(packages)
    }

    pub fn delete_package_dir(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<(), CoreError> {
        if self.load_staged(component, digest)?.is_some() {
            fs::remove_dir_all(self.package_dir(component, digest)).map_err(storage_error)?;
        }
        Ok(())
    }
}

fn digest_name(digest: &PackageDigest) -> &str {
    &digest.as_str()["sha256:".len()..]
}

#[cfg(windows)]
fn is_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn open_regular(path: &Path) -> Result<File, CoreError> {
    if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !is_link(&meta)) {
        return Err(integrity_error());
    }
    File::open(path).map_err(storage_error)
}

fn verify_payload(path: &Path, package: &StagedPackage) -> Result<bool, CoreError> {
    let mut file = open_regular(path)?;
    if file.metadata().map_err(storage_error)?.len() != package.length {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    let mut bytes = [0; 8192];
    let mut length = 0u64;
    while let read @ 1.. = file.read(&mut bytes).map_err(storage_error)? {
        length += read as u64;
        hash.update(&bytes[..read]);
    }
    Ok(length == package.length && hex::encode(hash.finalize()) == package.sha256)
}

fn same_package(
    existing: StagedPackage,
    expected: &StagedPackage,
) -> Result<StagedPackage, CoreError> {
    if &existing == expected {
        Ok(existing)
    } else {
        Err(integrity_error())
    }
}

fn integrity_error() -> CoreError {
    updater_error(
        ErrorCode::SignatureFailed,
        "Update package does not match its approved manifest.",
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoalescedOperation {
    pub operation_id: OperationId,
    pub coalesced: bool,
}

#[derive(Debug, Default)]
pub struct InFlightCoalescer {
    in_flight: Mutex<BTreeMap<(UpdateComponent, PackageDigest), OperationId>>,
}

impl InFlightCoalescer {
    pub fn acquire_or_join(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<CoalescedOperation, CoreError> {
        use std::collections::btree_map::Entry;
        let mut in_flight = self.in_flight.lock().map_err(|_| lock_error())?;
        let (operation_id, coalesced) = match in_flight.entry((component, digest.clone())) {
            Entry::Occupied(entry) => (entry.get().clone(), true),
            Entry::Vacant(entry) => (entry.insert(OperationId::new_v4()).clone(), false),
        };
        Ok(CoalescedOperation {
            operation_id,
            coalesced,
        })
    }

    pub fn release(
        &self,
        component: UpdateComponent,
        digest: &PackageDigest,
    ) -> Result<(), CoreError> {
        self.in_flight
            .lock()
            .map_err(|_| lock_error())?
            .remove(&(component, digest.clone()));
        Ok(())
    }
}
