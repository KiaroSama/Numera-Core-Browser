//! Library-hosted worker entry point for isolated engine-host execution.
#![forbid(unsafe_code)]

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{self, ExitCode},
    time::Duration,
};

use crate::{
    WorkerCommand, WorkerReady, WorkerReply,
    bootstrap::{
        WorkerBootstrap, read_bootstrap_from_reader, start_bootstrap_relay, write_firefox_user_js,
    },
    ownership::{EngineChild, ProfileLease},
    worker_protocol::{nonce_matches, read_command, valid_nonce, write_reply},
};
use clap::{ArgGroup, Parser, error::ErrorKind};
use core_domain::{EngineFamily, LaunchId, SessionId};
use engine_chromium::{ChromiumLaunchSpec, WorkerRuntime, build_chromium_network_policy};
use engine_firefox::{build_firefox_launch_spec, build_firefox_network_prefs};

const IO_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_GRACE_MS: u32 = 30_000;

#[derive(Parser)]
#[command(name = "numera-core-engine-host", version)]
#[command(group(ArgGroup::new("worker_engine").required(true).args(["chromium_exe", "firefox_exe", "test_worker"])))]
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
    #[arg(long)]
    chromium_exe: Option<PathBuf>,
    #[arg(long)]
    firefox_exe: Option<PathBuf>,
    #[arg(long)]
    test_worker: bool,
    #[arg(long)]
    bootstrap_stdin: bool,
}

