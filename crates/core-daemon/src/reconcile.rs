use crate::{
    error,
    journal::{Journal, ProfileRecord, SessionRecord},
    journal_error,
};
use core_contracts::{CoreError, SessionView};
use core_domain::{EngineFamily, ErrorCode, SessionId, SessionLifecycle};
use core_engine_host::bootstrap::{MAX_BOOTSTRAP_BYTES, WorkerBootstrap, validate_bootstrap};
use core_engine_host::worker_protocol::{
    WorkerCommand, WorkerReady, WorkerReply, nonce_matches, send_worker_command,
};
use core_profiles::{read_profile_lock, release_profile_lock};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct SessionService(pub(crate) Arc<Journal>);

impl SessionService {
    pub fn new(journal: Arc<Journal>) -> Self {
        Self(journal)
    }

    pub fn reconcile(&self, id: &SessionId) -> Result<SessionView, CoreError> {
        let mut session = self.0.session(id)?;
        if matches!(
            session.lifecycle,
            SessionLifecycle::Stopped | SessionLifecycle::Failed
        ) {
            return Ok(view(&session));
        }
        if session.lifecycle == SessionLifecycle::RecoveryRequired {
            return Err(recovery());
        }
        let profile = self.0.profile_unscoped(&session.profile)?;
        let verified = read_profile_lock(&profile.data)
            .ok()
            .flatten()
            .filter(|lock| {
                session.pid == Some(lock.pid)
                    && session.endpoint == lock.control_endpoint
                    && session.id == lock.session_id
                    && session.launch == lock.launch_id
                    && nonce_matches(&session.nonce, &lock.lease_nonce)
            })
            .is_some_and(|_| {
                let ping = WorkerCommand::Ping {
                    nonce: session.nonce.clone(),
                };
                send_worker_command(&session.endpoint, &ping, Duration::from_secs(2))
                    .is_ok_and(|reply| verified_reply(&session, &reply, true))
            });
        if verified && session.lifecycle == SessionLifecycle::Running {
            return Ok(view(&session));
        }
        session.lifecycle = SessionLifecycle::RecoveryRequired;
        self.0.update_session(&session, false)?;
        Err(recovery())
    }

    pub fn reconcile_all(&self) -> Result<Vec<SessionView>, CoreError> {
        self.0
            .sessions(None)?
            .into_iter()
            .map(|session| match self.reconcile(&session.id) {
                Err(err) if err.code == ErrorCode::RecoveryRequired => {
                    self.0.session(&session.id).map(|s| view(&s))
                }
                other => other,
            })
            .collect()
    }
}

pub(crate) fn view(session: &SessionRecord) -> SessionView {
    SessionView {
        session_id: session.id.clone(),
        profile_id: session.profile.clone(),
        lifecycle: session.lifecycle,
        package_digest: session.package.clone(),
    }
}

pub(crate) fn verified_reply(session: &SessionRecord, reply: &WorkerReply, alive: bool) -> bool {
    matches!(reply, WorkerReply::Ok { pid, session_id, launch_id, nonce, child_alive }
        if session.pid == Some(*pid) && &session.id == session_id && &session.launch == launch_id
            && nonce_matches(&session.nonce, nonce) && *child_alive == alive)
}

pub(crate) fn recovery() -> CoreError {
    error(
        ErrorCode::RecoveryRequired,
        "Worker ownership could not be verified. Explicit recovery is required.",
    )
}

