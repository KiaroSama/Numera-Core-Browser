#![forbid(unsafe_code)]

use clap::Parser;
use core_daemon::{
    ipc::{Authentication, serve},
    journal::Journal,
    service::{DaemonConfig, DaemonService},
};
use core_domain::PackageDigest;
use std::{io, path::PathBuf, process::ExitCode, sync::Arc};

#[derive(Debug, Parser)]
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

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("numera-core-daemon: {error}");
            ExitCode::from(5)
        }
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let token = std::env::var(args.auth_token_env)
        .map_err(|_| io::Error::other("Local authentication token is unavailable."))?;
    let auth = Authentication::new("local", &token)?;
    let engine_host_bin = match args.engine_host {
        Some(path) => path,
        None => std::env::current_exe()?.with_file_name(format!(
            "numera-core-engine-host{}",
            std::env::consts::EXE_SUFFIX
        )),
    };
    let chromium_digest = if args.test_worker {
        Some(PackageDigest::parse(format!("sha256:{}", "0".repeat(64)))?)
    } else {
        args.chromium_digest
    };
    let config = DaemonConfig {
        profile_root: args.profile_root,
        engine_host_bin,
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
        result=serve(&args.endpoint,auth,daemon)=>result?,
        result=tokio::signal::ctrl_c()=>result?,
    }
    Ok(())
}
