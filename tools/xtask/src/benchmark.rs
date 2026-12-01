//! Raw, opt-in control-plane and browser timing.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    env::consts,
    fs::{self, File},
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MANIFEST_PATH: &str = "tests/performance/workloads.json";
const NO_ENGINE: &str =
    "Source-built Chromium/Firefox browser binaries are not present in this checkout.";
const OPT_IN: &str = "Pass --measure-control-plane to execute local control-plane timing.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkloadsManifest {
    pub schema_version: u32,
    pub policy: BenchmarkPolicy,
    pub workloads: Vec<WorkloadSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchmarkPolicy {
    pub raw_measurements_only: bool,
    pub promotional_scores_prohibited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkloadSpec {
    pub workload_id: String,
    pub category: String,
    pub engine_family: String,
    pub description: String,
    pub metrics: Vec<String>,
    pub requires_compiled_engine: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchmarkRecord {
    pub workload_id: String,
    pub category: String,
    pub build_mode: String,
    pub host_os: String,
    pub host_arch: String,
    pub engine_family: String,
    pub outcome: String,
    pub raw_measurements: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocker_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<BTreeMap<String, EngineVariantMeasurement>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineVariantMeasurement {
    pub binary_path: String,
    pub binary_sha256: String,
    pub binary_bytes: u64,
    pub startup_ms: f64,
    pub dom_ready_ms: f64,
    pub elapsed_ms: f64,
    pub peak_rss_mib: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchmarkReport {
    pub schema_version: u32,
    pub timestamp_utc: String,
    pub raw_measurements_only: bool,
    pub records: Vec<BenchmarkRecord>,
}

pub fn verify_workloads_manifest(repo_root: &Path) -> Result<usize, String> {
    Ok(load_manifest(repo_root)?.workloads.len())
}

pub fn run_benchmarks(
    repo_root: &Path,
    measure_control_plane: bool,
) -> Result<BenchmarkReport, String> {
    run_benchmarks_with_engines(repo_root, measure_control_plane, None, None, None)
}

pub fn run_benchmarks_with_engines(
    repo_root: &Path,
    measure_control_plane: bool,
    engine: Option<&str>,
    engine_binary: Option<&Path>,
    unmodified_binary: Option<&Path>,
) -> Result<BenchmarkReport, String> {
    if !matches!(engine, None | Some("chromium" | "firefox")) {
        return Err("Expected --engine chromium or firefox.".into());
    }
    if engine.is_none() && (engine_binary.is_some() || unmodified_binary.is_some()) {
        return Err("Specify --engine with browser binary paths.".into());
    }
    let manifest = load_manifest(repo_root)?;
    let records = manifest
        .workloads
        .iter()
        .filter(|workload| !engine_startup_workload(workload) || engine.is_some())
        .map(|workload| {
            let mut record = run_one(repo_root, workload, measure_control_plane);
            if engine_startup_workload(workload) && engine == Some(workload.engine_family.as_str())
            {
                measure_engine_variants(&mut record, engine_binary, unmodified_binary);
            } else if engine.is_some() && workload.requires_compiled_engine {
                record.blocker_reason = Some(if engine_startup_workload(workload) {
                    "This engine was not selected.".into()
                } else {
                    "The headless startup probe does not measure this workload.".into()
                });
            }
            record
        })
        .collect();
    Ok(BenchmarkReport {
        schema_version: 1,
        timestamp_utc: jiff::Timestamp::now().to_string(),
        raw_measurements_only: true,
        records,
    })
}

fn load_manifest(repo_root: &Path) -> Result<WorkloadsManifest, String> {
    let manifest = read_json(repo_root, MANIFEST_PATH)?;
    validate(&manifest)?;
    Ok(manifest)
}

fn validate(manifest: &WorkloadsManifest) -> Result<(), String> {
    if manifest.schema_version != 1
        || !manifest.policy.raw_measurements_only
        || !manifest.policy.promotional_scores_prohibited
        || manifest.workloads.is_empty()
    {
        return Err("Benchmark manifest must use schema version 1, declare raw-only measurements, and contain workloads.".into());
    }
    let mut ids = BTreeSet::new();
    for workload in &manifest.workloads {
        let id = workload.workload_id.as_str();
        if !id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }) || !ids.insert(id)
        {
            return Err(format!("Invalid or duplicate workload ID: {id:?}."));
        }
        if !matches!(
            workload.category.as_str(),
            "control_plane" | "engine_comparison"
        ) || !matches!(
            workload.engine_family.as_str(),
            "control_plane" | "chromium" | "firefox" | "chromium_and_firefox"
        ) {
            return Err(format!(
                "{id}: Invalid benchmark category or engine family."
            ));
        }
        if workload.category == "engine_comparison" && !workload.requires_compiled_engine {
            return Err(format!(
                "{id}: Engine comparisons require a compiled engine."
            ));
        }
        if workload.metrics.is_empty()
            || workload.metrics.iter().any(|metric| {
                let normalized = metric.to_ascii_lowercase();
                normalized.trim().is_empty()
                    || normalized.contains("score")
                    || normalized.contains("rating")
            })
        {
            return Err(format!(
                "{id}: Expected non-blank raw metrics without scores or ratings."
            ));
        }
    }
    Ok(())
}

fn run_one(root: &Path, workload: &WorkloadSpec, measure: bool) -> BenchmarkRecord {
    let mut record = BenchmarkRecord {
        workload_id: workload.workload_id.clone(),
        category: workload.category.clone(),
        build_mode: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
        .into(),
        host_os: consts::OS.into(),
        host_arch: consts::ARCH.into(),
        engine_family: workload.engine_family.clone(),
        outcome: "NOT_RUN".into(),
        raw_measurements: BTreeMap::new(),
        blocker_reason: None,
        variants: None,
    };
    let skipped = if workload.requires_compiled_engine {
        Some(NO_ENGINE)
    } else if !measure {
        Some(OPT_IN)
    } else {
        None
    };
    if let Some(reason) = skipped {
        record.blocker_reason = Some(reason.into());
        return record;
    }

    let start = Instant::now();
    let items = match workload.workload_id.as_str() {
        "control-plane-conformance-verify" => {
            crate::conformance::verify_bundle(root).map(|bundle| bundle.files.len())
        }
        "control-plane-schema-export" => Ok(core_contracts::export_schemas().len()),
        "control-plane-catalog-and-theme-parse" => parse_catalog_and_theme(root),
        _ => {
            record.blocker_reason =
                Some("No timing operation is registered for this workload.".into());
            return record;
        }
    };
    let elapsed = start.elapsed();
    match items {
        Ok(count) => {
            let micros = elapsed.as_secs_f64() * 1_000_000.0;
            record.outcome = "PASS".into();
            record.raw_measurements = BTreeMap::from([
                ("elapsed_us".into(), json!(micros)),
                ("elapsed_ms".into(), json!(micros / 1000.0)),
                ("item_count".into(), json!(count)),
            ]);
        }
        Err(reason) => {
            record.outcome = "BLOCKED".into();
            record.blocker_reason = Some(reason);
        }
    }
    record
}

fn engine_startup_workload(workload: &WorkloadSpec) -> bool {
    matches!(
        workload.workload_id.as_str(),
        "chromium-headless-startup" | "firefox-headless-startup"
    )
}

fn measure_engine_variants(
    record: &mut BenchmarkRecord,
    numera: Option<&Path>,
    unmodified: Option<&Path>,
) {
    let mut variants = BTreeMap::new();
    let mut blockers = Vec::new();
    for (name, path) in [("numera", numera), ("unmodified", unmodified)] {
        match path.map(|path| measure_engine(&record.engine_family, path)) {
            Some(Ok(measurement)) => {
                variants.insert(name.into(), measurement);
            }
            Some(Err(reason)) => blockers.push(format!("{name}: {reason}")),
            None => blockers.push(format!("{name}: no browser binary supplied")),
        }
    }
    record.variants = (!variants.is_empty()).then_some(variants);
    if blockers.is_empty() {
        record.outcome = "PASS".into();
        record.blocker_reason = None;
    } else {
        record.outcome = "BLOCKED".into();
        record.blocker_reason = Some(blockers.join("; "));
    }
}

fn measure_engine(engine: &str, path: &Path) -> Result<EngineVariantMeasurement, String> {
    let binary = path
        .canonicalize()
        .map_err(|error| format!("Cannot resolve browser binary: {error}"))?;
    let (binary_bytes, binary_sha256) =
        binary_digest(&binary).map_err(|error| format!("Cannot read browser binary: {error}"))?;
    let temp =
        tempfile::tempdir().map_err(|error| format!("Cannot create clean profile: {error}"))?;
    let profile = temp.path().join("profile");
    fs::create_dir(&profile).map_err(|error| format!("Cannot create clean profile: {error}"))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| format!("Cannot bind benchmark fixture: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let url = format!(
        "http://{}/",
        listener.local_addr().map_err(|error| error.to_string())?
    );

    let mut command = Command::new(&binary);
    command.arg("--headless");
    if engine == "chromium" {
        let mut user_dir = std::ffi::OsString::from("--user-data-dir=");
        user_dir.push(&profile);
        command.args(["--dump-dom", "--no-first-run", "--no-default-browser-check"]);
        command.arg(user_dir);
    } else {
        command
            .args(["--no-remote", "--profile"])
            .arg(profile)
            .arg("--screenshot")
            .arg(temp.path().join("fixture.png"));
    }
    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let start = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|error| format!("Cannot start browser: {error}"))?;
    let result = watch_engine(&mut child, &listener, start);
    if result.is_err() {
        stop_engine(&mut child);
    }
    let (startup, dom_ready, peak_rss_mib) = result?;
    Ok(EngineVariantMeasurement {
        binary_path: binary.to_string_lossy().into_owned(),
        binary_sha256,
        binary_bytes,
        startup_ms: startup.as_secs_f64() * 1000.0,
        dom_ready_ms: dom_ready.as_secs_f64() * 1000.0,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        peak_rss_mib,
    })
}

fn binary_digest(path: &Path) -> io::Result<(u64, String)> {
    let metadata = path.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file.",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "File is not executable.",
            ));
        }
    }
    let mut reader = io::BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    while let data @ [_, ..] = reader.fill_buf()? {
        hasher.update(data);
        let length = data.len();
        reader.consume(length);
    }
    Ok((metadata.len(), hex::encode(hasher.finalize())))
}

