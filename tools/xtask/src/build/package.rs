//! Record externally built outputs and assemble an explicitly unsigned package.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use core_domain::{EngineFamily, PackageDigest, VerificationPolicy};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::checkpoint::{
    CheckpointManifest, MAX_STAGES, ensure_directory, file_metadata, hash_file, inventory_tree,
    validate_relative_path, verify_checkpoint, write_new,
};
use super::{BuildInputKey, BuildTarget, lower_hex};

const RUNTIME_PREFIX: &str = "runtime/";
const PACKAGE_MANIFEST: &str = "package-manifest.json";

#[derive(Debug, Clone)]
pub struct BuildRequest {
    pub target: BuildTarget,
    pub input_key: BuildInputKey,
    pub upstream_version: String,
    pub git_revision: String,
    pub total_stages: u32,
    pub checkpoint_dirs: Vec<PathBuf>,
    pub runtime_dir: PathBuf,
    pub entrypoint_relpath: String,
    pub source_lock_sha256: String,
    pub notice_paths: Vec<String>,
}

/// Evidence of supplied outputs, not proof of native execution or production qualification.
#[derive(Debug, Serialize)]
pub struct BuildEvidence {
    target: BuildTarget,
    input_key: BuildInputKey,
    upstream_version: String,
    git_revision: String,
    checkpoints: Vec<CheckpointManifest>,
    runtime_dir: PathBuf,
    entrypoint_relpath: String,
    runtime_files: BTreeMap<String, String>,
    source_lock_sha256: String,
    notice_paths: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct UnsignedDevelopmentPackage {
    pub schema_version: u32,
    pub engine_family: EngineFamily,
    pub target: BuildTarget,
    pub upstream_version: String,
    pub git_revision: String,
    pub input_key: BuildInputKey,
    pub verification_policy: VerificationPolicy,
    pub development_channel: &'static str,
    pub package_digest: PackageDigest,
    pub entrypoint_relpath: String,
    pub runtime_files: BTreeMap<String, String>,
    pub source_lock_sha256: String,
    pub notice_paths: Vec<String>,
}

pub fn verify_chromium_branding_artifacts(runtime_dir: &Path) -> Result<(), String> {
    for pak_name in ["chrome_100_percent.pak", "chrome_200_percent.pak"] {
        let pak_path = runtime_dir.join(pak_name);
        if pak_path.is_file() {
            let bytes = fs::read(&pak_path)
                .map_err(|err| format!("Cannot read {pak_name} for branding check: {err}"))?;
            verify_pak_v5_no_stock_logo(&bytes, pak_name)?;
        }
    }
    let en_pak = runtime_dir.join("locales").join("en-US.pak");
    if en_pak.is_file() {
        let bytes = fs::read(&en_pak)
            .map_err(|err| format!("Cannot read en-US.pak for branding check: {err}"))?;
        if !bytes
            .windows(b"Numera Chromium".len())
            .any(|w| w == b"Numera Chromium")
        {
            return Err("locales/en-US.pak does not contain 'Numera Chromium' branding.".into());
        }
    }
    Ok(())
}

/// Inspect PAK v5 PNG entries and fail if known stock Chromium product-logo IDs survive.
pub fn verify_pak_v5_no_stock_logo(bytes: &[u8], pak_name: &str) -> Result<(), String> {
    if bytes.len() < 12 {
        return Err(format!(
            "{pak_name} is too small to be a valid PAK v5 archive."
        ));
    }
    let version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if version != 5 {
        return Ok(());
    }
    let res_count = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    let table_end = 12usize
        .checked_add((res_count + 1).checked_mul(6).ok_or("PAK table overflow")?)
        .ok_or("PAK table end overflow")?;
    if bytes.len() < table_end {
        return Err(format!("{pak_name} resource table is truncated."));
    }
    // Resource IDs 13303 (32px/64px product logo) and 13305 (16px/32px product logo).
    for i in 0..res_count {
        let off = 12 + i * 6;
        let rid = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
        if rid != 13303 && rid != 13305 {
            continue;
        }
        let start = u32::from_le_bytes([
            bytes[off + 2],
            bytes[off + 3],
            bytes[off + 4],
            bytes[off + 5],
        ]) as usize;
        let next_off = off + 6;
        let end = u32::from_le_bytes([
            bytes[next_off + 2],
            bytes[next_off + 3],
            bytes[next_off + 4],
            bytes[next_off + 5],
        ]) as usize;
        if end > start && end <= bytes.len() {
            let blob = &bytes[start..end];
            if blob.starts_with(b"\x89PNG\r\n\x1a\n") {
                // Decode PNG center pixel to guard against stock Chromium blue (26,115,232)/(66,133,244).
                if contains_stock_chromium_blue_signature(blob) {
                    return Err(format!(
                        "{pak_name} entry {rid} still resembles stock Chromium blue logo."
                    ));
                }
            }
        }
    }
    Ok(())
}

fn contains_stock_chromium_blue_signature(png_bytes: &[u8]) -> bool {
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let Some(buf_len) = reader.output_buffer_size() else {
        return false;
    };
    let mut buf = vec![0u8; buf_len];
    let Ok(info) = reader.next_frame(&mut buf) else {
        return false;
    };
    let (w, h) = (info.width as usize, info.height as usize);
    if w == 0 || h == 0 {
        return false;
    }
    let bpp = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return false,
    };
    let pixel = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = (y * w + x) * bpp;
        (buf[i], buf[i + 1], buf[i + 2])
    };
    let is_stock_blue = |(r, g, b): (u8, u8, u8)| r < 90 && (105..=160).contains(&g) && b > 200;
    is_stock_blue(pixel(w / 2, h / 2)) || is_stock_blue(pixel(w / 2, h / 6))
}

