use std::{env, process::ExitCode};

fn main() -> ExitCode {
    ExitCode::from(core_cli::commands::run(env::args_os()))
}
