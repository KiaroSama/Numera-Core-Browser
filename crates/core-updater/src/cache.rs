//! Lease-safe allowlist-only cache inspection and cleanup over owned state subdirectories.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use core_contracts::{
    CacheCategory, CacheCategorySummary, CacheInspectionReport, CachePurgeReport,
    CachePurgeRequest, CoreError,
};
use core_domain::{ErrorCode, PackageDigest};

use crate::{
    activate::{ActiveStore, PackageLeaseRegistry},
    policy::{UpdateComponent, updater_error},
};

fn category_dir(state_dir: &Path, category: CacheCategory) -> PathBuf {
    let name = match category {
        CacheCategory::StagedOldPackages => "staged",
        CacheCategory::StaleDownloads => "downloads",
        CacheCategory::TempScratch => "tmp",
        CacheCategory::OldLogs => "logs",
        CacheCategory::OrphanedSnapshots => "snapshots",
    };
    state_dir.join(name)
}

#[cfg(windows)]
fn is_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    metadata.file_attributes() & 0x400 != 0 || metadata.file_type().is_symlink()
}

#[cfg(not(windows))]
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn is_locked_error(err: &io::Error) -> bool {
    #[cfg(windows)]
    if matches!(err.raw_os_error(), Some(32 | 33)) {
        return true;
    }
    matches!(
        err.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
    )
}

fn protected_hex_digests(
    active_store: &ActiveStore,
    leases: &PackageLeaseRegistry,
) -> Result<BTreeSet<String>, CoreError> {
    let mut protected = BTreeSet::new();
    for component in UpdateComponent::ALL {
        if let Some(digest) = active_store.active_digest(component)? {
            protected.insert(digest_hex(&digest).to_owned());
        }
        for digest in leases.leased_digests(component)? {
            protected.insert(digest_hex(&digest).to_owned());
        }
    }
    Ok(protected)
}

fn digest_hex(digest: &PackageDigest) -> &str {
    digest
        .as_str()
        .strip_prefix("sha256:")
        .unwrap_or_else(|| digest.as_str())
}

fn is_protected_entry(name: &str, protected: &BTreeSet<String>) -> bool {
    if protected.contains(name) {
        return true;
    }
    // Also protect files prefixed with a protected digest hex (e.g. `<digest>.tar.xz`).
    protected.iter().any(|hex| {
        name.starts_with(hex.as_str())
            && name
                .as_bytes()
                .get(hex.len())
                .is_none_or(|b| matches!(*b, b'.' | b'-' | b'_'))
    })
}

fn scan_or_purge_dir(
    dir: &Path,
    category: CacheCategory,
    protected: &BTreeSet<String>,
    delete: bool,
    summary: &mut CacheCategorySummary,
) -> Result<(), CoreError> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) if is_locked_error(&err) => {
            summary.skipped_locked_count += 1;
            return Ok(());
        }
        Err(err) => return Err(cache_io_error(dir, &err)),
    };
    if is_link(&meta) || !meta.is_dir() {
        return Ok(());
    }
    walk_entry(dir, dir, category, protected, delete, summary)
}

fn walk_entry(
    root: &Path,
    current: &Path,
    category: CacheCategory,
    protected: &BTreeSet<String>,
    delete: bool,
    summary: &mut CacheCategorySummary,
) -> Result<(), CoreError> {
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) if is_locked_error(&err) => {
            summary.skipped_locked_count += 1;
            return Ok(());
        }
        Err(err) => return Err(cache_io_error(current, &err)),
    };
    for item in entries {
        let entry = match item {
            Ok(entry) => entry,
            Err(err) if is_locked_error(&err) => {
                summary.skipped_locked_count += 1;
                continue;
            }
            Err(err) => return Err(cache_io_error(current, &err)),
        };
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) if is_locked_error(&err) => {
                summary.skipped_locked_count += 1;
                continue;
            }
            Err(err) => return Err(cache_io_error(&path, &err)),
        };
        if is_link(&meta) {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if category == CacheCategory::StagedOldPackages && is_protected_entry(&name_str, protected)
        {
            continue;
        }
        if meta.is_dir() {
            walk_entry(root, &path, category, protected, delete, summary)?;
            if delete && path != root {
                match fs::remove_dir(&path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) if is_locked_error(&err) => summary.skipped_locked_count += 1,
                    Err(_) => {}
                }
            }
        } else if meta.is_file() {
            let len = meta.len();
            if delete {
                match fs::remove_file(&path) {
                    Ok(()) => {
                        summary.bytes = summary.bytes.saturating_add(len);
                        summary.file_count = summary.file_count.saturating_add(1);
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) if is_locked_error(&err) => summary.skipped_locked_count += 1,
                    Err(err) => return Err(cache_io_error(&path, &err)),
                }
            } else {
                summary.bytes = summary.bytes.saturating_add(len);
                summary.file_count = summary.file_count.saturating_add(1);
            }
        }
    }
    Ok(())
}