/// Validate build outputs and their stage records without running any compiler.
pub fn build_engine(req: &BuildRequest) -> Result<BuildEvidence, String> {
    let valid_version = req.upstream_version.split('.').count() == 4
        && req
            .upstream_version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    if !valid_version
        || !lower_hex(&req.git_revision, 40)
        || !lower_hex(&req.source_lock_sha256, 64)
    {
        return Err(
            "Build evidence requires a Chromium version, Git revision, and source lock SHA-256."
                .into(),
        );
    }
    if !(1..=MAX_STAGES).contains(&req.total_stages)
        || req.checkpoint_dirs.len() != req.total_stages as usize
    {
        return Err(
            "Build evidence requires one checkpoint directory per configured stage.".into(),
        );
    }
    let checkpoints = (1..=req.total_stages)
        .zip(&req.checkpoint_dirs)
        .map(|(stage, dir)| {
            let manifest = verify_checkpoint(dir, req.target, &req.input_key, stage)
                .map_err(|error| format!("Checkpoint {stage}: {error}"))?;
            if manifest.total_stages != req.total_stages {
                return Err(format!("Checkpoint {stage} has a different stage count."));
            }
            Ok(manifest)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let entrypoint = match req.target {
        BuildTarget::WindowsX8664 => "runtime/chrome.exe",
        BuildTarget::LinuxX8664 => "runtime/chrome",
    };
    if req.entrypoint_relpath != entrypoint {
        return Err(format!(
            "Chromium entrypoint for this target must be {entrypoint}."
        ));
    }
    if req.notice_paths.is_empty() {
        return Err("Build evidence requires at least one notice file.".into());
    }
    let mut notice_paths = req.notice_paths.clone();
    notice_paths.sort_unstable();
    if notice_paths.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("Notice paths must be unique.".into());
    }
    let runtime_files = runtime_inventory(&req.runtime_dir)?;
    for relpath in std::iter::once(&req.entrypoint_relpath).chain(&notice_paths) {
        validate_relative_path(relpath)?;
        if !runtime_files.contains_key(relpath) {
            return Err(format!("Required runtime file is missing: {relpath:?}."));
        }
    }
    Ok(BuildEvidence {
        target: req.target,
        input_key: req.input_key.clone(),
        upstream_version: req.upstream_version.clone(),
        git_revision: req.git_revision.clone(),
        checkpoints,
        runtime_dir: req.runtime_dir.clone(),
        entrypoint_relpath: req.entrypoint_relpath.clone(),
        runtime_files,
        source_lock_sha256: req.source_lock_sha256.clone(),
        notice_paths,
    })
}

/// Copy inventoried outputs to a fresh directory and verify the copied bytes.
pub fn package_engine(
    evidence: &BuildEvidence,
    out_dir: &Path,
) -> Result<UnsignedDevelopmentPackage, String> {
    if runtime_inventory(&evidence.runtime_dir)? != evidence.runtime_files {
        return Err("Runtime contents changed after build evidence was recorded.".into());
    }
    let mut sha = Sha256::new();
    for (path, file_hash) in &evidence.runtime_files {
        sha.update(path.as_bytes());
        sha.update(b"\t");
        sha.update(file_hash.as_bytes());
        sha.update(b"\n");
    }
    let package_digest = PackageDigest::parse(format!("sha256:{}", hex::encode(sha.finalize())))
        .map_err(|error| error.to_string())?;
    let package = UnsignedDevelopmentPackage {
        schema_version: 1,
        engine_family: EngineFamily::Chromium,
        target: evidence.target,
        upstream_version: evidence.upstream_version.clone(),
        git_revision: evidence.git_revision.clone(),
        input_key: evidence.input_key.clone(),
        verification_policy: VerificationPolicy::UnsignedDevelopment,
        development_channel: "dev-unsigned",
        package_digest,
        entrypoint_relpath: evidence.entrypoint_relpath.clone(),
        runtime_files: evidence.runtime_files.clone(),
        source_lock_sha256: evidence.source_lock_sha256.clone(),
        notice_paths: evidence.notice_paths.clone(),
    };
    let manifest = serde_json::to_vec_pretty(&package).map_err(|error| error.to_string())?;
    fs::create_dir(out_dir)
        .map_err(|error| format!("Cannot create fresh package directory: {error}"))?;
    let result = copy_runtime(evidence, out_dir)
        .and_then(|()| write_new(&out_dir.join(PACKAGE_MANIFEST), &manifest));
    if let Err(error) = result {
        return Err(match fs::remove_dir_all(out_dir) {
            Ok(()) => error,
            Err(cleanup) => format!("{error}; could not remove incomplete package: {cleanup}"),
        });
    }
    Ok(package)
}

fn copy_runtime(evidence: &BuildEvidence, out_dir: &Path) -> Result<(), String> {
    for (path, digest) in &evidence.runtime_files {
        let relative = path
            .strip_prefix(RUNTIME_PREFIX)
            .ok_or("Build evidence has a non-runtime path.")?;
        let source = evidence.runtime_dir.join(relative);
        if !file_metadata(&source)?.is_file() {
            return Err("Runtime entry is no longer a regular file.".into());
        }
        let output = out_dir.join(path);
        let parent = output
            .parent()
            .ok_or("Runtime file has no package parent.")?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Cannot create package subdirectory: {error}"))?;
        fs::copy(source, &output).map_err(|error| format!("Cannot copy runtime file: {error}"))?;
        if hash_file(&output)? != *digest {
            return Err(format!("Runtime file changed while packaging: {path:?}."));
        }
    }
    Ok(())
}

fn runtime_inventory(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    ensure_directory(dir)?;
    verify_chromium_branding_artifacts(dir)?;
    Ok(inventory_tree(dir, None)?
        .into_iter()
        .map(|(path, hash)| (format!("{RUNTIME_PREFIX}{path}"), hash))
        .collect())
}

pub fn assert_not_production_approved(_pkg: &UnsignedDevelopmentPackage) -> Result<(), String> {
    Err("SignatureFailed: unsigned development packages cannot qualify for production.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::checkpoint::create_checkpoint;

    #[test]
    fn pak_logo_verifier_rejects_stock_blue_and_accepts_numera_logo() -> Result<(), String> {
        // Encode a 16x16 stock Chromium blue PNG (26, 115, 232, 255).
        let mut stock_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut stock_png, 16, 16);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            let pixels = [26u8, 115, 232, 255].repeat(16 * 16);
            writer
                .write_image_data(&pixels)
                .map_err(|e| e.to_string())?;
        }
        assert!(contains_stock_chromium_blue_signature(&stock_png));

        let custom_png = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../engines/chromium/branding/product_logo_64.png"),
        )
        .map_err(|e| e.to_string())?;
        assert!(!contains_stock_chromium_blue_signature(&custom_png));

        // Build minimal PAK v5 archive containing resource ID 13303.
        let mut pak = Vec::new();
        pak.extend_from_slice(&5u32.to_le_bytes()); // version
        pak.extend_from_slice(&[1u8, 0, 0, 0]); // encoding + padding
        pak.extend_from_slice(&1u16.to_le_bytes()); // res_count = 1
        pak.extend_from_slice(&0u16.to_le_bytes()); // alias_count = 0
        let data_offset = 12u32 + 12u32;
        pak.extend_from_slice(&13303u16.to_le_bytes());
        pak.extend_from_slice(&data_offset.to_le_bytes());
        pak.extend_from_slice(&0u16.to_le_bytes());
        pak.extend_from_slice(&(data_offset + stock_png.len() as u32).to_le_bytes());
        pak.extend_from_slice(&stock_png);
        assert!(verify_pak_v5_no_stock_logo(&pak, "chrome_200_percent.pak").is_err());

        let mut good_pak = pak[..18].to_vec();
        good_pak.extend_from_slice(&0u16.to_le_bytes());
        good_pak.extend_from_slice(&(data_offset + custom_png.len() as u32).to_le_bytes());
        good_pak.extend_from_slice(&custom_png);
        verify_pak_v5_no_stock_logo(&good_pak, "chrome_200_percent.pak")?;
        Ok(())
    }

    fn build_request(root: &Path) -> Result<BuildRequest, String> {
        let runtime_dir = root.join("runtime files");
        fs::create_dir(&runtime_dir).map_err(|error| error.to_string())?;
        fs::write(runtime_dir.join("chrome"), b"test-only runtime")
            .map_err(|error| error.to_string())?;
        fs::write(runtime_dir.join("LICENSE"), b"test-only notice")
            .map_err(|error| error.to_string())?;
        let checkpoint = root.join("checkpoint");
        fs::create_dir(&checkpoint).map_err(|error| error.to_string())?;
        fs::write(checkpoint.join("stage-result"), b"test-only stage")
            .map_err(|error| error.to_string())?;
        let target = BuildTarget::LinuxX8664;
        let input_key = BuildInputKey(format!("sha256:{}", "a".repeat(64)));
        create_checkpoint(&checkpoint, target, &input_key, 1, 1, true)?;
        Ok(BuildRequest {
            target,
            input_key,
            upstream_version: "123.4.5.6".to_owned(),
            git_revision: "b".repeat(40),
            total_stages: 1,
            checkpoint_dirs: vec![checkpoint],
            runtime_dir,
            entrypoint_relpath: "runtime/chrome".to_owned(),
            source_lock_sha256: "c".repeat(64),
            notice_paths: vec!["runtime/LICENSE".to_owned()],
        })
    }

    #[test]
    fn packages_only_as_unsigned_dev_with_canonical_runtime_digest()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let request = build_request(tmp.path())?;
        let evidence = build_engine(&request)?;
        let out = tmp.path().join("portable package");
        let package = package_engine(&evidence, &out)?;
        assert_eq!(
            package.verification_policy,
            VerificationPolicy::UnsignedDevelopment
        );
        assert_eq!(package.development_channel, "dev-unsigned");
        assert!(assert_not_production_approved(&package).is_err());
        assert!(out.join("package-manifest.json").is_file());
        assert_eq!(fs::read(out.join("runtime/chrome"))?, b"test-only runtime");
        let mut digest_input = String::new();
        for path in ["runtime/LICENSE", "runtime/chrome"] {
            use std::fmt::Write as _;
            let sha = hex::encode(Sha256::digest(fs::read(out.join(path))?));
            assert_eq!(package.runtime_files.get(path), Some(&sha));
            writeln!(digest_input, "{path}\t{sha}")?;
        }
        assert_eq!(
            package.package_digest,
            PackageDigest::from_bytes(digest_input.as_bytes())
        );
        assert!(package_engine(&evidence, &out).is_err());
        Ok(())
    }

    #[test]
    fn rejects_unverified_stage_and_tampered_runtime() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let mut request = build_request(tmp.path())?;
        request.total_stages = 2;
        assert!(build_engine(&request).is_err());
        request.total_stages = 1;
        let evidence = build_engine(&request)?;
        fs::write(request.runtime_dir.join("chrome"), b"test-only runtimE")?;
        let out = tmp.path().join("package");
        assert!(package_engine(&evidence, &out).is_err());
        assert!(!out.exists());
        let Some(stage) = request.checkpoint_dirs.first() else {
            return Err("missing fixture stage".into());
        };
        fs::write(stage.join("stage-result"), b"test-only stagE")?;
        assert!(build_engine(&request).is_err());
        Ok(())
    }
}
