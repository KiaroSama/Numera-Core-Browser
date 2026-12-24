use std::{env, ffi::OsString, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os();
    let prog = args
        .next()
        .unwrap_or_else(|| OsString::from("Numera-Browser-core-cli"));
    let Some(first) = args.next() else {
        return ExitCode::from(core_cli::commands::run([prog]));
    };
    if first == "__engine-host" {
        let mut forwarded = Vec::with_capacity(2 + args.size_hint().0);
        forwarded.push(OsString::from(format!(
            "{} __engine-host",
            prog.to_string_lossy()
        )));
        forwarded.extend(args);
        return core_engine_host::run_main(forwarded);
    }
    if first == "__daemon" {
        let mut forwarded = Vec::with_capacity(2 + args.size_hint().0);
        forwarded.push(OsString::from(format!(
            "{} __daemon",
            prog.to_string_lossy()
        )));
        forwarded.extend(args);
        return core_daemon::run_main(forwarded);
    }
    if first == "daemon" {
        let second = args.next();
        let is_cli_subcommand = second.as_deref().is_some_and(|arg| {
            arg == "start"
                || arg == "status"
                || arg == "stop"
                || arg == "run"
                || arg == "help"
                || arg == "--help"
                || arg == "-h"
        });
        if !is_cli_subcommand {
            let mut forwarded = Vec::with_capacity(3 + args.size_hint().0);
            forwarded.push(OsString::from(format!("{} daemon", prog.to_string_lossy())));
            if let Some(arg) = second {
                forwarded.push(arg);
            }
            forwarded.extend(args);
            return core_daemon::run_main(forwarded);
        }
        let mut all = Vec::with_capacity(3 + args.size_hint().0);
        all.push(prog);
        all.push(first);
        if let Some(arg) = second {
            all.push(arg);
        }
        all.extend(args);
        return ExitCode::from(core_cli::commands::run(all));
    }
    let mut all = Vec::with_capacity(2 + args.size_hint().0);
    all.push(prog);
    all.push(first);
    all.extend(args);
    ExitCode::from(core_cli::commands::run(all))
}
