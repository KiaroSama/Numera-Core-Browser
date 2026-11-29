#![forbid(unsafe_code)]

use core_cli::install::{
    ExtensionFormat, InstallComponent, InstallReceipt, build_install_plan, execute_install,
    inspect_extension_provenance, media_codec_inventory, relocate_portable_install, repair_install,
    resolve_runtime_data_root, uninstall_install,
};
use core_contracts::CoreError;
use core_domain::{EngineFamily, ErrorCode};
use core_uninstaller::{
    UninstallPlan, build_msiexec_command, execute_uninstall_plan, validate_product_code,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const COMPONENTS: [InstallComponent; 2] = [InstallComponent::Cli, InstallComponent::Chromium];
const PAYLOADS: [(&str, &[u8]); 3] = [
    ("numera-core.component", b"fixture CLI payload"),
    ("numera-core-daemon.component", b"fixture daemon payload"),
    ("engine-chromium.component", b"fixture Chromium payload"),
];
const PROFILE_FILES: [(&str, &[u8]); 2] = [
    (
        "profiles/user-1/Default/Cookies",
        b"SQLite format 3\0fixture cookies",
    ),
    (
        "profiles/user-1/Default/Preferences",
        br#"{"profile":{"name":"Fixture"}}"#,
    ),
];

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn rejected<T>(result: Result<T, CoreError>, expected: ErrorCode) {
    assert_eq!(result.err().map(|error| error.code), Some(expected));
}

fn assert_selected_components(receipt: &InstallReceipt) -> TestResult {
    assert!(!receipt.requires_admin);
    assert!(receipt.sandbox_enabled);
    assert!(receipt.estimated_bytes > 0);
    assert!(!receipt.signed);
    assert_eq!(receipt.components, BTreeSet::from(COMPONENTS));
    let mut installed = fs::read_dir(receipt.install_dir.join("bin"))?
        .map(|entry| entry.map(|entry| PathBuf::from(entry.file_name())))
        .collect::<Result<Vec<_>, _>>()?;
    installed.sort_unstable();
    let mut expected = PAYLOADS.map(|(name, _)| PathBuf::from(name));
    expected.sort_unstable();
    assert_eq!(installed, expected);
    for (name, _) in PAYLOADS {
        let relative = format!("bin/{name}");
        assert_eq!(
            receipt.files.get(&relative),
            Some(&sha256(&fs::read(receipt.install_dir.join(&relative))?))
        );
    }
    Ok(())
}

fn offline_bundle(path: &Path) -> TestResult {
    fs::create_dir(path)?;
    let mut files = BTreeMap::new();
    for (name, bytes) in PAYLOADS {
        fs::write(path.join(name), bytes)?;
        files.insert(name, sha256(bytes));
    }
    fs::write(
        path.join("offline-manifest.json"),
        serde_json::to_vec(&json!({"schema_version": 1, "files": files}))?,
    )?;
    Ok(())
}

fn assert_extension_provenance(base: &Path) -> TestResult {
    let unpacked = base.join("chromium-extension");
    fs::create_dir(&unpacked)?;
    fs::write(
        unpacked.join("manifest.json"),
        br#"{"manifest_version":3,"name":"Fixture extension","version":"1.0.0"}"#,
    )?;
    let provenance = inspect_extension_provenance(&unpacked)?;
    assert_eq!(provenance.path, unpacked);
    assert_eq!(provenance.format, ExtensionFormat::ChromiumUnpacked);
    assert_eq!(provenance.engine_family, Some(EngineFamily::Chromium));
    fs::write(unpacked.join("content.js"), b"// Fixture content script.")?;
    assert_ne!(
        inspect_extension_provenance(&unpacked)?.sha256,
        provenance.sha256
    );

    let xpi = base.join("fixture.xpi");
    let xpi_bytes = b"fixture bytes for provenance only";
    fs::write(&xpi, xpi_bytes)?;
    let provenance = inspect_extension_provenance(&xpi)?;
    assert_eq!(provenance.path, xpi);
    assert_eq!(provenance.format, ExtensionFormat::FirefoxXpi);
    assert_eq!(provenance.engine_family, Some(EngineFamily::Firefox));
    assert_eq!(provenance.sha256, sha256(xpi_bytes));

    let unsupported = base.join("fixture.txt");
    fs::write(&unsupported, b"unsupported fixture")?;
    rejected(
        inspect_extension_provenance(&unsupported),
        ErrorCode::UnsupportedCapability,
    );
    Ok(())
}

#[test]
fn clean_install_without_admin_runtime() -> TestResult {
    let temp = tempfile::tempdir()?;
    let install = build_install_plan(&COMPONENTS, temp.path().join("per-user"), None, false, None)?;
    assert!(!install.requires_admin);
    assert!(install.sandbox_enabled);
    assert!(install.estimated_bytes > 0);
    let receipt = execute_install(&install)?;
    assert_selected_components(&receipt)?;
    assert_eq!(receipt.install_dir, install.install_dir);
    assert_eq!(receipt.data_root, install.data_root);

    let bundle = temp.path().join("offline-bundle");
    offline_bundle(&bundle)?;
    let offline = build_install_plan(
        &COMPONENTS,
        temp.path().join("offline-install"),
        None,
        false,
        Some(bundle.clone()),
    )?;
    let receipt = execute_install(&offline)?;
    assert_selected_components(&receipt)?;
    for (name, bytes) in PAYLOADS {
        assert_eq!(fs::read(receipt.install_dir.join("bin").join(name))?, bytes);
    }
    fs::write(
        bundle.join("engine-chromium.component"),
        b"tampered fixture",
    )?;
    let tampered = build_install_plan(
        &COMPONENTS,
        temp.path().join("rejected-install"),
        None,
        false,
        Some(bundle),
    )?;
    rejected(execute_install(&tampered), ErrorCode::SignatureFailed);
    assert!(!tampered.install_dir.try_exists()?);
    assert!(!tampered.data_root.try_exists()?);

    assert_extension_provenance(temp.path())?;
    assert!(!media_codec_inventory().restricted_bundled);
    Ok(())
}

#[test]
fn unicode_portable_relocation_keeps_sandbox() -> TestResult {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("portable");
    let destination = temp.path().join("پروفایل تست Numera 2026");
    let plan = build_install_plan(&COMPONENTS, source.clone(), None, true, None)?;
    let installed = execute_install(&plan)?;
    assert!(installed.portable);
    assert_eq!(installed.data_root, source.join("data"));
    let relative = "profiles/p1/Preferences";
    let original = b"portable fixture preferences\r\n";
    fs::create_dir_all(installed.data_root.join("profiles/p1"))?;
    fs::write(installed.data_root.join(relative), original)?;

    let relocated = relocate_portable_install(&source, &destination)?;
    assert!(relocated.portable);
    assert!(relocated.sandbox_enabled);
    assert_eq!(relocated.install_dir, destination);
    assert_eq!(relocated.data_root, destination.join("data"));
    assert_eq!(relocated.files, installed.files);
    assert_eq!(fs::read(relocated.data_root.join(relative))?, original);
    let stored: InstallReceipt =
        serde_json::from_slice(&fs::read(relocated.data_root.join("install-receipt.json"))?)?;
    assert_eq!(stored, relocated);
    Ok(())
}

#[test]
fn readonly_install_uses_writable_data_root() -> TestResult {
    let temp = tempfile::tempdir()?;
    let install = temp.path().join("read-only install");
    let fallback = temp.path().join("fallback user data");
    let explicit = temp.path().join("explicit user data");
    fs::create_dir(&install)?;
    let original = fs::metadata(&install)?.permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&install, readonly)?;
    // The resolver checks the read-only attribute before attempting a write.
    let marked_readonly = fs::metadata(&install).map(|entry| entry.permissions().readonly());
    let resolved = resolve_runtime_data_root(&install, None, &fallback);
    let overridden = resolve_runtime_data_root(&install, Some(&explicit), &fallback);
    fs::set_permissions(&install, original)?;

    assert!(marked_readonly?);
    assert_eq!(resolved?, fallback);
    assert_eq!(overridden?, explicit);
    assert!(!install.join("user-data").try_exists()?);
    for root in [fallback, explicit] {
        for relative in ["profiles/probe", "logs/probe"] {
            let file = root.join(relative);
            fs::write(&file, b"writable fixture")?;
            assert_eq!(fs::read(file)?, b"writable fixture");
        }
    }
    Ok(())
}

