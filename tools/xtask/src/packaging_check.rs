//! Static checks for packaging, branding, theme, and CLI dependencies.
#![forbid(unsafe_code)]

use std::{fs, path::Path};

use serde_json::Value;

pub fn verify_packaging_and_theme_contracts(root: &Path) -> Result<Vec<String>, String> {
    for name in [
        "logo.svg",
        "numera-core-256.png",
        "numera-core-512.png",
        "numera-core.ico",
    ] {
        let path = format!("assets/branding/{name}");
        let metadata = fs::metadata(root.join(&path)).map_err(|err| format!("{path}: {err}"))?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(format!("{path} must be a nonempty file"));
        }
    }
    require_text(root, "assets/branding/numera-core.rc", &["numera-core.ico"])?;
    for (tauri_rel, brand_rel) in [
        (
            "apps/core-gui/icons/icon.ico",
            "assets/branding/numera-core.ico",
        ),
        (
            "apps/core-gui/icons/icon.png",
            "assets/branding/numera-core-512.png",
        ),
    ] {
        let tauri_bytes =
            fs::read(root.join(tauri_rel)).map_err(|err| format!("{tauri_rel}: {err}"))?;
        let brand_bytes =
            fs::read(root.join(brand_rel)).map_err(|err| format!("{brand_rel}: {err}"))?;
        if tauri_bytes != brand_bytes {
            return Err(format!("{tauri_rel} does not match canonical {brand_rel}"));
        }
    }
    require_text(
        root,
        "packaging/windows/numera-core.wxs",
        &[
            "Scope=\"perUser\"",
            "MajorUpgrade",
            "CoreCliFeature",
            "GuiFeature",
            "Numera-Browser-core-cli.exe",
            "Numera core Browser.exe",
            "NumeraCoreIcon.ico",
            "ARPPRODUCTICON",
            "numera-core.ico",
            "uninstall.exe",
        ],
    )?;
    forbid_text(
        root,
        "packaging/windows/numera-core.wxs",
        &["numera-core-daemon.exe", "numera-core-engine-host.exe"],
    )?;
    require_text(
        root,
        "tools/xtask/src/release_package/windows.rs",
        &[
            "\"x64\" => \"windows_x86_64\"",
            "\"arm64\" => \"windows_aarch64\"",
            "numera-core.wxs",
        ],
    )?;
    forbid_text(
        root,
        "tools/xtask/src/release_package/windows.rs",
        &["numera-core-daemon.exe", "numera-core-engine-host.exe"],
    )?;
    let desktop_path = "packaging/linux/numera-core.desktop";
    let desktop = read_text(root, desktop_path)?;
    for entry in ["Icon=numera-core", "Exec=\"Numera core Browser\""] {
        if !desktop.lines().any(|line| line == entry) {
            return Err(format!("{desktop_path} is missing {entry}"));
        }
    }
    require_text(
        root,
        "tools/xtask/src/release_package/linux.rs",
        &[
            "\"x86_64\" => \"amd64\"",
            "\"aarch64\" => \"arm64\"",
            "Numera-Browser-core-cli-linux-{arch}.tar.gz",
        ],
    )?;
    forbid_text(
        root,
        "tools/xtask/src/release_package/linux.rs",
        &["numera-core-daemon", "numera-core-engine-host"],
    )?;
    for removed in [
        "packaging/windows/package-windows.ps1",
        "packaging/linux/package-linux.sh",
    ] {
        if root.join(removed).exists() {
            return Err(format!(
                "Legacy packaging script must stay removed: {removed}"
            ));
        }
    }
    require_text(root, "docs/media-and-extensions.md", &[])?;

    let theme_path = "contracts/ncb-2/theme-tokens-v1.json";
    let theme: Value = serde_json::from_str(&read_text(root, theme_path)?)
        .map_err(|err| format!("{theme_path}: {err}"))?;
    if theme["policy"]["website_appearance_isolated"].as_bool() != Some(true)
        || theme["dark"]["focus-ring"].as_str() != Some("#b7adff")
        || theme["light"]["focus-ring"].as_str() != Some("#5b4be0")
    {
        return Err(format!(
            "{theme_path} must preserve focus colors and website appearance isolation"
        ));
    }
    verify_headless_cli(root)?;
    Ok([
        "packaging_assets_verified=true",
        "theme_isolation_and_focus_verified=true",
        "headless_cli_dependencies_verified=true",
    ]
    .map(String::from)
    .to_vec())
}

fn read_text(root: &Path, path: &str) -> Result<String, String> {
    let text = fs::read_to_string(root.join(path)).map_err(|err| format!("{path}: {err}"))?;
    if text.trim().is_empty() {
        return Err(format!("{path} is empty"));
    }
    Ok(text)
}

fn require_text(root: &Path, path: &str, required: &[&str]) -> Result<(), String> {
    let text = read_text(root, path)?;
    for value in required {
        if !text.contains(value) {
            return Err(format!("{path} is missing {value}"));
        }
    }
    Ok(())
}

fn forbid_text(root: &Path, path: &str, forbidden: &[&str]) -> Result<(), String> {
    let text = read_text(root, path)?;
    for value in forbidden {
        if text.contains(value) {
            return Err(format!("{path} must not contain removed entry {value}"));
        }
    }
    Ok(())
}

fn verify_headless_cli(root: &Path) -> Result<(), String> {
    let path = "crates/core-cli/Cargo.toml";
    let manifest: toml::Table =
        toml::from_str(&read_text(root, path)?).map_err(|err| format!("{path}: {err}"))?;
    const RUNTIME: &[&str] = &[
        "clap",
        "core-client",
        "core-contracts",
        "core-daemon",
        "core-domain",
        "core-engine-host",
        "core-identity",
        "hex",
        "jiff",
        "serde",
        "serde_json",
        "sha2",
        "tokio",
        "uuid",
    ];
    for (kind, table) in std::iter::once(&manifest)
        .chain(
            manifest
                .get("target")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flat_map(|targets| targets.values().filter_map(toml::Value::as_table)),
        )
        .flat_map(|table| {
            ["dependencies", "dev-dependencies", "build-dependencies"]
                .into_iter()
                .filter_map(|kind| {
                    table
                        .get(kind)
                        .and_then(toml::Value::as_table)
                        .map(|deps| (kind, deps))
                })
        })
    {
        let allowed = match kind {
            "dependencies" => RUNTIME,
            "dev-dependencies" => &["tempfile"],
            _ => &["embed-resource"],
        };
        for (name, value) in table {
            let package = value
                .get("package")
                .and_then(toml::Value::as_str)
                .map_or(name.as_str(), |name| name);
            if !allowed.contains(&package) {
                return Err(format!("{path} has an unreviewed {kind} entry: {package}"));
            }
        }
    }
    Ok(())
}
