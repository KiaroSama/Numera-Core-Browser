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
    let token = std::env::var(&args.auth_token_env)
        .map_err(|_| io::Error::other("Local authentication token is unavailable."))?;
    run_with_token(args, &token).await
}

struct DaemonSetup {
    config: DaemonConfig,
    firefox_exe: Option<PathBuf>,
    firefox_digest: Option<PackageDigest>,
}

fn build_daemon_setup(
    args: &Args,
    current_exe: PathBuf,
) -> Result<DaemonSetup, Box<dyn std::error::Error>> {
    let (engine_host_bin, engine_host_prefix_args) = match &args.engine_host {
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
            (path.clone(), prefix)
        }
        None => (current_exe, vec!["__engine-host".to_string()]),
    };
    let chromium_digest = if args.test_worker {
        Some(PackageDigest::parse(format!("sha256:{}", "0".repeat(64)))?)
    } else {
        args.chromium_digest.clone()
    };
    let config = DaemonConfig {
        profile_root: args.profile_root.clone(),
        engine_host_bin,
        engine_host_prefix_args,
        test_worker: args.test_worker,
        chromium_bin: args.chromium_exe.clone(),
        chromium_digest,
        grants: Default::default(),
    };
    Ok(DaemonSetup {
        config,
        firefox_exe: args.firefox_exe.clone(),
        firefox_digest: args.firefox_digest.clone(),
    })
}

async fn run_with_token(args: Args, token: &str) -> Result<(), Box<dyn std::error::Error>> {
    let auth = Authentication::new("local", token)?;
    let setup = build_daemon_setup(&args, std::env::current_exe()?)?;
    let mut daemon = DaemonService::new(Journal::open(&args.db)?, setup.config);
    if let Some(bin) = setup.firefox_exe {
        daemon = daemon.with_firefox_bin(bin);
    }
    if let Some(digest) = setup.firefox_digest {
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

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn run_main_handles_help_version_parse_error_and_missing_token() {
        assert_eq!(
            run_main(os_args(&["numera-core-daemon", "--help"])),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_main(os_args(&["numera-core-daemon", "--version"])),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_main(os_args(&["numera-core-daemon", "--unknown-flag"])),
            ExitCode::from(2)
        );
        assert_eq!(
            run_main(os_args(&[
                "numera-core-daemon",
                "--db",
                "daemon.db",
                "--endpoint",
                "127.0.0.1:0",
                "--profile-root",
                ".",
                "--auth-token-env",
                "NUMERA_TEST_MISSING_AUTH_TOKEN_XYZ_050",
            ])),
            ExitCode::from(5)
        );
    }

    #[test]
    fn build_daemon_setup_resolves_multicall_prefix_and_digests() -> TestResult {
        let exe = std::env::current_exe()?;
        let exe_str = exe.to_str().ok_or("non-utf8 exe path")?;
        let digest = format!("sha256:{}", "a".repeat(64));

        let default_args = Args::try_parse_from(os_args(&[
            "numera-core-daemon",
            "--db",
            "d.db",
            "--endpoint",
            "127.0.0.1:0",
            "--profile-root",
            "profiles",
            "--test-worker",
        ]))?;
        let setup = build_daemon_setup(&default_args, exe.clone())?;
        assert_eq!(setup.config.engine_host_bin, exe);
        assert_eq!(setup.config.engine_host_prefix_args, vec!["__engine-host"]);
        assert!(setup.config.chromium_digest.is_some());
        assert!(setup.firefox_exe.is_none());
        assert!(setup.firefox_digest.is_none());

        let same_args = Args::try_parse_from(os_args(&[
            "numera-core-daemon",
            "--db",
            "d.db",
            "--endpoint",
            "127.0.0.1:0",
            "--profile-root",
            "profiles",
            "--engine-host",
            exe_str,
            "--firefox-exe",
            "firefox",
            "--firefox-digest",
            &digest,
        ]))?;
        let setup_same = build_daemon_setup(&same_args, exe)?;
        assert_eq!(
            setup_same.config.engine_host_prefix_args,
            vec!["__engine-host"]
        );
        assert!(setup_same.firefox_exe.is_some());
        assert!(setup_same.firefox_digest.is_some());

        let other_dir = tempfile::tempdir()?;
        let other_exe = other_dir.path().join("other-host");
        std::fs::write(&other_exe, b"stub")?;
        let other_str = other_exe.to_str().ok_or("non-utf8 other path")?;
        let other_args = Args::try_parse_from(os_args(&[
            "numera-core-daemon",
            "--db",
            "d.db",
            "--endpoint",
            "127.0.0.1:0",
            "--profile-root",
            "profiles",
            "--engine-host",
            other_str,
        ]))?;
        let setup_other = build_daemon_setup(&other_args, PathBuf::from("self-bin"))?;
        assert!(setup_other.config.engine_host_prefix_args.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn run_with_token_rejects_short_token_and_missing_db_parent() -> TestResult {
        let missing_dir = tempfile::tempdir()?;
        let missing_db = missing_dir.path().join("missing-subdir").join("daemon.db");
        let db_str = missing_db.to_str().ok_or("non-utf8 db path")?;
        let root_str = missing_dir.path().to_str().ok_or("non-utf8 root path")?;
        let args = Args::try_parse_from(os_args(&[
            "numera-core-daemon",
            "--db",
            db_str,
            "--endpoint",
            "127.0.0.1:0",
            "--profile-root",
            root_str,
            "--test-worker",
        ]))?;
        assert!(run_with_token(args, "short").await.is_err());

        let valid_token = "T".repeat(40);
        let args2 = Args::try_parse_from(os_args(&[
            "numera-core-daemon",
            "--db",
            db_str,
            "--endpoint",
            "127.0.0.1:0",
            "--profile-root",
            root_str,
            "--test-worker",
        ]))?;
        assert!(run_with_token(args2, &valid_token).await.is_err());
        Ok(())
    }
}
