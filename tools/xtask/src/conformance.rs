use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use core_contracts::{NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const CONTRACT: &str = "contracts/ncb-2";
const BUNDLE: &str = "contracts/ncb-2/conformance/bundle.json";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConformanceBundle {
    pub namespace: String,
    pub wire_major: u32,
    pub schema_revision: u32,
    pub compatible_client_ranges: BTreeMap<String, String>,
    pub files: BTreeMap<String, String>,
    pub bundle_digest: String,
}

pub fn build_bundle(root: &Path) -> Result<ConformanceBundle, String> {
    let mut files = BTreeMap::new();
    for directory in ["schemas", "fixtures/positive", "fixtures/negative"] {
        let relative = format!("{CONTRACT}/{directory}");
        let directory = root.join(&relative);
        let count = files.len();
        for entry in
            fs::read_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?
        {
            let entry = entry.map_err(|e| format!("{}: {e}", directory.display()))?;
            if entry.path().extension().is_some_and(|ext| ext == "json") {
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| format!("Non-UTF-8 contract filename in {relative}"))?;
                let path = format!("{relative}/{name}");
                files.insert(path.clone(), file_digest(root, &path)?);
            }
        }
        if files.len() == count {
            return Err(format!("No JSON contract files found in {relative}"));
        }
    }
    let theme = format!("{CONTRACT}/theme-tokens-v1.json");
    files.insert(theme.clone(), file_digest(root, &theme)?);
    let mut hash = Sha256::new();
    for (path, digest) in &files {
        hash.update(path.as_bytes());
        hash.update(b":");
        hash.update(digest.as_bytes());
        hash.update(b"\n");
    }
    Ok(ConformanceBundle {
        namespace: NCB_NAMESPACE.into(),
        wire_major: NCB_WIRE_MAJOR,
        schema_revision: NCB_SCHEMA_REVISION,
        compatible_client_ranges: ["cli", "gui", "manager"]
            .into_iter()
            .map(|client| {
                (
                    client.into(),
                    format!("{NCB_WIRE_MAJOR}.{NCB_SCHEMA_REVISION}"),
                )
            })
            .collect(),
        files,
        bundle_digest: hex::encode(hash.finalize()),
    })
}

fn file_digest(root: &Path, relative: &str) -> Result<String, String> {
    if relative.contains(['\\', ':', '\r', '\n']) {
        return Err(format!("Noncanonical contract path: {relative}"));
    }
    let path = root.join(relative);
    let kind = fs::symlink_metadata(&path)
        .map_err(|e| format!("{relative}: {e}"))?
        .file_type();
    if !kind.is_file() {
        return Err(format!("Contract path is not a regular file: {relative}"));
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("{relative}: {e}"))?;
    Ok(hex::encode(Sha256::digest(text.as_bytes())))
}

pub fn verify_bundle(root: &Path) -> Result<ConformanceBundle, String> {
    let raw = fs::read(root.join(BUNDLE)).map_err(|e| format!("{BUNDLE}: {e}"))?;
    let bundle: ConformanceBundle =
        serde_json::from_slice(&raw).map_err(|e| format!("{BUNDLE}: {e}"))?;
    let expected = build_bundle(root)?;
    if bundle.namespace != expected.namespace
        || bundle.wire_major != expected.wire_major
        || bundle.schema_revision != expected.schema_revision
    {
        return Err(format!("{BUNDLE}: incorrect NCB-2 contract revision"));
    }
    if bundle.compatible_client_ranges != expected.compatible_client_ranges {
        return Err(format!("{BUNDLE}: incorrect client compatibility ranges"));
    }
    if !bundle.files.keys().eq(expected.files.keys()) {
        return Err(format!("{BUNDLE}: contract file set changed"));
    }
    for (path, digest) in &expected.files {
        if bundle.files.get(path) != Some(digest) {
            return Err(format!("{BUNDLE}: SHA-256 mismatch for {path}"));
        }
    }
    if bundle.bundle_digest != expected.bundle_digest {
        return Err(format!("{BUNDLE}: aggregate SHA-256 mismatch"));
    }
    Ok(bundle)
}

pub(crate) fn write_bundle(root: &Path) -> Result<ConformanceBundle, String> {
    let bundle = build_bundle(root)?;
    let mut content = serde_json::to_vec_pretty(&bundle).map_err(|e| format!("{BUNDLE}: {e}"))?;
    content.push(b'\n');
    fs::create_dir_all(root.join(CONTRACT).join("conformance"))
        .map_err(|e| format!("{BUNDLE}: {e}"))?;
    fs::write(root.join(BUNDLE), content).map_err(|e| format!("{BUNDLE}: {e}"))?;
    Ok(bundle)
}