fn write_profile(root: &Path) -> TestResult {
    fs::create_dir_all(root.join("profiles/user-1/Default"))?;
    for (file, bytes) in PROFILE_FILES {
        fs::write(root.join(file), bytes)?;
    }
    Ok(())
}

fn assert_profile(root: &Path) -> TestResult {
    for (file, bytes) in PROFILE_FILES {
        assert_eq!(fs::read(root.join(file))?, bytes, "Profile file: {file}");
    }
    Ok(())
}

#[test]
fn repair_preserves_profiles() -> TestResult {
    let temp = tempfile::tempdir()?;
    let plan = build_install_plan(&COMPONENTS, temp.path().join("install"), None, false, None)?;
    let receipt = execute_install(&plan)?;
    write_profile(&receipt.data_root)?;
    let missing = "bin/numera-core.component";
    let corrupt = "bin/engine-chromium.component";
    let original_core = fs::read(receipt.install_dir.join(missing))?;
    let original_engine = fs::read(receipt.install_dir.join(corrupt))?;
    fs::remove_file(receipt.install_dir.join(missing))?;
    fs::write(receipt.install_dir.join(corrupt), b"corrupted component")?;

    let repaired = repair_install(&receipt.install_dir, &receipt.data_root, None)?;
    assert_eq!(repaired.restored_files, [corrupt, missing]);
    assert!(repaired.preserved_profile_files >= 2);
    assert_eq!(fs::read(receipt.install_dir.join(missing))?, original_core);
    assert_eq!(
        fs::read(receipt.install_dir.join(corrupt))?,
        original_engine
    );
    assert_profile(&receipt.data_root)?;
    Ok(())
}

