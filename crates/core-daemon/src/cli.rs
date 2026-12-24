//! Library-hosted CLI entry point for the local daemon runtime.
#![forbid(unsafe_code)]

use crate::{
    ipc::{Authentication, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use clap::{Parser, error::ErrorKind};
use core_domain::PackageDigest;
use std::{ffi::OsString, io, path::PathBuf, process::ExitCode, sync::Arc};

#[derive(Debug, Parser)]
#[command(name = "numera-core-daemon", version)]
struct Args {
    #[arg(long)]
    db: PathBuf,
    #[arg(long)]
    endpoint: String,
    #[arg(long)]
    profile_root: PathBuf,
    #[arg(long, default_value = "NUMERA_CORE_AUTH_TOKEN")]
    auth_token_env: String,
    #[arg(long)]
    engine_host: Option<PathBuf>,
    #[arg(long)]
    test_worker: bool,
    #[arg(long, requires = "chromium_digest")]
    chromium_exe: Option<PathBuf>,
    #[arg(long, requires = "chromium_exe")]
    chromium_digest: Option<PackageDigest>,
    #[arg(long, requires = "firefox_digest")]
    firefox_exe: Option<PathBuf>,
    #[arg(long, requires = "firefox_exe")]
    firefox_digest: Option<PackageDigest>,
}

/// Runs the daemon using an explicit argument vector (`argv[0]` included).
pub fn run_main(args: Vec<OsString>) -> ExitCode {
    let parsed = match Args::try_parse_from(args) {
        Ok(parsed) => parsed,
        Err(error) => return parse_failure(error),
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("numera-core-daemon: {error}");
            return ExitCode::from(5);
        }
    };
    match runtime.block_on(run(parsed)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("numera-core-daemon: {error}");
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
        _ => {
            let _ = error.print();
            ExitCode::from(2)
        }
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let token = std::env::var(args.auth_token_env)
        .map_err(|_| io::Error::other("Local authentication token is unavailable."))?;
    let auth = Authentication::new("local", &token)?;
    let current_exe = std::env::current_exe()?;
    let (engine_host_bin, engine_host_prefix_args) = match args.engine_host {
        Some(path) => {
            let same_exe = path
                .canonicalize()
                .ok()
                .zip(current_exe.canonicalize().ok())
                .is_some_and(|(a, b)| a == b);
            let prefix = if same_exe {
                vec!["__engine-host".to_string()]
            } else {
                Vec::new()
            };
            (path, prefix)
        }
        None => (current_exe, vec!["__engine-host".to_string()]),
    };
    let chromium_digest = if args.test_worker {
        Some(PackageDigest::parse(format!("sha256:{}", "0".repeat(64)))?)
    } else {
        args.chromium_digest
    };
    let config = DaemonConfig {
        profile_root: args.profile_root,
        engine_host_bin,
        engine_host_prefix_args,
        test_worker: args.test_worker,
        chromium_bin: args.chromium_exe,
        chromium_digest,
        grants: Default::default(),
    };
    let mut daemon = DaemonService::new(Journal::open(&args.db)?, config);
    if let Some(bin) = args.firefox_exe {
        daemon = daemon.with_firefox_bin(bin);
    }
    if let Some(digest) = args.firefox_digest {
        daemon = daemon.with_firefox_digest(digest);
    }
    let daemon = Arc::new(daemon);
    daemon.sessions.reconcile_all()?;
    tokio::select! {
        result = serve(&args.endpoint, auth, daemon) => result?,
        result = tokio::signal::ctrl_c() => result?,
    }
    Ok(())
}
