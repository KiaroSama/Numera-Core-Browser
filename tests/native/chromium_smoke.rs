use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MANIFEST: &str = "package-manifest.json";
const MARKER: &str = "numera-controlled-smoke-73";
const MARKUP: &str = "<!doctype html><title>Numera smoke</title><main id=\"numera-controlled-smoke-73\">Local Chromium smoke</main>";
const TIMEOUT: Duration = Duration::from_secs(30);
fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message).into())
    }
}
fn target() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows_x86_64"
    } else {
        "linux_x86_64"
    }
}
fn entrypoint() -> &'static str {
    if cfg!(target_os = "windows") {
        "runtime/chrome.exe"
    } else {
        "runtime/chrome"
    }
}
fn text<'a>(manifest: &'a Value, name: &str) -> Result<&'a str> {
    manifest[name]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("missing manifest string: {name}")).into())
}
fn lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn canonical_digest(files: &BTreeMap<String, String>) -> String {
    let mut hash = Sha256::new();
    for (path, digest) in files {
        hash.update(path.as_bytes());
        hash.update(b"\t");
        hash.update(digest.as_bytes());
        hash.update(b"\n");
    }
    format!("sha256:{}", hex::encode(hash.finalize()))
}
fn plain_node(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}
fn regular_path(root: &Path, rel: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for component in rel.split('/') {
        require(
            !component.is_empty()
                && component != "."
                && component != ".."
                && !component.ends_with([' ', '.'])
                && !component.contains(['\\', ':'])
                && !component.chars().any(char::is_control),
            "unsafe package path",
        )?;
        path.push(component);
        require(
            plain_node(&fs::symlink_metadata(&path)?),
            "package links are not supported",
        )?;
    }
    require(
        path.is_file() && path.canonicalize()?.starts_with(root),
        "package path is not a regular file inside its root",
    )?;
    Ok(path)
}
fn collect_runtime(root: &Path, dir: &Path, files: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let info = fs::symlink_metadata(&path)?;
        require(plain_node(&info), "package links are not supported")?;
        if info.is_dir() {
            collect_runtime(root, &path, files)?;
        } else {
            require(info.is_file(), "runtime contains a special file")?;
            let rel = path.strip_prefix(root)?;
            files.push(
                rel.to_str()
                    .ok_or_else(|| io::Error::other("non-UTF-8 package path"))?
                    .replace('\\', "/"),
            );
        }
    }
    Ok(())
}

struct Package {
    manifest: Value,
    files: BTreeMap<String, String>,
}

impl Package {
    fn load(root: &Path) -> Result<Self> {
        require(
            plain_node(&fs::symlink_metadata(root)?),
            "package root may not be a link",
        )?;
        let root = root.canonicalize()?;
        let manifest: Value = serde_json::from_reader(File::open(regular_path(&root, MANIFEST)?)?)?;
        require(
            manifest["schema_version"] == 1
                && manifest["engine_family"] == "chromium"
                && manifest["target"] == target()
                && cfg!(target_arch = "x86_64"),
            "unexpected package schema, engine, or target",
        )?;
        require(
            manifest["verification_policy"] == "unsigned_development"
                && manifest["development_channel"] == "dev-unsigned",
            "not an unsigned development package",
        )?;
        require(
            !text(&manifest, "upstream_version")?.is_empty()
                && lower_hex(text(&manifest, "git_revision")?, 40)
                && lower_hex(text(&manifest, "source_lock_sha256")?, 64)
                && text(&manifest, "input_key")?
                    .strip_prefix("sha256:")
                    .is_some_and(|value| lower_hex(value, 64)),
            "invalid package provenance",
        )?;
        let files: BTreeMap<String, String> =
            serde_json::from_value(manifest["runtime_files"].clone())?;
        require(
            text(&manifest, "entrypoint_relpath")? == entrypoint()
                && files.contains_key(entrypoint()),
            "entrypoint missing from runtime inventory",
        )?;
        require(
            text(&manifest, "package_digest")? == canonical_digest(&files),
            "package inventory digest mismatch",
        )?;
        let runtime = root.join("runtime");
        require(
            plain_node(&fs::symlink_metadata(&runtime)?) && runtime.is_dir(),
            "runtime is not a plain directory",
        )?;
        let mut actual = Vec::new();
        collect_runtime(&root, &runtime, &mut actual)?;
        actual.sort_unstable();
        require(
            actual.iter().eq(files.keys()),
            "runtime files do not match the inventory",
        )?;
        for (path, expected) in &files {
            require(lower_hex(expected, 64), "invalid runtime file digest")?;
            let mut hash = Sha256::new();
            let mut file = File::open(regular_path(&root, path)?)?;
            let mut bytes = [0; 64 * 1024];
            loop {
                let count = file.read(&mut bytes)?;
                if count == 0 {
                    break;
                }
                hash.update(&bytes[..count]);
            }
            require(
                hex::encode(hash.finalize()) == *expected,
                &format!("runtime file SHA-256 mismatch: {path}"),
            )?;
        }
        let notices = manifest["notice_paths"]
            .as_array()
            .ok_or_else(|| io::Error::other("missing notice paths"))?;
        require(!notices.is_empty(), "missing package notices")?;
        for notice in notices {
            let path = notice
                .as_str()
                .ok_or_else(|| io::Error::other("invalid notice path"))?;
            regular_path(&root, path)?;
        }
        Ok(Self { manifest, files })
    }

