//! Pinned Linux and Windows Chromium toolchain and GCS/CIPD/Dawn Go provisioning.
#![forbid(unsafe_code)]

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::BuildTarget;

/// Extraction or placement format for a pinned Chromium GCS or CIPD artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactFormat {
    /// Gzip-compressed tar archive extracted directly into `dest_relpath`.
    TarGz,
    /// XZ-compressed tar archive extracted directly into `dest_relpath`.
    TarXz,
    /// ZIP archive (CIPD package) extracted directly into `dest_relpath`, skipping `.cipdpkg/`.
    Zip,
    /// Single regular file written directly to `dest_relpath`.
    RawFile,
    /// Chromium `node_modules` archive whose members are validated under `node_modules/`.
    NodeModulesTarGz,
}

/// Pinned Chromium GCS/CIPD artifact verified by byte length and SHA-256 before extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedChromiumArtifact {
    pub label: &'static str,
    pub url: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub dest_relpath: &'static str,
    pub sentinel_relpath: &'static str,
    pub format: ArtifactFormat,
}

const LINUX_ARTIFACTS: &[PinnedChromiumArtifact] = &[
    PinnedChromiumArtifact {
        label: "linux-node",
        url: "https://storage.googleapis.com/chromium-nodejs/744e6926ffdd4a4fb2080ae2b9ce4575490261e7?generation=1767604834866657",
        size_bytes: 53_566_970,
        sha256: "bdea62a6857735d62165ec97242d79a693564c72d551890c4d009d2355abf14c",
        dest_relpath: "third_party/node/linux",
        sentinel_relpath: "third_party/node/linux/node-linux-x64/bin/node",
        format: ArtifactFormat::TarGz,
    },
    PinnedChromiumArtifact {
        label: "linux-llvm-libclang",
        url: "https://storage.googleapis.com/chromium-browser-clang/Linux_x64/rust-libclang-8a9dd7abdf013ec10cfeaaa3685feba18ef1c90c-1-llvmorg-24-init-14453-ge063be79.tar.xz?generation=1792086677820729",
        size_bytes: 23_017_532,
        sha256: "505dfa0b8c6c7abb332437c83e1ba169595e53aa8eef8f0aa1ea7adce4576835",
        dest_relpath: "third_party/llvm-libclang",
        sentinel_relpath: "third_party/llvm-libclang/bindings/python/clang/cindex.py",
        format: ArtifactFormat::TarXz,
    },
    PinnedChromiumArtifact {
        label: "linux-node-modules",
        url: "https://storage.googleapis.com/chromium-nodejs/8b170cc9b6a9725b4082b7b2255ca797bc80ea5f?generation=1792004641957491",
        size_bytes: 11_436_046,
        sha256: "5b5e38c58094ee898b1eceb29df7d3a2a2e6b07add6a05b4c554eef0dfb56465",
        dest_relpath: "third_party/node",
        sentinel_relpath: "third_party/node/node_modules/typescript/package.json",
        format: ArtifactFormat::NodeModulesTarGz,
    },
];