fn cache_io_error(path: &Path, err: &io::Error) -> CoreError {
    updater_error(
        ErrorCode::UpdateBlocked,
        &format!(
            "Cannot inspect or clean cache path {}: {err}",
            path.display()
        ),
    )
}

/// Computes the total byte size of a regular directory tree without following symlinks.
pub(crate) fn dir_tree_bytes(dir: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if is_link(&meta) {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        total = total.saturating_add(dir_tree_bytes(&entry.path()));
    }
    total
}

/// Inspects reclaimable bytes across owned cache categories without modifying disk state.
pub fn inspect_cache(
    state_dir: &Path,
    active_store: &ActiveStore,
    leases: &PackageLeaseRegistry,
) -> Result<CacheInspectionReport, CoreError> {
    let protected = protected_hex_digests(active_store, leases)?;
    let mut categories = Vec::with_capacity(CacheCategory::ALL.len());
    let mut total_bytes = 0u64;
    let mut file_count = 0u64;
    let mut skipped_locked_count = 0u64;
    for category in CacheCategory::ALL {
        let mut summary = CacheCategorySummary {
            category,
            bytes: 0,
            file_count: 0,
            skipped_locked_count: 0,
        };
        scan_or_purge_dir(
            &category_dir(state_dir, category),
            category,
            &protected,
            false,
            &mut summary,
        )?;
        total_bytes = total_bytes.saturating_add(summary.bytes);
        file_count = file_count.saturating_add(summary.file_count);
        skipped_locked_count = skipped_locked_count.saturating_add(summary.skipped_locked_count);
        categories.push(summary);
    }
    Ok(CacheInspectionReport {
        total_bytes,
        file_count,
        skipped_locked_count,
        categories,
    })
}

/// Purges unreferenced files from allowlisted cache subdirectories, preserving active and leased packages.
pub fn purge_cache(
    state_dir: &Path,
    active_store: &ActiveStore,
    leases: &PackageLeaseRegistry,
    req: &CachePurgeRequest,
) -> Result<CachePurgeReport, CoreError> {
    let protected = protected_hex_digests(active_store, leases)?;
    let selected: Vec<CacheCategory> = match &req.categories {
        Some(items) => {
            let mut seen = BTreeSet::new();
            items.iter().copied().filter(|c| seen.insert(*c)).collect()
        }
        None => CacheCategory::ALL.to_vec(),
    };
    let mut categories = Vec::with_capacity(selected.len());
    let mut deleted_files = 0u64;
    let mut reclaimed_bytes = 0u64;
    let mut skipped_locked_count = 0u64;
    for category in selected {
        let mut summary = CacheCategorySummary {
            category,
            bytes: 0,
            file_count: 0,
            skipped_locked_count: 0,
        };
        scan_or_purge_dir(
            &category_dir(state_dir, category),
            category,
            &protected,
            !req.dry_run,
            &mut summary,
        )?;
        if !req.dry_run {
            deleted_files = deleted_files.saturating_add(summary.file_count);
            reclaimed_bytes = reclaimed_bytes.saturating_add(summary.bytes);
        }
        skipped_locked_count = skipped_locked_count.saturating_add(summary.skipped_locked_count);
        categories.push(summary);
    }
    Ok(CachePurgeReport {
        deleted_files,
        reclaimed_bytes,
        skipped_locked_count,
        dry_run: req.dry_run,
        categories,
    })
}