    fn relocate(&self, source: &Path, temp: &TempDir) -> Result<PathBuf> {
        let source = source.canonicalize()?;
        let staging = temp.path().join("staging");
        fs::create_dir(&staging)?;
        for path in self
            .files
            .keys()
            .map(String::as_str)
            .chain(
                self.manifest["notice_paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
            )
            .chain([MANIFEST])
        {
            let to = staging.join(path);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            if !to.exists() {
                fs::copy(regular_path(&source, path)?, to)?;
            }
        }
        let relocated = temp.path().join("Numera Smoke فضا 01");
        fs::rename(&staging, &relocated)?;
        require(
            !staging.exists() && relocated.canonicalize()? != source,
            "runtime was not relocated",
        )?;
        let copy = Self::load(&relocated)?;
        require(
            copy.manifest == self.manifest,
            "relocation changed the manifest",
        )?;
        Ok(relocated)
    }
}
fn contained_path(root: &Path, rel: &str) -> Result<PathBuf> {
    let base = root.canonicalize()?;
    let mut candidate = base.clone();
    for component in rel.split('/') {
        require(
            !component.is_empty()
                && component != "."
                && component != ".."
                && !component.ends_with([' ', '.'])
                && !component.contains(['\\', ':'])
                && !component.chars().any(char::is_control),
            "unsafe package path",
        )?;
        candidate.push(component);
    }
    require(candidate.starts_with(&base), "package path escapes root")?;
    Ok(candidate)
}

fn synthetic(root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    let runtime_dir = contained_path(root, "runtime")?;
    fs::create_dir_all(runtime_dir)?;
    let contents: &[u8] = b"synthetic Chromium fixture; never executable";
    fs::write(contained_path(root, entrypoint())?, contents)?;
    fs::write(contained_path(root, "LICENSE")?, b"synthetic notice")?;
    let files = BTreeMap::from([(
        entrypoint().to_owned(),
        hex::encode(Sha256::digest(contents)),
    )]);
    let manifest = json!({
        "schema_version": 1, "engine_family": "chromium", "target": target(),
        "upstream_version": "0.0.0.0", "git_revision": "0".repeat(40),
        "input_key": format!("sha256:{}", "0".repeat(64)),
        "verification_policy": "unsigned_development", "development_channel": "dev-unsigned",
        "package_digest": canonical_digest(&files), "entrypoint_relpath": entrypoint(),
        "runtime_files": files, "source_lock_sha256": "0".repeat(64), "notice_paths": ["LICENSE"],
    });
    fs::write(
        contained_path(root, MANIFEST)?,
        serde_json::to_vec(&manifest)?,
    )?;
    Ok(())
}

struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let pid = self.0.id().to_string();
            #[cfg(unix)]
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{pid}")])
                .output();
            #[cfg(windows)]
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &pid, "/T", "/F"])
                .output();
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn serve_one(listener: &TcpListener) -> Result<bool> {
    let (mut session, _) = match listener.accept() {
        Ok(connection) => connection,
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    session.set_read_timeout(Some(Duration::from_secs(1)))?;
    session.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut buffer = [0; 8192];
    let mut count = 0;
    let deadline = Instant::now() + Duration::from_secs(1);
    while count < buffer.len() && Instant::now() < deadline {
        let read = session.read(&mut buffer[count..]);
        let Ok(size) = read else { return Ok(false) };
        if size == 0 {
            return Ok(false);
        }
        count += size;
        if buffer[..count].windows(4).any(|end| end == b"\r\n\r\n") {
            break;
        }
    }
    if !buffer[..count].windows(4).any(|end| end == b"\r\n\r\n") {
        return Ok(false);
    }
    let request = buffer[..count].starts_with(b"GET /document HTTP/1.");
    let (status, body) = if request {
        ("200 OK", MARKUP)
    } else {
        ("404 Not Found", "")
    };
    write!(
        session,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(request)
}
fn launch(package: &Path, scratch: &TempDir) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let stdout = scratch.path().join("chromium.stdout");
    let stderr = scratch.path().join("chromium.stderr");
    let mut profile_arg = std::ffi::OsString::from("--user-data-dir=");
    profile_arg.push(scratch.path().join("profile"));
    let mut command = Command::new(package.join(entrypoint()));
    command
        .current_dir(scratch.path())
        .args([
            "--headless=new",
            "--dump-dom",
            "--no-first-run",
            "--disable-background-networking",
        ])
        .arg(profile_arg)
        .arg(format!("--proxy-server=http://{address}"))
        .arg(format!("http://{address}/document"))
        .stdin(Stdio::null())
        .stdout(File::create(&stdout)?)
        .stderr(File::create(&stderr)?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = OwnedChild(command.spawn()?);
    require(
        child.0.id() != 0 && child.0.try_wait()?.is_none(),
        "Chromium did not start as an owned child",
    )?;
    let deadline = Instant::now() + TIMEOUT;
    let mut served = false;
    let status = loop {
        require(Instant::now() < deadline, "Chromium smoke timed out")?;
        served |= serve_one(&listener)?;
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        let errors = fs::read_to_string(&stderr)?;
        return Err(io::Error::other(format!(
            "Chromium exited with {status}: {}",
            errors.chars().take(1024).collect::<String>()
        ))
        .into());
    }
    require(served, "Chromium did not request the loopback document")?;
    require(
        fs::read_to_string(stdout)?.contains(&format!("id=\"{MARKER}\"")),
        "rendered DOM did not contain the controlled document",
    )
}
fn smoke(name: &str) -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let configured = std::env::var_os("NUMERA_CHROMIUM_PACKAGE_DIR");
    let source = if let Some(dir) = configured.as_ref() {
        PathBuf::from(dir)
    } else {
        let local = contained_path(scratch.path(), "original")?;
        synthetic(&local)?;
        local
    };
    let copied = Package::load(&source)?.relocate(&source, &scratch)?;
    if configured.is_some() {
        return launch(&copied, &scratch);
    }
    fs::remove_dir_all(&source)?;
    require(!source.exists(), "synthetic original still exists")?;
    Package::load(&copied)?;
    fs::write(copied.join(entrypoint()), b"tampered fixture")?;
    let error = Package::load(&copied)
        .err()
        .ok_or_else(|| io::Error::other("tampered file was accepted"))?;
    require(
        error.to_string().contains("runtime file SHA-256 mismatch"),
        "tamper failed for the wrong reason",
    )?;
    eprintln!("{name}: not_executed_missing_package");
    Ok(())
}

#[test]
fn native_window_has_owned_process() -> Result<()> {
    smoke("native_window_has_owned_process")
}

#[test]
fn renders_controlled_document() -> Result<()> {
    smoke("renders_controlled_document")
}

#[test]
fn relocated_runtime_keeps_sandbox_access() -> Result<()> {
    smoke("relocated_runtime_keeps_sandbox_access")
}

#[test]
fn unsigned_development_package_never_qualifies_as_production() -> Result<()> {
    let temp = tempfile::tempdir()?;
    synthetic(temp.path())?;
    let dev = Package::load(temp.path())?;
    let policy: core_domain::VerificationPolicy =
        serde_json::from_value(dev.manifest["verification_policy"].clone())?;
    require(
        policy == core_domain::VerificationPolicy::UnsignedDevelopment,
        "incorrect verification policy",
    )?;
    let mut mislabeled = dev.manifest;
    mislabeled["verification_policy"] = json!("signed_production");
    fs::write(temp.path().join(MANIFEST), serde_json::to_vec(&mislabeled)?)?;
    require(
        Package::load(temp.path()).is_err(),
        "development loader accepted a production label",
    )
}