const WINDOWS_ARTIFACTS: &[PinnedChromiumArtifact] = &[
    PinnedChromiumArtifact {
        label: "win-llvm-libclang",
        url: "https://storage.googleapis.com/chromium-browser-clang/Win/rust-libclang-96a18bf5ffa2b24f9cf3d1c731a9eb121c1acad9-4-llvmorg-24-init-17044-gc3223914.tar.xz?generation=1793896108514779",
        size_bytes: 21_908_536,
        sha256: "83e53bfa846e7f810ca7d96d0872ad5535163f9259c464d867de2cd97e8a7672",
        dest_relpath: "third_party/llvm-libclang",
        sentinel_relpath: "third_party/llvm-libclang/bindings/python/clang/cindex.py",
        format: ArtifactFormat::TarXz,
    },
    PinnedChromiumArtifact {
        label: "win-node-exe",
        url: "https://storage.googleapis.com/chromium-nodejs/2f710ced2db2beb7c3debf6097196c35ee5adb74?generation=1767604839180114",
        size_bytes: 89_935_872,
        sha256: "2ffe3acc0458fdde999f50d11809bbe7c9b7ef204dcf17094e325d26ace101d8",
        dest_relpath: "third_party/node/win/node.exe",
        sentinel_relpath: "third_party/node/win/node.exe",
        format: ArtifactFormat::RawFile,
    },
    PinnedChromiumArtifact {
        label: "win-node-modules",
        url: "https://storage.googleapis.com/chromium-nodejs/8b170cc9b6a9725b4082b7b2255ca797bc80ea5f?generation=1792004641957491",
        size_bytes: 11_436_046,
        sha256: "5b5e38c58094ee898b1eceb29df7d3a2a2e6b07add6a05b4c554eef0dfb56465",
        dest_relpath: "third_party/node",
        sentinel_relpath: "third_party/node/node_modules/typescript/package.json",
        format: ArtifactFormat::NodeModulesTarGz,
    },
    PinnedChromiumArtifact {
        label: "win-typescript",
        url: "https://chrome-infra-packages.appspot.com/dl/chromium/third_party/typescript/windows-amd64/+/version:2@7.0.2",
        size_bytes: 10_214_076,
        sha256: "e300d84b417869ffed75a0fe13976d739b1ca4abd0faddf8f5c0b4e4aaa9c92a",
        dest_relpath: "third_party/typescript/windows-amd64/src",
        sentinel_relpath: "third_party/typescript/windows-amd64/src/lib/tsc.exe",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-webview2",
        url: "https://chrome-infra-packages.appspot.com/dl/chromium/third_party/webview2/+/version:2@1.0.3856.49.r1",
        size_bytes: 6_332_688,
        sha256: "c5640cd6c2c3754170c8d83eaf7ab810d7faca1062ee7328bb77d3947de7df21",
        dest_relpath: "third_party/webview2",
        sentinel_relpath: "third_party/webview2/include/WebView2.h",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-wtl",
        url: "https://chrome-infra-packages.appspot.com/dl/chromium/third_party/wtl/+/version:2@10.1.0",
        size_bytes: 282_808,
        sha256: "49fd0e78d8bf1ab8e6c1da36164554b70652894719e286364fa1cf402c6909da",
        dest_relpath: "third_party/wtl",
        sentinel_relpath: "third_party/wtl/include/atlapp.h",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-esbuild",
        url: "https://chrome-infra-packages.appspot.com/dl/infra/3pp/tools/esbuild/windows-amd64/+/version:3@0.28.2.chromium.2",
        size_bytes: 8_967_380,
        sha256: "bd52d92214dfe6297d3e0b0bac94901d8928223e4be8bf2b16833b68fa0ad369",
        dest_relpath: "third_party/devtools-frontend/src/third_party/esbuild",
        sentinel_relpath: "third_party/devtools-frontend/src/third_party/esbuild/esbuild.exe",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-lzma-7z",
        url: "https://chrome-infra-packages.appspot.com/dl/infra/3pp/tools/7z/windows-amd64/+/version:3@26.03",
        size_bytes: 2_154_925,
        sha256: "d375fbd9ef93da86dd9327fe8f9ddeb7904ae9d21ad73aac0561a75cf36597b3",
        dest_relpath: "third_party/lzma_sdk/bin/win64",
        sentinel_relpath: "third_party/lzma_sdk/bin/win64/7za.exe",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-devtools-node-modules",
        url: "https://storage.googleapis.com/chromium-nodejs/devtools-frontend/c67f72622077f8d20a0d641e63f95772120577b846ace3e3d434db9f13188350?generation=1792758257766269",
        size_bytes: 25_471_299,
        sha256: "c67f72622077f8d20a0d641e63f95772120577b846ace3e3d434db9f13188350",
        dest_relpath: "third_party/devtools-frontend/src",
        sentinel_relpath: "third_party/devtools-frontend/src/node_modules/typescript/package.json",
        format: ArtifactFormat::NodeModulesTarGz,
    },
    PinnedChromiumArtifact {
        label: "win-lzma-7z-host",
        url: "https://chrome-infra-packages.appspot.com/dl/infra/3pp/tools/7z/windows-amd64/+/version:3@26.03",
        size_bytes: 2_154_925,
        sha256: "d375fbd9ef93da86dd9327fe8f9ddeb7904ae9d21ad73aac0561a75cf36597b3",
        dest_relpath: "third_party/lzma_sdk/bin/host_platform",
        sentinel_relpath: "third_party/lzma_sdk/bin/host_platform/7za.exe",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-rc-exe",
        url: "https://storage.googleapis.com/chromium-browser-clang/rc/dea7da0d9bfcb8dad6cf53ca608dddac3459faaa",
        size_bytes: 603_648,
        sha256: "903769d98df8a005c79d52d7089fe34f23c0b7ada4cd0c42b6063526a5593e6a",
        dest_relpath: "build/toolchain/win/rc/win/rc.exe",
        sentinel_relpath: "build/toolchain/win/rc/win/rc.exe",
        format: ArtifactFormat::RawFile,
    },
    PinnedChromiumArtifact {
        label: "win-dawn-agility-sdk",
        url: "https://chrome-infra-packages.appspot.com/dl/chromium/third_party/agility-sdk/+/version:2@1.722.0-preview",
        size_bytes: 37_642_219,
        sha256: "a4b8817f171b41011b1eb8be9ff0753b311d72efc5fd5c35c0f65ba332a7f55a",
        dest_relpath: "third_party/dawn/third_party/agility-sdk/src",
        sentinel_relpath: "third_party/dawn/third_party/agility-sdk/src/Microsoft.Direct3D.D3D12.nuspec",
        format: ArtifactFormat::Zip,
    },
    PinnedChromiumArtifact {
        label: "win-clang-format",
        url: "https://storage.googleapis.com/chromium-clang-format/fb0bcaf406ad6f0bd6b4a6347d2abe78a94fb13e?generation=1779297371701340",
        size_bytes: 3_799_552,
        sha256: "ee7a1f89733de23daf8ee035f8aebafa52410c9f4dd1f05ee12a95ce517a0953",
        dest_relpath: "buildtools/win-format/clang-format.exe",
        sentinel_relpath: "buildtools/win-format/clang-format.exe",
        format: ArtifactFormat::RawFile,
    },
    PinnedChromiumArtifact {
        label: "win-cpython3",
        url: "https://chrome-infra-packages.appspot.com/dl/infra/3pp/tools/cpython3/windows-amd64/+/version:3@3.11.9.chromium.38",
        size_bytes: 19_926_225,
        sha256: "8c83d1aa0e044fe2023bf5e43aec12696f266f07d88962790836fc42eeeadb89",
        dest_relpath: "third_party/cpython3/host",
        sentinel_relpath: "third_party/cpython3/host/bin/python3.exe",
        format: ArtifactFormat::Zip,
    },
];

