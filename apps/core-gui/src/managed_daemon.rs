//! Managed local `__daemon` lifecycle owned by the GUI (auto-start on boot, clean reap on exit).

use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use core_client::{CredentialRef, LocalEndpoint, call_blocking};
use core_contracts::{
    EmptyRequest, NCB_NAMESPACE, NCB_SCHEMA_REVISION, NCB_WIRE_MAJOR, OperationPayload,
    RequestEnvelope,
};
use core_domain::RequestId;

use crate::prefs::app_data_dir;

/// Owned local daemon subprocess that terminates cleanly when the GUI exits.
#[derive(Debug)]
pub struct ManagedDaemon {
    child: Child,
    pub endpoint: LocalEndpoint,
    pub token: String,
}

impl Drop for ManagedDaemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Locate the sibling `Numera-Browser-core-cli` binary beside the running GUI executable.
pub fn find_sibling_cli() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let names: &[&str] = if cfg!(windows) {
        &["Numera-Browser-core-cli.exe", "numera-core-cli.exe"]
    } else {
        &["Numera-Browser-core-cli", "numera-core-cli"]
    };
    names
        .iter()
        .map(|name| exe_dir.join(name))
        .find(|path| path.is_file())
}

fn generate_ephemeral_token() -> String {
    let a = uuid::Uuid::new_v4().simple();
    let b = uuid::Uuid::new_v4().simple();
    format!("{a}{b}")
}

fn unique_gui_endpoint() -> LocalEndpoint {
    let pid = std::process::id();
    #[cfg(windows)]
    {
        LocalEndpoint::new(format!(r"\\.\pipe\numera-core-gui-{pid}"))
    }
    #[cfg(not(windows))]
    {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(std::env::temp_dir);
        LocalEndpoint::new(
            dir.join(format!("numera-core-gui-{pid}.sock"))
                .to_string_lossy()
                .into_owned(),
        )
    }
}

fn is_daemon_ready(endpoint: &LocalEndpoint, token: &str) -> bool {
    let Ok(cred) = CredentialRef::new(token.to_owned()) else {
        return false;
    };
    let req = RequestEnvelope {
        namespace: NCB_NAMESPACE.into(),
        wire_major: NCB_WIRE_MAJOR,
        schema_revision: NCB_SCHEMA_REVISION,
        request_id: RequestId::new_v4(),
        deadline_ms: 800,
        operation: OperationPayload::EnginesList(EmptyRequest {}).operation(),
        payload: OperationPayload::EnginesList(EmptyRequest {}),
        extensions: None,
    };
    let ep = endpoint.clone();
    let worker = std::thread::Builder::new().spawn(move || call_blocking(ep, cred, &req).is_ok());
    worker.ok().and_then(|j| j.join().ok()).unwrap_or(false)
}

fn build_daemon_command(
    cli: &std::path::Path,
    db: &std::path::Path,
    endpoint: &LocalEndpoint,
    profiles: &std::path::Path,
    token: &str,
) -> Command {
    let mut cmd = Command::new(cli);
    cmd.arg("__daemon")
        .arg("--db")
        .arg(db)
        .arg("--endpoint")
        .arg(endpoint.as_str())
        .arg("--profile-root")
        .arg(profiles)
        .arg("--auth-token-env")
        .arg("NUMERA_CORE_AUTH_TOKEN")
        .env("NUMERA_CORE_AUTH_TOKEN", token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn is_safe_daemon_dir(base: &Path, child: &Path) -> bool {
    let clean =
        |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir));
    clean(base) && clean(child) && child.starts_with(base)
}

/// Attempt to spawn and connect a local managed `__daemon` without console popups.
pub fn start_managed_daemon() -> Option<ManagedDaemon> {
    let cli = find_sibling_cli()?;
    let data = app_data_dir().join("daemon");
    let profiles = data.join("profiles");
    let db = data.join("daemon.db");
    if !is_safe_daemon_dir(&data, &profiles) {
        return None;
    }
    fs::create_dir_all(&profiles).ok()?;

    let endpoint = unique_gui_endpoint();
    let token = generate_ephemeral_token();
    let mut cmd = build_daemon_command(&cli, &db, &endpoint, &profiles, &token);

    let child = cmd.spawn().ok()?;
    let mut daemon = ManagedDaemon {
        child,
        endpoint,
        token,
    };

    let deadline = Instant::now() + Duration::from_millis(1600);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = daemon.child.try_wait() {
            return None;
        }
        if is_daemon_ready(&daemon.endpoint, &daemon.token) {
            return Some(daemon);
        }
        std::thread::sleep(Duration::from_millis(45));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_token_and_endpoint_are_well_formed() {
        let tok = generate_ephemeral_token();
        assert_eq!(tok.len(), 64);
        assert!(tok.bytes().all(|b| b.is_ascii_hexdigit()));
        let ep = unique_gui_endpoint();
        assert!(!ep.as_str().is_empty());
        let _ = find_sibling_cli();
        assert!(!is_daemon_ready(&ep, "short"));
        assert!(!is_daemon_ready(&ep, &tok));
        let cmd = build_daemon_command(
            std::path::Path::new("/tmp/cli"),
            std::path::Path::new("/tmp/daemon.db"),
            &ep,
            std::path::Path::new("/tmp/profiles"),
            &tok,
        );
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args.first().and_then(|s| s.to_str()), Some("__daemon"));
        assert!(args.iter().any(|s| *s == "--auth-token-env"));
        assert!(is_safe_daemon_dir(
            Path::new("/tmp/numera"),
            Path::new("/tmp/numera/profiles")
        ));
        assert!(!is_safe_daemon_dir(
            Path::new("/tmp/numera"),
            Path::new("/tmp/other")
        ));
        assert!(!is_safe_daemon_dir(
            Path::new("/tmp/numera"),
            Path::new("/tmp/numera/../escape")
        ));
    }
}