#[test]
fn uninstall_preserves_data_unless_selected() -> TestResult {
    let temp = tempfile::tempdir()?;
    let install = temp.path().join("portable-install");
    let cli_plan = build_install_plan(&COMPONENTS, install.clone(), None, true, None)?;
    let receipt = execute_install(&cli_plan)?;
    let data = receipt.data_root;
    assert_eq!(data, install.join("data"));
    write_profile(&data)?;

    let overlap = UninstallPlan {
        install_dir: Some(install.clone()),
        data_root: Some(data.clone()),
        ..UninstallPlan::default()
    };
    rejected(
        execute_uninstall_plan(&overlap),
        ErrorCode::InvalidConfiguration,
    );
    assert_profile(&data)?;
    assert!(install.join("bin/numera-core.component").is_file());

    let preserved = uninstall_install(&install, &data, false)?;
    assert!(preserved.data_preserved);
    assert!(!preserved.data_purged);
    assert!(!preserved.removed_install_dir);
    assert!(!install.join("bin/numera-core.component").try_exists()?);
    assert_profile(&data)?;
    execute_install(&cli_plan)?;
    let purged = uninstall_install(&install, &data, true)?;
    assert!(purged.data_purged);
    assert!(!purged.data_preserved);
    assert!(purged.removed_install_dir);
    assert!(!data.try_exists()?);

    let native_install = temp.path().join("native-install");
    let native_data = temp.path().join("native-data");
    fs::create_dir(&native_install)?;
    fs::write(
        native_install.join("component.marker"),
        b"fixture component",
    )?;
    write_profile(&native_data)?;
    let guid = "d9428888-122b-4e1c-9017-befc100e2222";
    let product_code = "{D9428888-122B-4E1C-9017-BEFC100E2222}";
    assert_eq!(validate_product_code(guid)?, product_code);
    assert_eq!(validate_product_code(product_code)?, product_code);
    let mut native_plan = UninstallPlan {
        product_code: Some(guid.to_owned()),
        install_dir: Some(native_install.clone()),
        data_root: Some(native_data.clone()),
        ..UninstallPlan::default()
    };
    let command = build_msiexec_command(&native_plan)?.ok_or("Missing MSI command")?;
    assert_eq!(command.program, "msiexec.exe");
    assert_eq!(command.args, ["/x", product_code, "/qb"]);
    let preserved = execute_uninstall_plan(&native_plan)?;
    assert_eq!(preserved.msi_command, Some(command));
    assert!(preserved.removed_install_dir);
    assert!(preserved.data_preserved);
    assert!(!preserved.data_purged);
    assert!(!native_install.try_exists()?);
    assert_profile(&native_data)?;

    native_plan.purge_data = true;
    let purged = execute_uninstall_plan(&native_plan)?;
    assert!(purged.data_purged);
    assert!(!purged.data_preserved);
    assert!(!native_data.try_exists()?);
    native_plan.product_code = Some(format!("{product_code} /quiet"));
    rejected(
        validate_product_code("not-a-guid"),
        ErrorCode::InvalidConfiguration,
    );
    rejected(
        build_msiexec_command(&native_plan),
        ErrorCode::InvalidConfiguration,
    );
    Ok(())
}
