#![forbid(unsafe_code)]

use clap::Parser;
use core_uninstaller::{
    UninstallPlan, cleanup_app_residue, execute_uninstall_plan, parse_reg_query_value,
    validate_product_code,
};
#[cfg(windows)]
use std::process::{Command, Stdio};
use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const APP_REG_KEY: &str = r"HKCU\Software\Numera\CoreBrowser";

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
    #[arg(long, hide = true)]
    from_temp: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let explicit_mode = !args.from_temp
        && (args.product_code.is_some()
            || args.install_dir.is_some()
            || args.data_root.is_some()
            || args.dry_run
            || args.json);

    if !explicit_mode {
        return run_standalone_uninstall(&args);
    }

    run_explicit_plan(args)
}

fn run_explicit_plan(args: Args) -> ExitCode {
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
        && let Err(code) = run_msiexec(&msi.program, &msi.args)
    {
        return code;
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

fn run_standalone_uninstall(args: &Args) -> ExitCode {
    let exe_path = std::env::current_exe().ok();
    let exe_dir = exe_path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf);

    let (reg_product, reg_install) = query_windows_install_info();
    let product_code = args
        .product_code
        .as_deref()
        .or(reg_product.as_deref())
        .and_then(|raw| validate_product_code(raw).ok());
    let install_dir = args
        .install_dir
        .clone()
        .or_else(|| reg_install.map(PathBuf::from))
        .or(exe_dir.clone())
        .filter(|p| p.is_absolute());

    // Self-copy to %TEMP% on Windows so INSTALLFOLDER\uninstall.exe is unlocked during removal.
    #[cfg(windows)]
    if !args.from_temp
        && let (Some(exe), Some(install)) = (&exe_path, &install_dir)
        && exe.starts_with(install)
        && spawn_from_temp(exe, product_code.as_deref(), install, args)
    {
        return ExitCode::SUCCESS;
    }

    let mut purge_data = args.purge_data;
    if !args.quiet {
        let target_label = install_dir.as_deref().map_or_else(
            || "Numera Core Browser".to_owned(),
            |p| p.display().to_string(),
        );
        if !prompt_yes_no(&format!(
            "Uninstall Numera Core Browser from {target_label}? [y/N]: "
        )) {
            println!("Uninstall cancelled.");
            return ExitCode::SUCCESS;
        }
        if !purge_data {
            purge_data = prompt_yes_no("Also delete saved browser profiles and data? [y/N]: ");
        }
    }

    stop_owned_app_processes();

    if let Some(code) = &product_code {
        let mode_flag = if args.quiet { "/qn" } else { "/qb" };
        if let Err(exit) = run_msiexec(
            "msiexec.exe",
            &["/x".into(), code.clone(), mode_flag.into()],
        ) {
            return exit;
        }
    }

    if let Some(install) = &install_dir {
        let _ = cleanup_app_residue(install, purge_data);
        // Remove leftover empty directory once binaries and residue are gone.
        let _ = std::fs::remove_dir(install);
    }

    #[cfg(windows)]
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| is_safe_abs_dir(p))
        .and_then(|p| p.canonicalize().ok())
    {
        let app_data = local_app_data.join("NumeraCoreBrowser");
        if install_dir.as_ref() != Some(&app_data)
            && app_data.parent() == Some(local_app_data.as_path())
            && app_data
                .file_name()
                .is_some_and(|n| n == "NumeraCoreBrowser")
        {
            let _ = cleanup_app_residue(&app_data, purge_data);
            if app_data.is_dir() && app_data.read_dir().is_ok_and(|mut it| it.next().is_none()) {
                let _ = std::fs::remove_dir(&app_data);
            }
        }
    }

    delete_windows_reg_key();

    if !args.quiet {
        if purge_data {
            println!("Numera Core Browser and profile data removed.");
        } else {
            println!("Numera Core Browser removed. Profile data preserved.");
        }
    }
    ExitCode::SUCCESS
}