/// Pinned Chromium `checkout_win` Git repository omitted from Linux-generated `-lite.tar.xz`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedGitRepo {
    pub label: &'static str,
    pub url: &'static str,
    pub revision: &'static str,
    pub dest_relpath: &'static str,
    pub sentinel_relpath: &'static str,
}

const WINDOWS_GIT_REPOS: &[PinnedGitRepo] = &[
    PinnedGitRepo {
        label: "win-gperf",
        url: "https://chromium.googlesource.com/chromium/deps/gperf.git",
        revision: "e9eeea862a18e77b945d98eff7e1bf065d3daf8e",
        dest_relpath: "third_party/gperf",
        sentinel_relpath: "third_party/gperf/bin/gperf.exe",
    },
    PinnedGitRepo {
        label: "win-perl",
        url: "https://chromium.googlesource.com/chromium/deps/perl.git",
        revision: "a2bd4470d3485e6eda532eee416a71d16db2d7ba",
        dest_relpath: "third_party/perl",
        sentinel_relpath: "third_party/perl/perl/bin/perl.exe",
    },
    PinnedGitRepo {
        label: "win-microsoft-dxheaders",
        url: "https://chromium.googlesource.com/external/github.com/microsoft/DirectX-Headers.git",
        revision: "07b94cba474be6cdfd934febdbd0b21ca0524187",
        dest_relpath: "third_party/microsoft_dxheaders/src",
        sentinel_relpath: "third_party/microsoft_dxheaders/src/include/directx/d3d12.h",
    },
    PinnedGitRepo {
        label: "win-microsoft-multimedia-redirection",
        url: "https://chromium.googlesource.com/external/github.com/microsoft/multimedia-redirection.git",
        revision: "8b1d8893d126547309f1bab8d8232418aa7c7109",
        dest_relpath: "third_party/microsoft_multimedia_redirection/src",
        sentinel_relpath: "third_party/microsoft_multimedia_redirection/src/README.md",
    },
    PinnedGitRepo {
        label: "win-microsoft-webauthn",
        url: "https://chromium.googlesource.com/external/github.com/microsoft/webauthn.git",
        revision: "ef82c157125a0490e05f6ea82a7adb1b8e1bad08",
        dest_relpath: "third_party/microsoft_webauthn/src",
        sentinel_relpath: "third_party/microsoft_webauthn/src/pluginauthenticator.h",
    },
];

