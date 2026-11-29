//! Bind a worker to one profile lease and reap only its owned child.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use core_contracts::CoreError;
use core_domain::ErrorCode;
use core_profiles::{
    ProfileLockRecord, acquire_profile_lock, read_profile_lock, release_profile_lock,
    update_profile_lock,
};
use engine_chromium::{ChromiumLaunchSpec, ChromiumLauncher, WorkerRuntime};
use engine_firefox::{FirefoxLaunchSpec, launch::build_firefox_command};

use crate::bootstrap::ActiveRelay;

use crate::worker_protocol::{WorkerReady, nonce_matches};

#[derive(Debug)]
pub struct ProfileLease {
    profile_dir: PathBuf,
    record: ProfileLockRecord,
}

impl ProfileLease {
    pub fn bind(profile_dir: &Path, ready: &WorkerReady) -> Result<Self, String> {
        let record = ProfileLockRecord {
            pid: ready.pid,
            session_id: ready.session_id.clone(),
            launch_id: ready.launch_id.clone(),
            lease_nonce: ready.nonce.clone(),
            control_endpoint: ready.endpoint.clone(),
        };
        match read_profile_lock(profile_dir).map_err(profile_error)? {
            None => {
                acquire_profile_lock(profile_dir, &record).map_err(profile_error)?;
            }
            Some(existing)
                if nonce_matches(&existing.lease_nonce, &record.lease_nonce)
                    && existing.session_id == record.session_id
                    && existing.launch_id == record.launch_id
                    && existing.pid == 0
                    && existing.control_endpoint.is_empty() =>
            {
                update_profile_lock(profile_dir, &ready.nonce, &record).map_err(profile_error)?;
            }
            Some(_) => return Err("Profile already has a different or active worker lease.".into()),
        }
        Ok(Self {
            profile_dir: profile_dir.to_path_buf(),
            record,
        })
    }

    /// Release only after the caller verifies the child has exited.
    pub fn release(&self) -> Result<(), String> {
        let existing = read_profile_lock(&self.profile_dir).map_err(profile_error)?;
        if !existing.is_some_and(|existing| {
            existing.pid == self.record.pid
                && existing.session_id == self.record.session_id
                && existing.launch_id == self.record.launch_id
                && existing.control_endpoint == self.record.control_endpoint
                && nonce_matches(&existing.lease_nonce, &self.record.lease_nonce)
        }) {
            return Err("Profile lease changed before release; recovery is required.".into());
        }
        release_profile_lock(&self.profile_dir, &self.record.lease_nonce).map_err(profile_error)
    }
}

fn profile_error(error: CoreError) -> String {
    match error.code {
        ErrorCode::OwnershipConflict => "Profile writer lease is already held or changed.".into(),
        _ => "Could not access the profile writer lease.".into(),
    }
}

#[derive(Debug)]
pub enum EngineChild {
    Chromium {
        child: Child,
        _relay: Option<ActiveRelay>,
    },
    Firefox {
        child: Child,
        _relay: Option<ActiveRelay>,
    },
    ControlledTest {
        active: bool,
        _relay: Option<ActiveRelay>,
    },
}

impl EngineChild {
    pub fn spawn(spec: &ChromiumLaunchSpec) -> Result<Self, String> {
        if matches!(spec.runtime, WorkerRuntime::ControlledTestWorker) {
            Ok(Self::spawn_test_with_relay(None))
        } else {
            Self::spawn_chromium(spec, None)
        }
    }

    pub fn spawn_chromium(
        spec: &ChromiumLaunchSpec,
        relay: Option<ActiveRelay>,
    ) -> Result<Self, String> {
        let command = ChromiumLauncher::build_command(spec).map_err(|error| error.message)?;
        let child = spawn_browser(command, "Chromium")?;
        Ok(Self::Chromium {
            child,
            _relay: relay,
        })
    }

    pub fn spawn_firefox(
        spec: &FirefoxLaunchSpec,
        relay: Option<ActiveRelay>,
    ) -> Result<Self, String> {
        let command = build_firefox_command(spec).map_err(|error| error.message)?;
        let child = spawn_browser(command, "Firefox")?;
        Ok(Self::Firefox {
            child,
            _relay: relay,
        })
    }

    pub fn spawn_test_with_relay(relay: Option<ActiveRelay>) -> Self {
        Self::ControlledTest {
            active: true,
            _relay: relay,
        }
    }

    pub fn is_alive(&mut self) -> Result<bool, String> {
        match self {
            Self::Chromium { child, _relay } | Self::Firefox { child, _relay } => {
                let alive = child.try_wait().map_err(process_error)?.is_none();
                if !alive {
                    drop(_relay.take());
                }
                Ok(alive)
            }
            Self::ControlledTest { active, .. } => Ok(*active),
        }
    }

    pub fn stop(&mut self, grace: Duration) -> Result<(), String> {
        match self {
            Self::ControlledTest { active, _relay } => {
                *active = false;
                drop(_relay.take());
                Ok(())
            }
            Self::Chromium { child, _relay } | Self::Firefox { child, _relay } => {
                let result = stop_child(child, grace);
                drop(_relay.take());
                result
            }
        }
    }
}

fn spawn_browser(mut command: Command, engine: &str) -> Result<Child, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .map_err(|error| format!("Could not start {engine}: {error}"))
}

fn stop_child(child: &mut Child, grace: Duration) -> Result<(), String> {
    // shortcut: std exposes no portable graceful close or tree supervision; add a native owner when available.
    if wait_for_exit(child, grace)? {
        return Ok(());
    }
    if let Err(kill_error) = child.kill()
        && child.try_wait().map_err(process_error)?.is_none()
    {
        return Err(process_error(kill_error));
    }
    if wait_for_exit(child, Duration::from_secs(2))? {
        Ok(())
    } else {
        Err("Chromium exit could not be verified; the profile remains locked.".into())
    }
}

fn wait_for_exit(child: &mut Child, timeout: Duration) -> Result<bool, String> {
    let start = Instant::now();
    loop {
        if child.try_wait().map_err(process_error)?.is_some() {
            return Ok(true);
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Ok(false);
        }
        thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

fn process_error(error: std::io::Error) -> String {
    format!("Could not supervise browser process: {error}")
}
