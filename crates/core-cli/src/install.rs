//! Headless component installation and content provenance.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use clap::ValueEnum;
use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode, RetryHint};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const RECEIPT: &str = "install-receipt.json";
const MANIFEST: &str = "offline-manifest.json";
const SCHEMA: u32 = 1;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum InstallComponent {
    Cli,
    Gui,
    Chromium,
    Firefox,
}

pub const fn component_estimated_bytes(component: InstallComponent) -> u64 {
    let mib = match component {
        InstallComponent::Cli => 18,
        InstallComponent::Gui => 24,
        InstallComponent::Chromium => 165,
        InstallComponent::Firefox => 115,
    };
    mib * 1024 * 1024
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallPlan {
    pub components: BTreeSet<InstallComponent>,
    pub install_dir: PathBuf,
    pub data_root: PathBuf,
    pub portable: bool,
    pub requires_admin: bool,
    pub offline_bundle: Option<PathBuf>,
    pub estimated_bytes: u64,
    pub sandbox_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallReceipt {
    pub schema_version: u32,
    pub components: BTreeSet<InstallComponent>,
    pub install_dir: PathBuf,
    pub data_root: PathBuf,
    pub portable: bool,
    pub requires_admin: bool,
    pub estimated_bytes: u64,
    pub sandbox_enabled: bool,
    pub signed: bool,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairReceipt {
    pub restored_files: Vec<String>,
    pub preserved_profile_files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallReceipt {
    pub removed_install_dir: bool,
    pub data_preserved: bool,
    pub data_purged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionFormat {
    ChromiumUnpacked,
    ChromiumCrx3,
    FirefoxXpi,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionProvenance {
    pub path: PathBuf,
    pub format: ExtensionFormat,
    pub sha256: String,
    pub engine_family: Option<EngineFamily>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaCodecInventory {
    pub open_codecs: Vec<String>,
    pub restricted_proprietary_codecs: Vec<String>,
    pub restricted_bundled: bool,
    pub system_fonts_policy: String,
}

pub fn build_install_plan(
    selected: &[InstallComponent],
    install_dir: PathBuf,
    data_root: Option<PathBuf>,
    portable: bool,
    offline_bundle: Option<PathBuf>,
) -> Result<InstallPlan, CoreError> {
    let data_root =
        data_root.unwrap_or_else(|| install_dir.join(if portable { "data" } else { "user-data" }));
    validate_roots(&install_dir, &data_root)?;
    let components = selected
        .iter()
        .copied()
        .chain([InstallComponent::Cli])
        .collect::<BTreeSet<_>>();
    let estimated_bytes = components
        .iter()
        .copied()
        .map(component_estimated_bytes)
        .sum();
    Ok(InstallPlan {
        components,
        install_dir,
        data_root,
        portable,
        requires_admin: false,
        offline_bundle,
        estimated_bytes,
        sandbox_enabled: true,
    })
}

pub fn execute_install(plan: &InstallPlan) -> Result<InstallReceipt, CoreError> {
    validate_roots(&plan.install_dir, &plan.data_root)?;
    if plan.requires_admin
        || !plan.sandbox_enabled
        || !plan.components.contains(&InstallComponent::Cli)
    {
        return Err(invalid(
            "Install plan requires an unprivileged, sandbox-enabled CLI.",
        ));
    }
    let payloads = load_payloads(&plan.components, plan.offline_bundle.as_deref())?;
    let files = payloads
        .iter()
        .map(|(name, bytes)| (format!("bin/{name}"), sha(bytes)))
        .collect();
    let receipt = InstallReceipt {
        schema_version: SCHEMA,
        components: plan.components.clone(),
        install_dir: plan.install_dir.clone(),
        data_root: plan.data_root.clone(),
        portable: plan.portable,
        requires_admin: false,
        estimated_bytes: plan
            .components
            .iter()
            .copied()
            .map(component_estimated_bytes)
            .sum(),
        sandbox_enabled: true,
        signed: false,
        files,
    };
    check_existing_install(&receipt)?;
    ensure_data_root(&plan.data_root)?;
    let bin = plan.install_dir.join("bin");
    fs::create_dir_all(&bin).map_err(storage)?;
    for (name, bytes) in payloads {
        atomic_write(&bin.join(name), &bytes)?;
    }
    write_receipt(&receipt)?;
    Ok(receipt)
}

pub fn resolve_runtime_data_root(
    install_dir: &Path,
    explicit_data_root: Option<&Path>,
    fallback_user_data: &Path,
) -> Result<PathBuf, CoreError> {
    let local = install_dir.join("user-data");
    let mut root = explicit_data_root.unwrap_or(&local);
    validate_roots(install_dir, root)?;
    if explicit_data_root.is_none() && probe(install_dir).is_err() {
        root = fallback_user_data;
        validate_roots(install_dir, root)?;
    }
    ensure_data_root(root)?;
    Ok(root.to_path_buf())
}

pub fn relocate_portable_install(
    from_dir: &Path,
    to_dir: &Path,
) -> Result<InstallReceipt, CoreError> {
    let old_data = from_dir.join("data");
    let new_data = to_dir.join("data");
    validate_roots(from_dir, &old_data)?;
    validate_roots(to_dir, &new_data)?;
    if from_dir.starts_with(to_dir) || to_dir.starts_with(from_dir) {
        return Err(invalid(
            "Portable relocation requires separate source and destination trees.",
        ));
    }
    let mut receipt = read_receipt(from_dir, &old_data)?;
    if !receipt.portable {
        return Err(invalid(
            "Only portable installs with a nested data directory can be relocated.",
        ));
    }
    for (name, expected) in &receipt.files {
        if !matches_hash(&from_dir.join(name), expected)? {
            return Err(signature_failed());
        }
    }
    let source_files = tree_files(from_dir)?;
    fs::create_dir(to_dir).map_err(storage)?;
    for rel in source_files {
        let to = to_dir.join(&rel);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(storage)?;
        }
        fs::copy(from_dir.join(rel), to).map_err(storage)?;
    }
    receipt.install_dir = to_dir.to_path_buf();
    receipt.data_root = new_data;
    ensure_data_root(&receipt.data_root)?;
    write_receipt(&receipt)?;
    Ok(receipt)
}

pub fn repair_install(
    install_dir: &Path,
    data_root: &Path,
    offline_bundle: Option<&Path>,
) -> Result<RepairReceipt, CoreError> {
    let receipt = read_receipt(install_dir, data_root)?;
    let mut restored_files = Vec::new();
    for (name, expected) in &receipt.files {
        if !matches_hash(&install_dir.join(name), expected)? {
            restored_files.push(name.clone());
        }
    }
    let preserved_profile_files = tree_files(&data_root.join("profiles"))?.len();
    if !restored_files.is_empty() {
        let payloads = load_payloads(&receipt.components, offline_bundle)?;
        for name in &restored_files {
            let basename = name.strip_prefix("bin/").ok_or_else(signature_failed)?;
            let bytes = payloads.get(basename).ok_or_else(signature_failed)?;
            if receipt.files.get(name) != Some(&sha(bytes)) {
                return Err(signature_failed());
            }
        }
        fs::create_dir_all(install_dir.join("bin")).map_err(storage)?;
        for name in &restored_files {
            let bytes = name
                .strip_prefix("bin/")
                .and_then(|base| payloads.get(base))
                .ok_or_else(signature_failed)?;
            atomic_write(&install_dir.join(name), bytes)?;
        }
    }
    Ok(RepairReceipt {
        restored_files,
        preserved_profile_files,
    })
}

pub fn uninstall_install(
    install_dir: &Path,
    data_root: &Path,
    purge_data: bool,
) -> Result<UninstallReceipt, CoreError> {
    let receipt = read_receipt(install_dir, data_root)?;
    for name in receipt.files.keys() {
        remove_file(&install_dir.join(name))?;
    }
    remove_file(&install_dir.join(RECEIPT))?;
    remove_empty_dir(&install_dir.join("bin"))?;
    if purge_data && metadata(data_root)?.is_some() {
        fs::remove_dir_all(data_root).map_err(storage)?;
    }
    let removed_install_dir = remove_empty_dir(install_dir)?;
    Ok(UninstallReceipt {
        removed_install_dir,
        data_preserved: !purge_data,
        data_purged: purge_data,
    })
}

pub fn inspect_extension_provenance(path: &Path) -> Result<ExtensionProvenance, CoreError> {
    let unsupported = || {
        error(
            ErrorCode::UnsupportedCapability,
            "Unsupported extension format.",
        )
    };
    let meta = metadata(path)?.ok_or_else(unsupported)?;
    let (format, family, sha256) = if meta.is_dir()
        && metadata(&path.join("manifest.json"))?.is_some_and(|meta| meta.is_file())
    {
        let mut hash = Sha256::new();
        for file in tree_files(path)? {
            let name = file
                .to_str()
                .ok_or_else(|| invalid("Extension file paths must be UTF-8."))?
                .replace('\\', "/");
            let digest = file_hash(&path.join(&file))?;
            hash.update(name.len().to_be_bytes());
            hash.update(name.as_bytes());
            hash.update(digest.as_bytes());
        }
        (
            ExtensionFormat::ChromiumUnpacked,
            EngineFamily::Chromium,
            hex::encode(hash.finalize()),
        )
    } else if meta.is_file() {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .ok_or_else(unsupported)?;
        let (format, family) = if ext.eq_ignore_ascii_case("crx") {
            (ExtensionFormat::ChromiumCrx3, EngineFamily::Chromium)
        } else if ext.eq_ignore_ascii_case("xpi") {
            (ExtensionFormat::FirefoxXpi, EngineFamily::Firefox)
        } else {
            return Err(unsupported());
        };
        (format, family, file_hash(path)?)
    } else {
        return Err(unsupported());
    };
    Ok(ExtensionProvenance {
        path: path.to_path_buf(),
        format,
        sha256,
        engine_family: Some(family),
    })
}

pub fn media_codec_inventory() -> MediaCodecInventory {
    MediaCodecInventory {
        open_codecs: ["AV1", "VP9", "Opus", "Vorbis", "FLAC"].map(str::to_owned).to_vec(),
        restricted_proprietary_codecs: ["H.264/AVC", "AAC", "HEVC", "Widevine CDM"].map(str::to_owned).to_vec(),
        restricted_bundled: false,
        system_fonts_policy: "Font availability depends on the host. This inventory does not claim that any system font is bundled or installed.".into(),
    }
}

fn component_files(
    components: &BTreeSet<InstallComponent>,
) -> impl Iterator<Item = &'static str> + '_ {
    components
        .iter()
        .flat_map(|component| match component {
            InstallComponent::Cli => &["numera-core.component", "numera-core-daemon.component"][..],
            InstallComponent::Gui => &["numera-core-gui.component"][..],
            InstallComponent::Chromium => &["engine-chromium.component"][..],
            InstallComponent::Firefox => &["engine-firefox.component"][..],
        })
        .copied()
}

#[derive(Deserialize)]
struct OfflineManifest {
    schema_version: u32,
    files: BTreeMap<String, String>,
}

fn load_payloads(
    components: &BTreeSet<InstallComponent>,
    bundle: Option<&Path>,
) -> Result<BTreeMap<&'static str, Vec<u8>>, CoreError> {
    let mut payloads = BTreeMap::new();
    let offline = bundle
        .map(|dir| -> Result<_, CoreError> {
            reject_link_ancestors(dir)?;
            let manifest: OfflineManifest =
                serde_json::from_slice(&read_file(&dir.join(MANIFEST))?)
                    .map_err(|_| signature_failed())?;
            if manifest.schema_version != SCHEMA {
                return Err(signature_failed());
            }
            Ok((dir, manifest))
        })
        .transpose()?;
    for name in component_files(components) {
        let bytes = if let Some((dir, manifest)) = &offline {
            let bytes = read_file(&dir.join(name))?;
            if manifest.files.get(name) != Some(&sha(&bytes)) {
                return Err(signature_failed());
            }
            bytes
        } else {
            format!("Numera installation descriptor v1\ncomponent={name}\nsandbox=enabled\n")
                .into_bytes()
        };
        payloads.insert(name, bytes);
    }
    Ok(payloads)
}

fn check_existing_install(receipt: &InstallReceipt) -> Result<(), CoreError> {
    if metadata(&receipt.data_root.join(RECEIPT))?.is_some()
        || metadata(&receipt.install_dir.join(RECEIPT))?.is_some()
    {
        if read_receipt(&receipt.install_dir, &receipt.data_root)? != *receipt {
            return Err(invalid(
                "Existing installation has a different receipt; use a new installation directory.",
            ));
        }
    } else {
        for name in receipt.files.keys() {
            if metadata(&receipt.install_dir.join(name))?.is_some() {
                return Err(invalid("Installation would overwrite an unmanaged file."));
            }
        }
    }
    Ok(())
}

fn read_receipt(install: &Path, data: &Path) -> Result<InstallReceipt, CoreError> {
    validate_roots(install, data)?;
    let data_receipt = data.join(RECEIPT);
    let path = if metadata(&data_receipt)?.is_some() {
        data_receipt
    } else {
        install.join(RECEIPT)
    };
    let receipt: InstallReceipt =
        serde_json::from_slice(&read_file(&path)?).map_err(|_| signature_failed())?;
    let expected: BTreeSet<_> = component_files(&receipt.components)
        .map(|name| format!("bin/{name}"))
        .collect();
    if receipt.schema_version != SCHEMA
        || receipt.install_dir != install
        || receipt.data_root != data
        || !receipt.components.contains(&InstallComponent::Cli)
        || !receipt.sandbox_enabled
        || !receipt.files.keys().eq(expected.iter())
    {
        return Err(signature_failed());
    }
    Ok(receipt)
}

fn write_receipt(receipt: &InstallReceipt) -> Result<(), CoreError> {
    let bytes = serde_json::to_vec_pretty(receipt)
        .map_err(|_| invalid("Cannot encode installation receipt."))?;
    atomic_write(&receipt.data_root.join(RECEIPT), &bytes)?;
    if probe(&receipt.install_dir).is_ok() {
        atomic_write(&receipt.install_dir.join(RECEIPT), &bytes)?;
    }
    Ok(())
}

fn validate_roots(install: &Path, data: &Path) -> Result<(), CoreError> {
    for path in [install, data] {
        if !path.is_absolute()
            || path.parent().is_none()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir))
            || path
                .to_string_lossy()
                .split(['/', '\\'])
                .any(|segment| segment == "..")
        {
            return Err(invalid(
                "Installation and data roots must be absolute, non-root paths without parent traversal.",
            ));
        }
        reject_link_ancestors(path)?;
    }
    if install.starts_with(data)
        || data.starts_with(install.join("bin"))
        || data.starts_with(install.join(RECEIPT))
    {
        return Err(invalid(
            "Data root overlaps the managed installation files.",
        ));
    }
    reject_link_ancestors(&install.join("bin"))
}

fn ensure_data_root(path: &Path) -> Result<(), CoreError> {
    for dir in [path.to_path_buf(), path.join("profiles"), path.join("logs")] {
        reject_link_ancestors(&dir)?;
        fs::create_dir_all(&dir).map_err(storage)?;
        probe(&dir)?;
    }
    Ok(())
}

fn reject_link_ancestors(path: &Path) -> Result<(), CoreError> {
    for ancestor in path.ancestors().filter(|path| !path.as_os_str().is_empty()) {
        metadata(ancestor)?;
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || is_reparse_point(&meta) => Err(invalid(
            "Symbolic links and reparse points are not valid installation paths.",
        )),
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(storage(err)),
    }
}

#[cfg(windows)]
fn is_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_reparse_point(_: &fs::Metadata) -> bool {
    false
}

fn probe(dir: &Path) -> Result<(), CoreError> {
    if !metadata(dir)?.is_some_and(|meta| meta.is_dir() && !meta.permissions().readonly()) {
        return Err(invalid("Directory is not writable."));
    }
    let temp = dir.join(format!(".install-probe-{}", Uuid::new_v4().simple()));
    drop(File::create_new(&temp).map_err(storage)?);
    fs::remove_file(temp).map_err(storage)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if metadata(path)?.is_some_and(|meta| !meta.is_file()) {
        return Err(invalid("Managed destination is not a regular file."));
    }
    let temp = path.with_file_name(format!(".install-write-{}", Uuid::new_v4().simple()));
    let mut file = File::create_new(&temp).map_err(storage)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(storage)
}

fn remove_file(path: &Path) -> Result<(), CoreError> {
    if let Some(meta) = metadata(path)? {
        if !meta.is_file() {
            return Err(invalid("Managed file is not a regular file."));
        }
        fs::remove_file(path).map_err(storage)?;
    }
    Ok(())
}

fn remove_empty_dir(path: &Path) -> Result<bool, CoreError> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(false),
        Err(err) => Err(storage(err)),
    }
}

fn tree_files(root: &Path) -> Result<Vec<PathBuf>, CoreError> {
    let mut files = Vec::new();
    if metadata(root)?.is_none() {
        return Ok(files);
    }
    let mut pending = vec![PathBuf::new()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(root.join(&dir)).map_err(storage)? {
            let entry = entry.map_err(storage)?;
            let rel = dir.join(entry.file_name());
            let meta = metadata(&entry.path())?
                .ok_or_else(|| invalid("A file disappeared during traversal."))?;
            if meta.is_dir() {
                pending.push(rel);
            } else if meta.is_file() {
                files.push(rel);
            } else {
                return Err(invalid(
                    "Only regular files and directories may be copied or inventoried.",
                ));
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

fn read_file(path: &Path) -> Result<Vec<u8>, CoreError> {
    fs::read(regular(path)?).map_err(storage)
}
fn regular(path: &Path) -> Result<&Path, CoreError> {
    if !metadata(path)?.is_some_and(|meta| meta.is_file()) {
        return Err(error(
            ErrorCode::MissingPackage,
            "A required installation file is missing or not a regular file.",
        ));
    }
    Ok(path)
}
fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn file_hash(path: &Path) -> Result<String, CoreError> {
    let mut reader = File::open(regular(path)?).map_err(storage)?;
    let mut hash = Sha256::new();
    let mut bytes = [0; 8192];
    while let length @ 1.. = reader.read(&mut bytes).map_err(storage)? {
        hash.update(&bytes[..length]);
    }
    Ok(hex::encode(hash.finalize()))
}
fn matches_hash(path: &Path, expected: &str) -> Result<bool, CoreError> {
    Ok(metadata(path)?.is_some_and(|meta| meta.is_file()) && file_hash(path)? == expected)
}
fn storage(err: io::Error) -> CoreError {
    error(
        ErrorCode::UpdateBlocked,
        &format!("Installation storage operation failed: {err}"),
    )
}
fn signature_failed() -> CoreError {
    error(
        ErrorCode::SignatureFailed,
        "Installation files do not match the expected SHA-256 inventory.",
    )
}
fn invalid(message: &str) -> CoreError {
    error(ErrorCode::InvalidConfiguration, message)
}
fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: BTreeMap::new(),
    }
}