/// Return pinned Git sub-repositories required for the target when omitted from `-lite.tar.xz`.
pub fn pinned_git_repos(target: BuildTarget) -> &'static [PinnedGitRepo] {
    match target {
        BuildTarget::LinuxX8664 => &[],
        BuildTarget::WindowsX8664 => WINDOWS_GIT_REPOS,
    }
}

/// Return the pinned GCS/CIPD dependency list for the given Chromium build target.
pub fn pinned_artifacts(target: BuildTarget) -> &'static [PinnedChromiumArtifact] {
    match target {
        BuildTarget::LinuxX8664 => LINUX_ARTIFACTS,
        BuildTarget::WindowsX8664 => WINDOWS_ARTIFACTS,
    }
}

/// Strip Windows verbatim (`\\?\` / `\\?\UNC\`) prefixes so tools invoked via `cmd.exe` or GN work.
fn strip_windows_verbatim(path: PathBuf) -> OsString {
    if let Some(s) = path.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return OsString::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return OsString::from(rest);
        }
    }
    path.into_os_string()
}

fn validate_tool_override(
    env_name: &str,
    allowed_names: &[&str],
    default: &str,
) -> Result<OsString, String> {
    let Some(raw) = std::env::var_os(env_name).filter(|v| !v.is_empty()) else {
        return Ok(OsString::from(default));
    };
    let path = Path::new(&raw);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("{env_name} must be an absolute path without '..'."));
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| format!("{env_name} must name an allowlisted executable."))?;
    if !allowed_names.contains(&name.as_str()) {
        return Err(format!("{env_name} filename '{name}' is not allowlisted."));
    }
    let meta =
        fs::symlink_metadata(path).map_err(|err| format!("Cannot inspect {env_name}: {err}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(format!(
            "{env_name} must point to a regular non-symlink file."
        ));
    }
    let canonical = path
        .canonicalize()
        .map_err(|err| format!("Cannot canonicalize {env_name}: {err}"))?;
    Ok(strip_windows_verbatim(canonical))
}

/// Resolve the `gn` executable path from `NUMERA_CHROMIUM_GN` or platform default.
pub fn resolve_gn_program() -> Result<OsString, String> {
    validate_tool_override("NUMERA_CHROMIUM_GN", &["gn", "gn.exe"], "gn")
}