impl crate::service::DaemonService {
    pub(crate) fn spawn(
        &self,
        profile: &ProfileRecord,
        session: &mut SessionRecord,
        bootstrap: &WorkerBootstrap,
    ) -> Result<Child, CoreError> {
        validate_bootstrap(bootstrap, Some(profile.engine)).map_err(|_| launch_failed())?;
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(bootstrap).map_err(|_| launch_failed())?);
        if bytes.len() > MAX_BOOTSTRAP_BYTES {
            return Err(launch_failed());
        }
        let ready_path = profile
            .cache
            .join(format!("worker-{}.json", session.id.as_str()));
        let mut command = Command::new(&self.config.engine_host_bin);
        command
            .args(&self.config.engine_host_prefix_args)
            .args([
                "--session-id",
                session.id.as_str(),
                "--launch-id",
                session.launch.as_str(),
                "--nonce",
                &session.nonce,
            ])
            .arg("--profile-dir")
            .arg(&profile.data)
            .arg("--cache-dir")
            .arg(&profile.cache)
            .arg("--ready-file")
            .arg(&ready_path)
            .arg("--bootstrap-stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if self.config.test_worker {
            command.arg("--test-worker");
        } else {
            let flag = match profile.engine {
                EngineFamily::Chromium => "--chromium-exe",
                EngineFamily::Firefox => "--firefox-exe",
            };
            let binary = self.engine_bin(profile.engine).ok_or_else(launch_failed)?;
            command.arg(flag).arg(binary);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0000_0008 | 0x0000_0200);
        }
        let mut child = command.spawn().map_err(|_| launch_failed())?;
        let sent = child.stdin.take().is_some_and(|mut stdin| {
            let result = stdin.write_all(&bytes).and_then(|()| stdin.flush());
            drop(stdin);
            result.is_ok()
        });
        drop(bytes);
        if !sent {
            let _ = child.kill();
            return Err(if child.wait().is_ok() {
                launch_failed()
            } else {
                recovery()
            });
        }
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::read(&ready_path) {
                Ok(bytes) => {
                    let marker: WorkerReady =
                        serde_json::from_slice(&bytes).map_err(|_| recovery())?;
                    if marker.pid != child.id()
                        || !nonce_matches(&marker.nonce, &session.nonce)
                        || marker.session_id != session.id
                        || marker.launch_id != session.launch
                    {
                        return Err(recovery());
                    }
                    session.pid = Some(marker.pid);
                    session.endpoint = marker.endpoint;
                    let reply = send_worker_command(
                        &session.endpoint,
                        &WorkerCommand::Ping {
                            nonce: session.nonce.clone(),
                        },
                        Duration::from_secs(2),
                    )
                    .map_err(|_| recovery())?;
                    if !verified_reply(session, &reply, true) {
                        return Err(recovery());
                    }
                    fs::remove_file(ready_path).map_err(|_| recovery())?;
                    return Ok(child);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(recovery()),
            }
            if child.try_wait().map_err(|_| recovery())?.is_some() {
                return Err(launch_failed());
            }
            if Instant::now() >= until {
                return Err(recovery());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[doc(hidden)]
    pub fn reap_test_workers(&self) {
        if !self.config.test_worker {
            return;
        }
        if let Ok(mut workers) = self.workers.lock() {
            for (_, mut worker) in std::mem::take(&mut *workers) {
                let deadline = Instant::now() + Duration::from_secs(2);
                while matches!(worker.try_wait(), Ok(None)) && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(10));
                }
                if matches!(worker.try_wait(), Ok(None)) {
                    let _ = worker.kill();
                    let _ = worker.wait();
                }
            }
        }
    }

    pub(crate) fn stop_worker(
        &self,
        session: &SessionRecord,
        data: &Path,
        grace_ms: u32,
    ) -> Result<(), CoreError> {
        let command = WorkerCommand::Stop {
            nonce: session.nonce.clone(),
            grace_ms,
        };
        let reply = send_worker_command(
            &session.endpoint,
            &command,
            Duration::from_millis(u64::from(grace_ms) + 2_000),
        )
        .map_err(|_| recovery())?;
        if !verified_reply(session, &reply, false) || read_profile_lock(data)?.is_some() {
            return Err(recovery());
        }
        let mut children = self.workers.lock().map_err(|_| journal_error())?;
        if let Some(child) = children.get_mut(session.id.as_str()) {
            let deadline = Instant::now() + Duration::from_secs(2);
            while child.try_wait().map_err(|_| recovery())?.is_none() {
                if Instant::now() >= deadline {
                    return Err(recovery());
                }
                thread::sleep(Duration::from_millis(10));
            }
            children.remove(session.id.as_str());
        } else {
            // A stopped engine and removed lock do not prove worker exit across daemon restarts.
            return Err(recovery());
        }
        Ok(())
    }
}

pub(crate) fn clear_reservation(data: &Path, nonce: &str) -> Result<(), CoreError> {
    match read_profile_lock(data)? {
        None => Ok(()),
        Some(lock) if lock.pid == 0 && nonce_matches(nonce, &lock.lease_nonce) => {
            release_profile_lock(data, nonce)
        }
        Some(_) => Err(recovery()),
    }
}
fn launch_failed() -> CoreError {
    error(ErrorCode::LaunchFailed, "The worker did not start.")
}
