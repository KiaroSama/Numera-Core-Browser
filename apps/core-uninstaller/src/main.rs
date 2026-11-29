#![forbid(unsafe_code)]

use clap::Parser;
use core_uninstaller::{UninstallPlan, execute_uninstall_plan};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, Parser)]
#[command(
    name = "uninstall",
    about = "Remove Numera Core Browser. Preserve profile data unless --purge-data is set."
)]
struct Args {
    #[arg(long)]
    product_code: Option<String>,
    #[arg(long)]
    install_dir: Option<PathBuf>,
    #[arg(long)]
    data_root: Option<PathBuf>,
    #[arg(long)]
    purge_data: bool,
    #[arg(long)]
    quiet: bool,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let plan = UninstallPlan {
        product_code: args.product_code,
        install_dir: args.install_dir,
        data_root: args.data_root,
        purge_data: args.purge_data,
        quiet: args.quiet,
        dry_run: args.dry_run,
    };
    let mut preview = plan.clone();
    preview.dry_run = true;
    let checked = match execute_uninstall_plan(&preview) {
        Ok(outcome) => outcome,
        Err(err) => {
            eprintln!("uninstall: {}", err.message);
            return ExitCode::from(2);
        }
    };
    if !plan.dry_run
        && let Some(msi) = &checked.msi_command
    {
        #[cfg(windows)]
        {
            let Some(system_root) = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
            else {
                eprintln!("uninstall: Windows system directory is unavailable.");
                return ExitCode::from(3);
            };
            let status =
                std::process::Command::new(system_root.join("System32").join(&msi.program))
                    .args(&msi.args)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            if !status.is_ok_and(|status| status.success() || status.code() == Some(3010)) {
                eprintln!("uninstall: Windows Installer did not complete removal.");
                return ExitCode::from(5);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = msi;
            eprintln!("uninstall: MSI removal is available only on Windows.");
            return ExitCode::from(3);
        }
    }
    match execute_uninstall_plan(&plan) {
        Ok(outcome) => {
            if args.json {
                match serde_json::to_string(&outcome) {
                    Ok(json) => println!("{json}"),
                    Err(_) => return ExitCode::from(5),
                }
            } else if !args.quiet {
                if outcome.dry_run {
                    println!("Dry run: no files removed.");
                } else if outcome.data_purged {
                    println!("Uninstall complete. Profile data removed.");
                } else {
                    println!("Uninstall complete. Profile data preserved.");
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("uninstall: {}", err.message);
            ExitCode::from(5)
        }
    }
}