/// Resolve the `ninja` executable path from `NUMERA_CHROMIUM_NINJA` or platform default.
pub fn resolve_ninja_program(target: BuildTarget) -> Result<OsString, String> {
    let default = match target {
        BuildTarget::LinuxX8664 => "/usr/bin/ninja",
        BuildTarget::WindowsX8664 => "ninja",
    };
    validate_tool_override("NUMERA_CHROMIUM_NINJA", &["ninja", "ninja.exe"], default)
}

/// Resolve the host Python 3 executable from `NUMERA_CHROMIUM_PYTHON` or platform default.
pub fn resolve_python_program(target: BuildTarget) -> Result<OsString, String> {
    let default = match target {
        BuildTarget::LinuxX8664 => "/usr/bin/python3",
        BuildTarget::WindowsX8664 => "python",
    };
    validate_tool_override(
        "NUMERA_CHROMIUM_PYTHON",
        &["python", "python3", "python.exe", "python3.exe"],
        default,
    )
}

/// Provision Chromium compiler, Rust toolchain, pinned GCS/CIPD dependencies, and Dawn Go.
pub fn provision_chromium_toolchain(target: BuildTarget, extract_dir: &Path) -> Result<(), String> {
    let python = resolve_python_program(target)?;
    let scripts: &[(&str, &[&str])] = match target {
        BuildTarget::LinuxX8664 => &[
            ("tools/clang/scripts/update.py", &[]),
            ("tools/rust/update_rust.py", &[]),
            (
                "build/linux/sysroot_scripts/install-sysroot.py",
                &["--arch=amd64"],
            ),
        ],
        BuildTarget::WindowsX8664 => &[
            ("tools/clang/scripts/update.py", &[]),
            ("tools/rust/update_rust.py", &[]),
        ],
    };
    for (script, args) in scripts {
        if !extract_dir.join(script).is_file() {
            return Err(format!("Chromium is missing bootstrap script {script}"));
        }
        eprintln!("Provisioning Chromium toolchain: {script}");
        let status = Command::new(&python)
            .arg(script)
            .args(*args)
            .current_dir(extract_dir)
            .status()
            .map_err(|err| format!("failed to start {script}: {err}"))?;
        if !status.success() {
            return Err(format!("{script} failed with status {status}"));
        }
    }

    for artifact in pinned_artifacts(target) {
        provision_artifact(&python, extract_dir, artifact)?;
    }
    for repo in pinned_git_repos(target) {
        provision_git_repo(extract_dir, repo)?;
    }

    if target == BuildTarget::LinuxX8664 {
        link_linux_cpython(extract_dir)?;
    }
    wire_dawn_go(target, extract_dir)?;
    Ok(())
}

fn provision_git_repo(extract_dir: &Path, repo: &PinnedGitRepo) -> Result<(), String> {
    let sentinel = extract_dir.join(repo.sentinel_relpath);
    if sentinel.is_file() {
        return Ok(());
    }
    let dest = extract_dir.join(repo.dest_relpath);
    fs::create_dir_all(&dest)
        .map_err(|err| format!("failed to create {}: {err}", dest.display()))?;
    eprintln!("Provisioning pinned Chromium git dep: {}", repo.label);
    let init = Command::new("git")
        .args(["init", "--quiet"])
        .arg(&dest)
        .status()
        .map_err(|err| format!("failed to init {}: {err}", repo.label))?;
    if !init.success() {
        return Err(format!("git init failed for {} ({init})", repo.label));
    }
    let fetch = Command::new("git")
        .arg("-C")
        .arg(&dest)
        .args(["fetch", "--depth=1", "--no-tags", repo.url, repo.revision])
        .status()
        .map_err(|err| format!("failed to fetch {}: {err}", repo.label))?;
    if !fetch.success() {
        return Err(format!("git fetch failed for {} ({fetch})", repo.label));
    }
    let checkout = Command::new("git")
        .arg("-C")
        .arg(&dest)
        .args(["checkout", "--quiet", "--force", "--detach", "FETCH_HEAD"])
        .status()
        .map_err(|err| format!("failed to checkout {}: {err}", repo.label))?;
    if !checkout.success() {
        return Err(format!(
            "git checkout failed for {} ({checkout})",
            repo.label
        ));
    }
    let head = Command::new("git")
        .arg("-C")
        .arg(&dest)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|err| format!("failed to verify HEAD for {}: {err}", repo.label))?;
    let actual_rev = String::from_utf8_lossy(&head.stdout).trim().to_owned();
    if !head.status.success() || actual_rev != repo.revision {
        return Err(format!(
            "Chromium {} checkout revision mismatch: expected {}, got {actual_rev}",
            repo.label, repo.revision
        ));
    }
    if !sentinel.is_file() {
        return Err(format!(
            "Chromium {} checkout did not produce {}",
            repo.label,
            sentinel.display()
        ));
    }
    Ok(())
}