/// Runs the isolated engine-host worker using an explicit argument vector (`argv[0]` included).
pub fn run_main(args: Vec<OsString>) -> ExitCode {
    let args = match Args::try_parse_from(args) {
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
    if core_profiles::paths_overlap(&profile_dir, &cache_dir) {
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
        nonce: args.nonce.clone(),
        session_id,
        launch_id,
    };
    let lease = ProfileLease::bind(&profile_dir, &ready)?;
    let mut child = match launch_child(&args, profile_dir, cache_dir, &ready.session_id) {
        Ok(child) => child,
        Err(error) => return Err(cleanup_error(error, lease.release())),
    };
    if let Err(error) = publish_ready(&args.ready_file, &ready) {
        let cleanup = child.stop(Duration::ZERO).and_then(|()| lease.release());
        return Err(cleanup_error(error, cleanup));
    }
    serve(&listener, &ready, &lease, &mut child)
}

fn launch_child(
    args: &Args,
    profile_dir: PathBuf,
    cache_dir: PathBuf,
    session_id: &SessionId,
) -> Result<EngineChild, String> {
    let expected = if args.chromium_exe.is_some() {
        Some(EngineFamily::Chromium)
    } else if args.firefox_exe.is_some() {
        Some(EngineFamily::Firefox)
    } else {
        None
    };
    let bootstrap = if args.bootstrap_stdin {
        read_bootstrap_from_reader(io::stdin().lock(), expected)?
    } else {
        WorkerBootstrap {
            engine_family: expected.unwrap_or(EngineFamily::Chromium),
            startup_urls: Vec::new(),
            chromium_extra_args: Vec::new(),
            firefox_prefs: Default::default(),
            firefox_env: Default::default(),
            chromium_env: Default::default(),
            proxy: None,
        }
    };
    let relay = bootstrap
        .proxy
        .as_ref()
        .map(|proxy| start_bootstrap_relay(proxy, session_id))
        .transpose()?;
    match bootstrap.engine_family {
        EngineFamily::Chromium => {
            let mut extra_args = bootstrap.chromium_extra_args;
            if let Some(relay) = &relay {
                extra_args.extend(
                    build_chromium_network_policy(&relay.prepared)
                        .map_err(|error| error.message)?
                        .cli_args,
                );
            }
            engine_chromium::launch::validate_chromium_extra_args(&extra_args)
                .map_err(|error| error.message)?;
            if let Some(executable) = &args.chromium_exe {
                return EngineChild::spawn_chromium(
                    &ChromiumLaunchSpec {
                        runtime: WorkerRuntime::ChromiumBinary(executable.clone()),
                        user_data_dir: profile_dir,
                        disk_cache_dir: cache_dir,
                        startup_urls: bootstrap.startup_urls,
                        extra_args,
                        env_overrides: bootstrap.chromium_env.clone(),
                    },
                    relay,
                );
            }
        }
        EngineFamily::Firefox => {
            engine_firefox::validate_firefox_profile_dir(&profile_dir)
                .map_err(|error| error.message)?;
            let mut prefs = bootstrap.firefox_prefs;
            if let Some(relay) = &relay {
                prefs.extend(
                    build_firefox_network_prefs(&relay.prepared)
                        .map_err(|error| error.message)?
                        .prefs,
                );
            }
            if args.bootstrap_stdin && relay.is_none() {
                // Firefox retains user.js preferences across launches, including old proxy settings.
                prefs.insert(
                    "network.proxy.type".into(),
                    engine_firefox::FirefoxPrefValue::Int(0),
                );
            }
            if !prefs.is_empty() {
                write_firefox_user_js(&profile_dir, &prefs)?;
            }
            if let Some(executable) = &args.firefox_exe {
                let mut spec =
                    build_firefox_launch_spec(executable, &profile_dir, &bootstrap.firefox_env)
                        .map_err(|error| error.message)?;
                spec.startup_urls = bootstrap.startup_urls;
                return EngineChild::spawn_firefox(&spec, relay);
            }
        }
    }
    if !args.test_worker {
        return Err("Worker executable does not match the selected engine.".into());
    }
    Ok(EngineChild::spawn_test_with_relay(relay))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    fn valid_nonce_hex() -> String {
        "a".repeat(64)
    }

    fn sample_ready(endpoint: &str) -> WorkerReady {
        WorkerReady {
            pid: process::id(),
            endpoint: endpoint.into(),
            nonce: valid_nonce_hex(),
            session_id: SessionId::new_v4(),
            launch_id: LaunchId::new_v4(),
        }
    }

    fn read_reply_line(stream: &mut TcpStream) -> Result<WorkerReply, Box<dyn std::error::Error>> {
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    }

    #[test]
    fn run_main_validates_flags_ids_nonce_and_directories() -> TestResult {
        let nonce = valid_nonce_hex();
        let sid = SessionId::new_v4().to_string();
        let lid = LaunchId::new_v4().to_string();
        let dir = tempfile::tempdir()?;
        let profile = dir.path().join("profile");
        let cache = dir.path().join("cache");
        let missing = dir.path().join("missing");
        let ready = dir.path().join("ready.json");
        fs::create_dir_all(&profile)?;
        fs::create_dir_all(&cache)?;
        let p = profile.to_str().ok_or("non-utf8 profile")?;
        let c = cache.to_str().ok_or("non-utf8 cache")?;
        let m = missing.to_str().ok_or("non-utf8 missing")?;
        let r = ready.to_str().ok_or("non-utf8 ready")?;

        assert_eq!(
            run_main(os_args(&["engine-host", "--help"])),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_main(os_args(&["engine-host", "--version"])),
            ExitCode::SUCCESS
        );
        assert_eq!(run_main(os_args(&["engine-host"])), ExitCode::from(2));
        for (s, l, pd, cd, n, expected) in [
            (sid.as_str(), lid.as_str(), p, c, "bad", 2),
            ("not-a-uuid", lid.as_str(), p, c, nonce.as_str(), 2),
            (sid.as_str(), "not-a-uuid", p, c, nonce.as_str(), 2),
            (sid.as_str(), lid.as_str(), m, c, nonce.as_str(), 5),
            (sid.as_str(), lid.as_str(), p, m, nonce.as_str(), 5),
            (sid.as_str(), lid.as_str(), p, p, nonce.as_str(), 5),
        ] {
            assert_eq!(
                run_main(os_args(&[
                    "engine-host",
                    "--session-id",
                    s,
                    "--launch-id",
                    l,
                    "--profile-dir",
                    pd,
                    "--cache-dir",
                    cd,
                    "--nonce",
                    n,
                    "--ready-file",
                    r,
                    "--test-worker",
                ])),
                ExitCode::from(expected)
            );
        }
        Ok(())
    }

    #[test]
    fn cleanup_error_and_publish_ready_cover_success_and_rejections() -> TestResult {
        assert_eq!(cleanup_error("base".into(), Ok(())), "base");
        assert_eq!(
            cleanup_error("base".into(), Err("extra".into())),
            "base extra"
        );

        let dir = tempfile::tempdir()?;
        let ready = sample_ready("127.0.0.1:40000");
        assert!(publish_ready(Path::new("relative-ready.json"), &ready).is_err());

        let existing = dir.path().join("existing.json");
        fs::write(&existing, b"{}")?;
        assert!(publish_ready(&existing, &ready).is_err());

        let missing_parent = dir.path().join("nope").join("ready.json");
        assert!(publish_ready(&missing_parent, &ready).is_err());

        let target = dir.path().join("ready.json");
        publish_ready(&target, &ready)?;
        let decoded: WorkerReady = serde_json::from_slice(&fs::read(&target)?)?;
        assert_eq!(decoded, ready);
        Ok(())
    }

    #[test]
    fn service_connection_rejects_bad_nonce_and_handles_ping_status_stop() -> TestResult {
        let dir = tempfile::tempdir()?;
        let profile = dir.path().join("profile");
        fs::create_dir_all(&profile)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let ready = sample_ready(&addr.to_string());
        let lease = ProfileLease::bind(&profile, &ready)?;
        let mut child = EngineChild::spawn_test_with_relay(None);

        let exchange = |cmd: WorkerCommand,
                        ready: &WorkerReady,
                        lease: &ProfileLease,
                        child: &mut EngineChild|
         -> Result<(bool, WorkerReply), Box<dyn std::error::Error>> {
            let mut client = TcpStream::connect(addr)?;
            let (mut server, _) = listener.accept()?;
            let payload = format!("{}\n", serde_json::to_string(&cmd)?);
            client.write_all(payload.as_bytes())?;
            let stopped = service_connection(&mut server, ready, lease, child);
            let reply = read_reply_line(&mut client)?;
            Ok((stopped, reply))
        };

        let (stopped, reply) = exchange(
            WorkerCommand::Ping {
                nonce: "b".repeat(64),
            },
            &ready,
            &lease,
            &mut child,
        )?;
        assert!(!stopped);
        assert!(matches!(reply, WorkerReply::Error { .. }));

        let (stopped, reply) = exchange(
            WorkerCommand::Ping {
                nonce: ready.nonce.clone(),
            },
            &ready,
            &lease,
            &mut child,
        )?;
        assert!(!stopped);
        assert!(matches!(
            reply,
            WorkerReply::Ok {
                child_alive: true,
                ..
            }
        ));

        let (stopped, reply) = exchange(
            WorkerCommand::Status {
                nonce: ready.nonce.clone(),
            },
            &ready,
            &lease,
            &mut child,
        )?;
        assert!(!stopped);
        assert!(matches!(
            reply,
            WorkerReply::Ok {
                child_alive: true,
                ..
            }
        ));

        let (stopped, reply) = exchange(
            WorkerCommand::Stop {
                nonce: ready.nonce.clone(),
                grace_ms: 100,
            },
            &ready,
            &lease,
            &mut child,
        )?;
        assert!(stopped);
        assert!(matches!(
            reply,
            WorkerReply::Ok {
                child_alive: false,
                ..
            }
        ));
        Ok(())
    }
}