const DOM_FIXTURE: &str = "<!doctype html><title>Numera benchmark</title><h1>Headless probe</h1><script>document.addEventListener('DOMContentLoaded',()=>{const request=new XMLHttpRequest();request.open('GET','/ready',false);request.send();});</script>";

fn fixture_request(listener: &TcpListener) -> io::Result<Option<&'static str>> {
    let mut stream = match listener.accept() {
        Ok((stream, _)) => stream,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
        Err(error) => return Err(error),
    };
    stream.set_read_timeout(Some(Duration::from_millis(100)))?;
    stream.set_write_timeout(Some(Duration::from_millis(100)))?;
    let mut line = String::new();
    let mut reader = io::BufReader::new(&mut stream).take(8192);
    if reader.read_line(&mut line).is_err() || !line.ends_with('\n') {
        return Ok(None);
    }
    let mut words = line.split_ascii_whitespace();
    let (path, body) = match (words.next(), words.next()) {
        (Some("GET"), Some("/")) => (Some("/"), DOM_FIXTURE),
        (Some("GET"), Some("/ready")) => (Some("/ready"), ""),
        _ => (None, ""),
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(path)
}

fn watch_engine(
    child: &mut Child,
    listener: &TcpListener,
    start: Instant,
) -> Result<(Duration, Duration, Option<f64>), String> {
    let mut startup = None;
    let mut dom_ready = None;
    let mut peak: Option<f64> = None;
    loop {
        if start.elapsed() >= Duration::from_secs(30) {
            return Err("Headless browser timed out after 30 seconds.".into());
        }
        match fixture_request(listener)
            .map_err(|error| format!("Browser fixture failed: {error}"))?
        {
            Some("/") => {
                startup.get_or_insert_with(|| start.elapsed());
            }
            Some("/ready") if startup.is_some() => {
                dom_ready.get_or_insert_with(|| start.elapsed());
            }
            _ => {}
        }
        if let Some(rss) = process_peak_rss(child.id()) {
            peak = Some(peak.map_or(rss, |seen| seen.max(rss)));
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return match (status.success(), startup, dom_ready) {
                (true, Some(startup), Some(dom_ready)) => Ok((startup, dom_ready, peak)),
                (true, _, _) => Err(
                    "Process exited without loading the browser fixture and reaching DOM ready."
                        .into(),
                ),
                (false, _, _) => Err(format!("Headless browser exited with {status}.")),
            };
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn stop_engine(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(target_os = "linux")]
fn process_peak_rss(pid: u32) -> Option<f64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let value = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    let kib = value.split_ascii_whitespace().next()?.parse::<u64>().ok()?;
    (kib > 0).then_some(kib as f64 / 1024.0)
}

#[cfg(not(target_os = "linux"))]
fn process_peak_rss(_pid: u32) -> Option<f64> {
    None
}

fn parse_catalog_and_theme(root: &Path) -> Result<usize, String> {
    let _: Value = read_json(root, "devices/catalog-v1.json")?;
    let _: Value = read_json(root, "contracts/ncb-2/theme-tokens-v1.json")?;
    Ok(2)
}

fn read_json<T: serde::de::DeserializeOwned>(root: &Path, relative: &str) -> Result<T, String> {
    let path = root.join(relative);
    let bytes = fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|err| format!("{}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workload() -> WorkloadSpec {
        WorkloadSpec {
            workload_id: "control-plane-schema-export".into(),
            category: "control_plane".into(),
            engine_family: "control_plane".into(),
            description: "Export contract schemas.".into(),
            metrics: vec!["elapsed_us".into()],
            requires_compiled_engine: false,
        }
    }

    #[test]
    fn manifest_rejects_scores_and_uncompiled_comparisons() -> Result<(), String> {
        let mut manifest = WorkloadsManifest {
            schema_version: 1,
            policy: BenchmarkPolicy {
                raw_measurements_only: true,
                promotional_scores_prohibited: true,
            },
            workloads: vec![workload()],
        };
        validate(&manifest)?;
        for metric in ["FinalScore", "Rating"] {
            manifest.workloads[0].metrics.push(metric.into());
            assert!(validate(&manifest).is_err());
            manifest.workloads[0] = workload();
        }
        manifest.workloads[0].category = "engine_comparison".into();
        assert!(validate(&manifest).is_err());
        Ok(())
    }

    #[test]
    fn control_plane_measurement_is_opt_in_and_native_workloads_stay_unrun() {
        let root = Path::new(".");
        let mut workload = workload();
        let skipped = run_one(root, &workload, false);
        assert_eq!(skipped.outcome, "NOT_RUN");
        assert_eq!(skipped.blocker_reason.as_deref(), Some(OPT_IN));
        assert!(skipped.raw_measurements.is_empty());
        let measured = run_one(root, &workload, true);
        assert_eq!(measured.outcome, "PASS");
        assert!(measured.blocker_reason.is_none());
        assert!(
            measured
                .raw_measurements
                .get("elapsed_us")
                .and_then(Value::as_f64)
                .is_some_and(|time| time >= 0.0)
        );
        assert!(
            measured
                .raw_measurements
                .get("item_count")
                .and_then(Value::as_u64)
                .is_some_and(|count| count > 0)
        );
        workload.requires_compiled_engine = true;
        let native = run_one(root, &workload, true);
        assert_eq!(native.outcome, "NOT_RUN");
        assert_eq!(native.blocker_reason.as_deref(), Some(NO_ENGINE));
        assert!(native.raw_measurements.is_empty());
    }

    fn repo_root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    #[test]
    fn legacy_entrypoint_omits_variant_fields_and_keeps_workload_ids() -> Result<(), String> {
        let legacy = run_benchmarks(repo_root(), false)?;
        assert_eq!(legacy.records.len(), 9);
        for record in legacy.records {
            let row = serde_json::to_value(record).map_err(|error| error.to_string())?;
            assert!(row.get("variants").is_none());
        }
        Ok(())
    }

    #[test]
    fn unsuccessful_engine_probe_cannot_supply_raw_evidence() -> Result<(), String> {
        let root = repo_root();
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let missing = temp.path().join("missing-browser");
        #[cfg(unix)]
        let non_browser = Path::new("/bin/true");
        #[cfg(not(unix))]
        let non_browser = missing.as_path();
        let report =
            run_benchmarks_with_engines(root, false, Some("chromium"), Some(non_browser), None)?;
        let record = report
            .records
            .iter()
            .find(|row| row.workload_id == "chromium-headless-startup")
            .ok_or("Missing Chromium startup record.")?;
        assert_eq!(record.outcome, "BLOCKED");
        assert!(record.variants.is_none());
        assert!(record.raw_measurements.is_empty());
        assert!(record.blocker_reason.is_some());
        assert!(measure_engine("chromium", &missing).is_err());
        Ok(())
    }
}