fn provision_artifact(
    python: &OsString,
    extract_dir: &Path,
    artifact: &PinnedChromiumArtifact,
) -> Result<(), String> {
    let sentinel = extract_dir.join(artifact.sentinel_relpath);
    if sentinel.is_file() {
        return Ok(());
    }
    let dest = extract_dir.join(artifact.dest_relpath);
    match artifact.format {
        ArtifactFormat::RawFile => {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
            }
        }
        ArtifactFormat::TarGz
        | ArtifactFormat::TarXz
        | ArtifactFormat::Zip
        | ArtifactFormat::NodeModulesTarGz => {
            fs::create_dir_all(&dest)
                .map_err(|err| format!("failed to create {}: {err}", dest.display()))?;
        }
    }
    let format_tag = match artifact.format {
        ArtifactFormat::TarGz => "tar.gz",
        ArtifactFormat::TarXz => "tar.xz",
        ArtifactFormat::Zip => "zip",
        ArtifactFormat::RawFile => "raw",
        ArtifactFormat::NodeModulesTarGz => "node_modules",
    };
    eprintln!(
        "Provisioning pinned Chromium dependency: {}",
        artifact.label
    );
    let script = concat!(
        "import hashlib, io, os, pathlib, tarfile, urllib.request, zipfile\n",
        "url = os.environ['NUMERA_ART_URL']\n",
        "expected_size = int(os.environ['NUMERA_ART_SIZE'])\n",
        "expected_sha = os.environ['NUMERA_ART_SHA']\n",
        "dest = pathlib.Path(os.environ['NUMERA_ART_DEST'])\n",
        "fmt = os.environ['NUMERA_ART_FMT']\n",
        "with urllib.request.urlopen(url, timeout=240) as response:\n",
        "    data = response.read(expected_size + 1)\n",
        "if len(data) != expected_size or hashlib.sha256(data).hexdigest() != expected_sha:\n",
        "    raise SystemExit(f'Pinned Chromium artifact verification failed: len={len(data)}')\n",
        "if fmt == 'raw':\n",
        "    dest.write_bytes(data)\n",
        "elif fmt == 'tar.gz':\n",
        "    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:\n",
        "        archive.extractall(path=dest, filter='data')\n",
        "elif fmt == 'tar.xz':\n",
        "    with tarfile.open(fileobj=io.BytesIO(data), mode='r:xz') as archive:\n",
        "        archive.extractall(path=dest, filter='data')\n",
        "elif fmt == 'zip':\n",
        "    root = dest.resolve()\n",
        "    with zipfile.ZipFile(io.BytesIO(data)) as archive:\n",
        "        for info in archive.infolist():\n",
        "            name = info.filename.replace('\\\\', '/')\n",
        "            if not name or name.startswith('.cipdpkg/') or name.endswith('/'):\n",
        "                continue\n",
        "            rel = pathlib.PurePosixPath(name)\n",
        "            if rel.is_absolute() or '..' in rel.parts:\n",
        "                raise SystemExit(f'Unsafe ZIP entry: {name}')\n",
        "            out = (root / pathlib.Path(*rel.parts)).resolve()\n",
        "            if root not in out.parents:\n",
        "                raise SystemExit(f'Escaping ZIP entry: {name}')\n",
        "            out.parent.mkdir(parents=True, exist_ok=True)\n",
        "            out.write_bytes(archive.read(info))\n",
        "elif fmt == 'node_modules':\n",
        "    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:\n",
        "        names = [m.name.lstrip('./') for m in archive.getmembers() if m.name]\n",
        "        target = dest if any(n == 'node_modules' or n.startswith('node_modules/') for n in names) else dest / 'node_modules'\n",
        "        target.mkdir(parents=True, exist_ok=True)\n",
        "        members = [m for m in archive.getmembers() if not (os.name == 'nt' and (m.issym() or m.islnk()))]\n",
        "        archive.extractall(path=target, members=members, filter='data')\n",
        "else:\n",
        "    raise SystemExit(f'Unknown format: {fmt}')\n",
    );
    let status = Command::new(python)
        .args(["-I", "-c", script])
        .env("NUMERA_ART_URL", artifact.url)
        .env("NUMERA_ART_SIZE", artifact.size_bytes.to_string())
        .env("NUMERA_ART_SHA", artifact.sha256)
        .env("NUMERA_ART_DEST", &dest)
        .env("NUMERA_ART_FMT", format_tag)
        .status()
        .map_err(|err| format!("failed to start {} setup: {err}", artifact.label))?;
    if !status.success() || !sentinel.is_file() {
        return Err(format!(
            "Chromium {} setup did not produce {} ({status})",
            artifact.label,
            sentinel.display()
        ));
    }
    Ok(())
}

