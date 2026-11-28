//! Rust workspace orchestration and verification tasks for Numera Core Browser.

mod contracts;
mod evidence;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "xtask",
    about = "Numera Core Browser workspace verification tasks"
)]
struct Cli {
    /// Override repository root directory (defaults to workspace manifest parent).
    #[arg(long)]
    repo_root: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Verify NCB-2 JSON schemas, golden conformance fixtures, and license inventory.
    ContractsCheck {
        /// Write generated schemas to contracts/ncb-2/schemas/ instead of checking drift.
        #[arg(long)]
        update_schemas: bool,
    },
}

fn default_repo_root() -> Result<PathBuf, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .ok_or_else(|| "could not resolve workspace root from CARGO_MANIFEST_DIR".to_owned())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let repo_root = match cli.repo_root {
        Some(path) => path,
        None => match default_repo_root() {
            Ok(path) => path,
            Err(err) => {
                eprintln!("[ERROR] xtask: {err}");
                return ExitCode::from(5);
            }
        },
    };

    let result = match cli.command {
        Command::ContractsCheck { update_schemas } => {
            contracts::run_contracts_check(&repo_root, update_schemas)
        }
    };

    match result {
        Ok(record) => match serde_json::to_string_pretty(&record) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("[ERROR] xtask: failed to serialize evidence record: {err}");
                ExitCode::from(5)
            }
        },
        Err(err) => {
            eprintln!("[ERROR] xtask: {err}");
            ExitCode::from(5)
        }
    }
}
