//! Raw, opt-in control-plane timing; native workloads remain unrun.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    env::consts,
    fs,
    path::Path,
    time::Instant,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
    let manifest = load_manifest(repo_root)?;
    let records = manifest
        .workloads
        .iter()
        .map(|workload| run_one(repo_root, workload, measure_control_plane))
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
        manifest.workloads[0].metrics.push("FinalScore".into());
        assert!(validate(&manifest).is_err());
        manifest.workloads[0] = workload();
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
}