fn link_linux_cpython(extract_dir: &Path) -> Result<(), String> {
    let cpython_bin = extract_dir.join("third_party/cpython3/host/bin");
    fs::create_dir_all(&cpython_bin)
        .map_err(|err| format!("failed to create Chromium cpython3 directory: {err}"))?;
    let cpython_link = cpython_bin.join("python3");
    if !cpython_link.exists() {
        let link_status = Command::new("ln")
            .args(["-sf", "/usr/bin/python3"])
            .arg(&cpython_link)
            .status()
            .map_err(|err| format!("failed to symlink cpython3 host python3: {err}"))?;
        if !link_status.success() {
            return Err(format!(
                "failed to symlink cpython3 host python3: status {link_status}"
            ));
        }
    }
    Ok(())
}

fn wire_dawn_go(target: BuildTarget, extract_dir: &Path) -> Result<(), String> {
    let Some(dawn_go) = std::env::var_os("NUMERA_CHROMIUM_DAWN_GO") else {
        return Ok(());
    };
    let dawn_golang = extract_dir.join("third_party/dawn/tools/golang");
    fs::create_dir_all(&dawn_golang)
        .map_err(|err| format!("failed to create Chromium Dawn golang directory: {err}"))?;
    match target {
        BuildTarget::LinuxX8664 => {
            let dawn_link = dawn_golang.join("linux-amd64");
            let status = Command::new("ln")
                .arg("-sfn")
                .arg(&dawn_go)
                .arg(&dawn_link)
                .status()
                .map_err(|err| format!("failed to symlink Dawn Go toolchain: {err}"))?;
            if !status.success() {
                return Err(format!(
                    "failed to symlink Dawn Go toolchain: status {status}"
                ));
            }
        }
        BuildTarget::WindowsX8664 => {
            let dawn_dest = dawn_golang.join("windows-amd64");
            if dawn_dest.join("bin").join("go.exe").is_file() {
                return Ok(());
            }
            if dawn_dest.exists() {
                fs::remove_dir_all(&dawn_dest).map_err(|err| {
                    format!(
                        "failed to clear stale Dawn Go directory {}: {err}",
                        dawn_dest.display()
                    )
                })?;
            }
            let src = PathBuf::from(&dawn_go);
            copy_dir_recursive(&src, &dawn_dest)?;
            if !dawn_dest.join("bin").join("go.exe").is_file() {
                return Err(format!(
                    "Windows Dawn Go setup did not produce {}",
                    dawn_dest.join("bin").join("go.exe").display()
                ));
            }
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|err| format!("failed to create {}: {err}", dst.display()))?;
    let entries =
        fs::read_dir(src).map_err(|err| format!("failed to list {}: {err}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read {}: {err}", src.display()))?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        let meta = fs::metadata(&path)
            .map_err(|err| format!("failed to stat {}: {err}", path.display()))?;
        if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if meta.is_file() {
            fs::copy(&path, &target).map_err(|err| {
                format!(
                    "failed to copy {} -> {}: {err}",
                    path.display(),
                    target.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn is_safe_relpath(path: &str) -> bool {
        !path.is_empty()
            && !path.starts_with('/')
            && !path.contains('\\')
            && path.split('/').all(|seg| !matches!(seg, "" | "." | ".."))
    }

    #[test]
    fn pinned_artifacts_have_valid_https_urls_digests_and_paths() {
        assert_eq!(pinned_artifacts(BuildTarget::LinuxX8664).len(), 3);
        assert_eq!(pinned_artifacts(BuildTarget::WindowsX8664).len(), 14);
        assert_eq!(pinned_git_repos(BuildTarget::LinuxX8664).len(), 0);
        assert_eq!(pinned_git_repos(BuildTarget::WindowsX8664).len(), 5);
        for target in [BuildTarget::LinuxX8664, BuildTarget::WindowsX8664] {
            let mut labels = BTreeSet::new();
            for art in pinned_artifacts(target) {
                assert!(labels.insert(art.label), "duplicate label {}", art.label);
                assert!(
                    art.url.starts_with("https://storage.googleapis.com/")
                        || art
                            .url
                            .starts_with("https://chrome-infra-packages.appspot.com/dl/"),
                    "unexpected URL for {}",
                    art.label
                );
                assert!(art.size_bytes > 0, "zero size for {}", art.label);
                assert_eq!(art.sha256.len(), 64, "bad sha256 length for {}", art.label);
                assert!(
                    art.sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
                    "non-hex sha256 for {}",
                    art.label
                );
                assert!(is_safe_relpath(art.dest_relpath));
                assert!(is_safe_relpath(art.sentinel_relpath));
            }
            for repo in pinned_git_repos(target) {
                assert!(labels.insert(repo.label), "duplicate label {}", repo.label);
                assert!(
                    repo.url.starts_with("https://chromium.googlesource.com/"),
                    "unexpected git URL for {}",
                    repo.label
                );
                assert_eq!(repo.revision.len(), 40);
                assert!(
                    repo.revision
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                );
                assert!(is_safe_relpath(repo.dest_relpath));
                assert!(is_safe_relpath(repo.sentinel_relpath));
            }
        }
    }

    #[test]
    fn copy_dir_recursive_materializes_nested_tree() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("src-go");
        let dst = tmp.path().join("dst-go");
        fs::create_dir_all(src.join("bin"))?;
        fs::write(src.join("bin/go.exe"), b"mock-go")?;
        copy_dir_recursive(&src, &dst)?;
        assert_eq!(fs::read(dst.join("bin/go.exe"))?, b"mock-go");
        Ok(())
    }

    #[test]
    fn strip_windows_verbatim_normalizes_drive_unc_and_plain_paths() {
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\C:\Python315\python.exe")),
            OsString::from(r"C:\Python315\python.exe")
        );
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\UNC\server\share\python.exe")),
            OsString::from(r"\\server\share\python.exe")
        );
        assert_eq!(
            strip_windows_verbatim(PathBuf::from("/usr/bin/python3")),
            OsString::from("/usr/bin/python3")
        );
    }
}
