//! Read-only measurements for a Chromium build workspace.

use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use serde::Serialize;

use super::BuildTarget;

#[derive(Debug, Clone, Serialize)]
pub struct BuilderReport {
    pub target: BuildTarget,
    pub host_os: String,
    pub host_arch: String,
    pub cpu_logical_cores: usize,
    pub total_ram_mib: u64,
    pub available_ram_mib: u64,
    pub free_disk_before_cleanup_mib: u64,
    pub free_disk_after_cleanup_mib: Option<u64>,
    pub tools: BTreeMap<String, ToolProbe>,
    pub min_free_disk_mib: u64,
    pub min_ram_mib: u64,
    pub feasible: bool,
    pub blockers: Vec<String>,
    pub timestamp_utc: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolProbe {
    pub available: bool,
    pub command: String,
    pub version: Option<String>,
}

pub fn inspect_builder(
    target: BuildTarget,
    work_dir: &Path,
    min_free_disk_gib: u64,
    min_ram_gib: u64,
) -> Result<BuilderReport, String> {
    let work_dir = work_dir.canonicalize().map_err(|error| {
        format!(
            "Cannot resolve build directory {}: {error}",
            work_dir.display()
        )
    })?;
    if !work_dir.is_dir() {
        return Err(format!(
            "Build path is not a directory: {}",
            work_dir.display()
        ));
    }
    let min_free_disk_mib = to_mib(min_free_disk_gib)?;
    let min_ram_mib = to_mib(min_ram_gib)?;
    let mut blockers = Vec::new();
    if BuildTarget::current() != Some(target) {
        blockers.push(format!(
            "Host {} {} does not match target {target:?}.",
            env::consts::OS,
            env::consts::ARCH
        ));
    }
    let cpu_logical_cores = thread::available_parallelism()
        .map(usize::from)
        .map_err(|error| format!("Cannot measure logical CPU cores: {error}"))?;
    let (total_ram_mib, available_ram_mib, free_disk_before_cleanup_mib) = measure_host(&work_dir)?;
    blockers.extend(resource_blockers(
        total_ram_mib,
        free_disk_before_cleanup_mib,
        min_ram_mib,
        min_free_disk_mib,
    ));
    let tools = probe_tools(target);
    blockers.extend(
        tools
            .iter()
            .filter(|(_, probe)| !probe.available)
            .map(|(name, probe)| {
                format!(
                    "Cannot run {name} ({}) for version detection.",
                    probe.command
                )
            }),
    );
    Ok(BuilderReport {
        target,
        host_os: env::consts::OS.into(),
        host_arch: env::consts::ARCH.into(),
        cpu_logical_cores,
        total_ram_mib,
        available_ram_mib,
        free_disk_before_cleanup_mib,
        free_disk_after_cleanup_mib: None,
        tools,
        min_free_disk_mib,
        min_ram_mib,
        feasible: blockers.is_empty(),
        blockers,
        timestamp_utc: Timestamp::now().to_string(),
    })
}

fn to_mib(gib: u64) -> Result<u64, String> {
    gib.checked_mul(1024)
        .ok_or_else(|| "Resource threshold exceeds the MiB range.".into())
}

fn resource_blockers(total_ram: u64, free_disk: u64, min_ram: u64, min_disk: u64) -> Vec<String> {
    let mut blockers = Vec::new();
    if total_ram < min_ram {
        blockers.push(format!(
            "Total RAM is {total_ram} MiB; {min_ram} MiB is required."
        ));
    }
    if free_disk < min_disk {
        blockers.push(format!(
            "Build volume has {free_disk} MiB free; {min_disk} MiB is required."
        ));
    }
    blockers
}

fn measure_host(path: &Path) -> Result<(u64, u64, u64), String> {
    match env::consts::OS {
        "linux" => {
            let memory = fs::read_to_string("/proc/meminfo")
                .map_err(|error| format!("Cannot read Linux memory information: {error}"))?;
            let (total, available) = parse_linux_memory(&memory)?;
            let disk = bounded_output(
                Command::new("df")
                    .args(["-k", "--output=avail", "--"])
                    .arg(path),
            )?;
            let free = parse_number(disk.lines().nth(1), "free disk KiB")?;
            Ok((total, available, free / 1024))
        }
        "windows" => {
            // The process reads the path from its environment, not from PowerShell source.
            let script = r#"
$ErrorActionPreference = 'Stop'
$os = Get-CimInstance -ClassName Win32_OperatingSystem
$path = $env:NUMERA_PREFLIGHT_PATH
if ($path.StartsWith('\\?\UNC\')) { $path = '\\' + $path.Substring(8) }
elseif ($path.StartsWith('\\?\')) { $path = $path.Substring(4) }
$volume = Get-Volume -FilePath $path
if ($null -eq $volume.SizeRemaining) { throw 'Build volume free space is unavailable.' }
[Console]::WriteLine([string]$os.TotalVisibleMemorySize)
[Console]::WriteLine([string]$os.FreePhysicalMemory)
[Console]::WriteLine([string]$volume.SizeRemaining)
"#;
            let output = bounded_output(
                Command::new("pwsh")
                    .args([
                        "-NoLogo",
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        script,
                    ])
                    .env("NUMERA_PREFLIGHT_PATH", path),
            )?;
            let mut lines = output.lines();
            Ok((
                parse_number(lines.next(), "total RAM KiB")? / 1024,
                parse_number(lines.next(), "available RAM KiB")? / 1024,
                parse_number(lines.next(), "free disk bytes")? / (1024 * 1024),
            ))
        }
        os => Err(format!("Resource measurement is not supported on {os}.")),
    }
}

fn parse_number(field: Option<&str>, label: &str) -> Result<u64, String> {
    field
        .and_then(|value| value.trim().parse().ok())
        .ok_or_else(|| format!("Cannot parse {label}."))
}

fn parse_linux_memory(contents: &str) -> Result<(u64, u64), String> {
    let read = |label: &str| {
        let mut words = contents
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .ok_or_else(|| format!("Linux memory information is missing {label}"))?
            .split_whitespace();
        let value = parse_number(words.next(), label)?;
        if words.next() != Some("kB") || words.next().is_some() {
            return Err(format!("Unexpected units for {label}"));
        }
        Ok(value / 1024)
    };
    Ok((read("MemTotal:")?, read("MemAvailable:")?))
}

type ToolChoice<'a> = (&'a str, &'a [&'a str]);

fn probe_tools(target: BuildTarget) -> BTreeMap<String, ToolProbe> {
    let compiler: &[ToolChoice<'_>] = match target {
        BuildTarget::LinuxX8664 => &[("clang", &["--version"])],
        BuildTarget::WindowsX8664 => &[("clang", &["--version"]), ("cl", &[])],
    };
    let candidates: [(&str, &[ToolChoice<'_>]); 7] = [
        ("git", &[("git", &["--version"])]),
        (
            "python",
            &[("python3", &["--version"]), ("python", &["--version"])],
        ),
        ("ninja", &[("ninja", &["--version"])]),
        ("gn", &[("gn", &["--version"])]),
        ("compiler", compiler),
        ("tar", &[("tar", &["--version"])]),
        ("xz", &[("xz", &["--version"])]),
    ];
    candidates
        .into_iter()
        .map(|(name, choices)| (name.to_owned(), probe(choices)))
        .collect()
}

fn probe(choices: &[ToolChoice<'_>]) -> ToolProbe {
    for (program, arguments) in choices {
        let mut command = Command::new(program);
        command.args(*arguments).env("DEPOT_TOOLS_UPDATE", "0");
        if let Ok(output) = bounded_output(&mut command)
            && let Some(line) = output.lines().map(str::trim).find(|line| !line.is_empty())
        {
            return ToolProbe {
                available: true,
                command: (*program).into(),
                version: Some(line.into()),
            };
        }
    }
    ToolProbe {
        available: false,
        command: choices
            .iter()
            .map(|(program, _)| *program)
            .collect::<Vec<_>>()
            .join(" / "),
        version: None,
    }
}

fn bounded_output(command: &mut Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start {program}: {error}"))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let stdout = stdout_reader.join().unwrap_or_default();
                let stderr = stderr_reader.join().unwrap_or_default();
                let bytes = if stdout.is_empty() { &stderr } else { &stdout };
                return Ok(String::from_utf8_lossy(bytes).into_owned());
            }
            Ok(Some(status)) => {
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("{program} exited with {status}."));
            }
            Ok(None) if start.elapsed() < Duration::from_secs(60) => {
                thread::sleep(Duration::from_millis(20))
            }
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(match outcome {
                    Err(error) => format!("Cannot wait for {program}: {error}"),
                    _ => format!("{program} exceeded its 60-second probe limit."),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_total_and_available_not_free() -> Result<(), String> {
        let memory = "MemTotal: 16384000 kB\nMemFree: 1024 kB\nMemAvailable: 8192000 kB\n";
        assert_eq!(parse_linux_memory(memory)?, (16_000, 8_000));
        assert!(parse_linux_memory("MemTotal: 1000 kB").is_err());
        assert!(parse_linux_memory("MemTotal: 1000 kB\nMemAvailable: 900 MB").is_err());
        Ok(())
    }

    #[test]
    fn resource_thresholds_are_inclusive_and_independent() {
        assert!(resource_blockers(8192, 4096, 8192, 4096).is_empty());
        assert_eq!(resource_blockers(8191, 4096, 8192, 4096).len(), 1);
        assert_eq!(resource_blockers(8192, 4095, 8192, 4096).len(), 1);
        assert_eq!(resource_blockers(8191, 4095, 8192, 4096).len(), 2);
        assert!(to_mib(u64::MAX).is_err());
    }

    #[test]
    fn bounded_output_drains_large_pipe_output_without_deadlock() -> Result<(), String> {
        let mut command = if cfg!(windows) {
            let mut cmd = Command::new("cmd");
            cmd.args([
                "/C",
                "for /L %i in (1,1,1000) do @echo 012345678901234567890123456789",
            ]);
            cmd
        } else {
            let mut cmd = Command::new("sh");
            cmd.args([
                "-c",
                "awk 'BEGIN { for (i = 0; i < 1000; i++) print \"012345678901234567890123456789\" }'",
            ]);
            cmd
        };
        let output = bounded_output(&mut command)?;
        assert!(
            output.len() > 16_384,
            "expected >16 KiB output, got {} bytes",
            output.len()
        );
        Ok(())
    }
}
