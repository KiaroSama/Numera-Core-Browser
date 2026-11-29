use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{self, ExitCode},
    time::Duration,
};

use clap::{Parser, error::ErrorKind};
use core_domain::{LaunchId, SessionId};
use core_engine_host::{
    WorkerCommand, WorkerReady, WorkerReply,
    ownership::{EngineChild, ProfileLease},
    worker_protocol::{nonce_matches, read_command, valid_nonce, write_reply},
};
use engine_chromium::{ChromiumLaunchSpec, WorkerRuntime};

const IO_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_GRACE_MS: u32 = 30_000;

#[derive(Parser)]
#[command(name = "numera-core-engine-host", version)]
struct Args {
    #[arg(long)]
    session_id: String,
    #[arg(long)]
    launch_id: String,
    #[arg(long)]
    profile_dir: PathBuf,
    #[arg(long)]
    cache_dir: PathBuf,
    #[arg(long)]
    nonce: String,
    #[arg(long)]
    ready_file: PathBuf,
    #[arg(
        long,
        conflicts_with = "test_worker",
        required_unless_present = "test_worker"
    )]
    chromium_exe: Option<PathBuf>,
    #[arg(long)]
    test_worker: bool,
}

fn main() -> ExitCode {
    let args = match Args::try_parse_from(env::args_os()) {
        Ok(args) => args,
        Err(error) => return parse_failure(error),
    };
    if !valid_nonce(&args.nonce) {
        diagnostic("Invalid worker nonce.");
        return ExitCode::from(2);
    }
    let Ok(session_id) = SessionId::parse(&args.session_id) else {
        diagnostic("Invalid session ID.");
        return ExitCode::from(2);
    };
    let Ok(launch_id) = LaunchId::parse(&args.launch_id) else {
        diagnostic("Invalid launch ID.");
        return ExitCode::from(2);
    };
    match run(args, session_id, launch_id) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            diagnostic(&message);
            ExitCode::from(5)
        }
    }
}

fn parse_failure(error: clap::Error) -> ExitCode {
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            if error.print().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(5)
            }
        }
        kind => {
            diagnostic(&format!("Invalid worker arguments ({kind:?})."));
            ExitCode::from(2)
        }
    }
}

fn run(args: Args, session_id: SessionId, launch_id: LaunchId) -> Result<(), String> {
    let profile_dir = canonical_directory(&args.profile_dir, "profile")?;
    let cache_dir = canonical_directory(&args.cache_dir, "cache")?;
    if profile_dir.starts_with(&cache_dir) || cache_dir.starts_with(&profile_dir) {
        return Err("Profile and cache directories must be disjoint.".into());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| format!("Could not bind worker control socket: {error}"))?;
    let ready = WorkerReady {
        pid: process::id(),
        endpoint: listener
            .local_addr()
            .map_err(|error| format!("Could not read bound worker endpoint: {error}"))?
            .to_string(),
        nonce: args.nonce,
        session_id,
        launch_id,
    };
    let runtime = args.chromium_exe.map_or(
        WorkerRuntime::ControlledTestWorker,
        WorkerRuntime::ChromiumBinary,
    );
    let spec = ChromiumLaunchSpec {
        runtime,
        user_data_dir: profile_dir.clone(),
        disk_cache_dir: cache_dir,
        startup_urls: Vec::new(),
    };
    let lease = ProfileLease::bind(&profile_dir, &ready)?;
    let mut child = match EngineChild::spawn(&spec) {
        Ok(child) => child,
        Err(error) => return Err(cleanup_error(error, lease.release())),
    };
    if let Err(error) = publish_ready(&args.ready_file, &ready) {
        let cleanup = child.stop(Duration::ZERO).and_then(|()| lease.release());
        return Err(cleanup_error(error, cleanup));
    }
    serve(&listener, &ready, &lease, &mut child)
}

fn canonical_directory(path: &Path, kind: &str) -> Result<PathBuf, String> {
    path.canonicalize()
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| format!("Worker {kind} path must name an existing directory."))
}

fn cleanup_error(error: String, cleanup: Result<(), String>) -> String {
    match cleanup {
        Ok(()) => error,
        Err(cleanup) => format!("{error} {cleanup}"),
    }
}

fn serve(
    listener: &TcpListener,
    ready: &WorkerReady,
    lease: &ProfileLease,
    child: &mut EngineChild,
) -> Result<(), String> {
    loop {
        let (mut stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                let cleanup = child.stop(Duration::ZERO).and_then(|()| lease.release());
                return Err(cleanup_error(
                    format!("Worker control listener failed: {error}"),
                    cleanup,
                ));
            }
        };
        if service_connection(&mut stream, ready, lease, child) {
            return Ok(());
        }
    }
}

fn service_connection(
    stream: &mut TcpStream,
    ready: &WorkerReady,
    lease: &ProfileLease,
    child: &mut EngineChild,
) -> bool {
    let command = match read_command(stream, IO_TIMEOUT) {
        Ok(command) if nonce_matches(&ready.nonce, command.nonce()) => command,
        Ok(_) | Err(_) => {
            let _ = write_reply(
                stream,
                &WorkerReply::Error {
                    message: "Worker command was rejected.".into(),
                },
                IO_TIMEOUT,
            );
            return false;
        }
    };
    let (outcome, stopping) = match command {
        WorkerCommand::Ping { .. } | WorkerCommand::Status { .. } => (child.is_alive(), false),
        WorkerCommand::Stop { grace_ms, .. } => {
            let grace = Duration::from_millis(u64::from(grace_ms.min(MAX_GRACE_MS)));
            (
                child
                    .stop(grace)
                    .and_then(|()| lease.release())
                    .map(|()| false),
                true,
            )
        }
    };
    let stopped = stopping && outcome.is_ok();
    let reply = match outcome {
        Ok(child_alive) => WorkerReply::Ok {
            pid: ready.pid,
            session_id: ready.session_id.clone(),
            launch_id: ready.launch_id.clone(),
            nonce: ready.nonce.clone(),
            child_alive,
        },
        Err(message) => WorkerReply::Error { message },
    };
    if write_reply(stream, &reply, IO_TIMEOUT).is_err() && stopped {
        diagnostic("Worker stopped but the reply could not be sent.");
    }
    stopped
}

fn publish_ready(path: &Path, ready: &WorkerReady) -> Result<(), String> {
    if !path.is_absolute() || path.file_name().is_none() || fs::symlink_metadata(path).is_ok() {
        return Err("Worker ready file must be a fresh absolute path.".into());
    }
    let temp = path.with_extension(format!("ready-{}.tmp", ready.pid));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options
        .open(&temp)
        .map_err(|_| "Could not create worker ready file.")?;
    let result = write_ready(file, ready).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let cleanup = fs::remove_file(&temp)
            .map_err(|_| "Could not remove incomplete worker ready file.".into());
        return Err(cleanup_error(
            "Could not publish worker ready file.".into(),
            cleanup,
        ));
    }
    Ok(())
}

fn write_ready(mut file: File, ready: &WorkerReady) -> io::Result<()> {
    serde_json::to_writer(&mut file, ready)?;
    file.write_all(b"\n")?;
    file.sync_all()
}

fn diagnostic(message: &str) {
    let _ = writeln!(io::stderr().lock(), "numera-core-engine-host: {message}");
}