fn parse_yes_no(input: &str) -> bool {
    matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn prompt_yes_no(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let Ok(bytes) = io::stdin().lock().read_line(&mut line) else {
        return false;
    };
    if bytes == 0 {
        return false;
    }
    parse_yes_no(&line)
}

#[cfg(windows)]
fn is_safe_abs_dir(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

#[cfg(windows)]
fn system32_tool(name: &str) -> Option<PathBuf> {
    let fixed = match name {
        "msiexec.exe" => r"C:\Windows\System32\msiexec.exe",
        "reg.exe" => r"C:\Windows\System32\reg.exe",
        "taskkill.exe" => r"C:\Windows\System32\taskkill.exe",
        _ => return None,
    };
    let path = PathBuf::from(fixed);
    path.is_file().then_some(path)
}

#[cfg(windows)]
fn run_msiexec(program: &str, args: &[String]) -> Result<(), ExitCode> {
    let Some(tool) = system32_tool(program) else {
        eprintln!("uninstall: Windows system directory is unavailable.");
        return Err(ExitCode::from(3));
    };
    let status = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if status.is_ok_and(|s| s.success() || s.code() == Some(3010) || s.code() == Some(1605)) {
        Ok(())
    } else {
        eprintln!("uninstall: Windows Installer did not complete removal.");
        Err(ExitCode::from(5))
    }
}

#[cfg(not(windows))]
fn run_msiexec(_program: &str, _args: &[String]) -> Result<(), ExitCode> {
    eprintln!("uninstall: MSI removal is available only on Windows.");
    Err(ExitCode::from(3))
}

#[cfg(windows)]
fn query_windows_install_info() -> (Option<String>, Option<String>) {
    let Some(reg) = system32_tool("reg.exe") else {
        return (None, None);
    };
    let Ok(out) = Command::new(reg)
        .args(["query", APP_REG_KEY])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return (None, None);
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    (
        parse_reg_query_value(&stdout, "ProductCode"),
        parse_reg_query_value(&stdout, "InstallDir"),
    )
}

#[cfg(not(windows))]
fn query_windows_install_info() -> (Option<String>, Option<String>) {
    let _ = APP_REG_KEY;
    let _ = parse_reg_query_value;
    (None, None)
}

#[cfg(windows)]
fn delete_windows_reg_key() {
    if let Some(reg) = system32_tool("reg.exe") {
        let _ = Command::new(reg)
            .args(["delete", APP_REG_KEY, "/f"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(not(windows))]
fn delete_windows_reg_key() {}

#[cfg(windows)]
fn stop_owned_app_processes() {
    let Some(taskkill) = system32_tool("taskkill.exe") else {
        return;
    };
    for image in ["Numera core Browser.exe", "Numera-Browser-core-cli.exe"] {
        let _ = Command::new(&taskkill)
            .args(["/IM", image, "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(not(windows))]
fn stop_owned_app_processes() {}

#[cfg(windows)]
fn spawn_from_temp(
    exe: &Path,
    product_code: Option<&str>,
    install_dir: &Path,
    args: &Args,
) -> bool {
    if !is_safe_abs_dir(install_dir) || !exe.is_file() {
        return false;
    }
    let Ok(temp_dir) = std::env::temp_dir().canonicalize() else {
        return false;
    };
    if !is_safe_abs_dir(&temp_dir) {
        return false;
    }
    let temp_exe = temp_dir.join(format!("numera-core-uninstall-{}.exe", std::process::id()));
    if std::fs::copy(exe, &temp_exe).is_err() {
        return false;
    }
    let mut cmd = Command::new(&temp_exe);
    cmd.arg("--from-temp");
    if let Some(code) = product_code {
        cmd.args(["--product-code", code]);
    }
    cmd.arg("--install-dir").arg(install_dir);
    if args.purge_data {
        cmd.arg("--purge-data");
    }
    if args.quiet {
        cmd.arg("--quiet");
    }
    cmd.spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_yes_no_accepts_only_explicit_yes() {
        assert!(parse_yes_no("y"));
        assert!(parse_yes_no(" YES \r\n"));
        assert!(!parse_yes_no("n"));
        assert!(!parse_yes_no(""));
        assert!(!parse_yes_no("maybe"));
    }

    #[test]
    fn explicit_plan_handles_dry_run_json_and_invalid_code() {
        let dry = Args::try_parse_from(["uninstall", "--dry-run", "--json"]);
        assert!(dry.is_ok());
        if let Ok(args) = dry {
            assert_eq!(run_explicit_plan(args), ExitCode::SUCCESS);
        }
        let quiet = Args::try_parse_from(["uninstall", "--dry-run", "--quiet"]);
        if let Ok(args) = quiet {
            assert_eq!(run_explicit_plan(args), ExitCode::SUCCESS);
        }
        let bad = Args::try_parse_from(["uninstall", "--product-code", "bad", "--dry-run"]);
        if let Ok(args) = bad {
            assert_eq!(run_explicit_plan(args), ExitCode::from(2));
        }
        #[cfg(not(windows))]
        {
            let temp_dir =
                std::env::temp_dir().join(format!("numera-uninst-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&temp_dir);
            let standalone = Args::try_parse_from([
                "uninstall",
                "--quiet",
                "--install-dir",
                &temp_dir.to_string_lossy(),
            ]);
            if let Ok(args) = standalone {
                assert_eq!(run_standalone_uninstall(&args), ExitCode::SUCCESS);
            }
            let _ = std::fs::remove_dir_all(&temp_dir);
            let explicit_real = Args::try_parse_from([
                "uninstall",
                "--install-dir",
                &temp_dir.to_string_lossy(),
                "--quiet",
            ]);
            if let Ok(args) = explicit_real {
                assert_eq!(run_explicit_plan(args), ExitCode::SUCCESS);
            }
            let _ = query_windows_install_info();
            stop_owned_app_processes();
            delete_windows_reg_key();
            assert_eq!(run_msiexec("msiexec.exe", &[]), Err(ExitCode::from(3)));
        }
        #[cfg(windows)]
        {
            assert!(is_safe_abs_dir(Path::new(r"C:\Windows\System32")));
            assert!(!is_safe_abs_dir(Path::new("relative")));
            assert!(!is_safe_abs_dir(Path::new(r"C:\a\..\b")));
            assert!(system32_tool("unknown.exe").is_none());
            assert!(system32_tool("msiexec.exe").is_some());
        }
    }
}
