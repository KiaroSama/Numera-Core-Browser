//! Structural and evidence checks for the release acceptance ledger.
#![forbid(unsafe_code)]

use std::{collections::BTreeSet, fs, path::Path};

use serde::{Deserialize, Serialize};

const REPOSITORY: &str = "KiaroSama/Numera-Core-Browser";
const PHASES: [&str; 11] = [
    "G01", "G02", "G03", "G04", "G05", "G06", "G07", "G08", "G09", "G10", "G11",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceMatrix {
    pub schema_version: u32,
    pub generated_utc: String,
    pub repository: String,
    pub records: Vec<AcceptanceRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceRecord {
    pub requirement_id: String,
    pub phase: String,
    pub commit_sha: String,
    pub package_digest: String,
    pub host: String,
    pub engine: String,
    pub device_mode: String,
    pub transport: String,
    pub outcome: String,
    pub evidence: Vec<String>,
    #[serde(default)]
    pub blocker_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceSummary {
    pub schema_version: u32,
    pub repository: String,
    pub total: usize,
    pub pass: usize,
    pub fail: usize,
    pub blocked: usize,
    pub not_run: usize,
    pub report_synced: bool,
}

pub fn verify_acceptance_matrix(repo_root: &Path) -> Result<AcceptanceSummary, String> {
    let matrix_path = repo_root.join("docs/acceptance/matrix.json");
    let report_path = repo_root.join("docs/acceptance/report.md");
    let matrix =
        fs::read(&matrix_path).map_err(|err| format!("{}: {err}", matrix_path.display()))?;
    let matrix = serde_json::from_slice(&matrix)
        .map_err(|err| format!("{}: {err}", matrix_path.display()))?;
    let report = fs::read_to_string(&report_path)
        .map_err(|err| format!("{}: {err}", report_path.display()))?;
    validate(&matrix, &report)
}

fn validate(matrix: &AcceptanceMatrix, report: &str) -> Result<AcceptanceSummary, String> {
    if matrix.schema_version != 1 || matrix.repository != REPOSITORY || matrix.records.is_empty() {
        return Err("Acceptance matrix must identify this repository, use schema version 1, and contain records.".into());
    }
    if report.trim().is_empty() {
        return Err("Acceptance report is empty.".into());
    }
    let report_words: BTreeSet<_> = report
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '_'))
        .collect();
    let mut ids = BTreeSet::new();
    let mut summary = AcceptanceSummary {
        schema_version: matrix.schema_version,
        repository: matrix.repository.clone(),
        total: matrix.records.len(),
        pass: 0,
        fail: 0,
        blocked: 0,
        not_run: 0,
        report_synced: true,
    };
    for record in &matrix.records {
        let id = record.requirement_id.as_str();
        if id.trim().is_empty() || !ids.insert(id) {
            return Err(format!(
                "Blank or duplicate acceptance requirement ID: {id:?}."
            ));
        }
        validate_record(record).map_err(|reason| format!("{id}: {reason}"))?;
        if !report_words.contains(id) {
            return Err(format!("Acceptance report is missing requirement {id}."));
        }
        match record.outcome.as_str() {
            "PASS" => summary.pass += 1,
            "FAIL" => summary.fail += 1,
            "BLOCKED" => summary.blocked += 1,
            "NOT_RUN" => summary.not_run += 1,
            _ => return Err(format!("{id}: Invalid outcome.")),
        }
    }
    Ok(summary)
}

fn validate_record(record: &AcceptanceRecord) -> Result<(), &'static str> {
    if !PHASES.contains(&record.phase.as_str()) {
        return Err("Invalid phase.");
    }
    if !matches!(
        record.host.as_str(),
        "windows_x86_64"
            | "linux_x86_64"
            | "windows_and_linux_x86_64"
            | "windows_and_linux_x86_64_and_arm64"
    ) {
        return Err("Invalid host.");
    }
    if !matches!(
        record.engine.as_str(),
        "control_plane" | "chromium" | "firefox" | "chromium_and_firefox"
    ) {
        return Err("Invalid engine.");
    }
    if !matches!(
        record.device_mode.as_str(),
        "desktop" | "mobile_android" | "mobile_ios_sim" | "all" | "not_applicable"
    ) {
        return Err("Invalid device mode.");
    }
    if !matches!(
        record.transport.as_str(),
        "ncb2_ipc" | "cdp" | "webdriver_bidi" | "cli_gui" | "github_actions" | "not_applicable"
    ) {
        return Err("Invalid transport.");
    }
    if record.package_digest != "not_built"
        && !record
            .package_digest
            .strip_prefix("sha256:")
            .is_some_and(|value| value.len() == 64 && lower_hex(value))
    {
        return Err("Invalid package digest.");
    }
    let waiting = matches!(record.outcome.as_str(), "BLOCKED" | "NOT_RUN");
    let commit = record.commit_sha.as_str();
    let commit_bound = (7..=40).contains(&commit.len()) && lower_hex(commit);
    if !(commit_bound || waiting && commit == "pending-release") {
        return Err("Invalid commit SHA for this outcome.");
    }
    if waiting
        && record
            .blocker_reason
            .as_deref()
            .is_none_or(|reason| reason.trim().is_empty())
    {
        return Err("A blocked or unrun requirement needs a blocker reason.");
    }
    if record.outcome == "PASS" {
        if record.blocker_reason.is_some()
            || record.evidence.is_empty()
            || record.evidence.iter().any(|item| item.trim().is_empty())
        {
            return Err("A passing requirement needs non-blank evidence and no blocker reason.");
        }
        if record.package_digest == "not_built"
            && ["binary-acceptance", "signed-release", "authenticode"]
                .into_iter()
                .any(|scope| record.requirement_id.contains(scope))
        {
            return Err("A passing package requirement needs a package digest.");
        }
    }
    Ok(())
}

fn lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> AcceptanceMatrix {
        AcceptanceMatrix {
            schema_version: 1,
            generated_utc: "2026-11-29T00:00:00Z".into(),
            repository: REPOSITORY.into(),
            records: vec![AcceptanceRecord {
                requirement_id: "G01.contracts".into(),
                phase: "G01".into(),
                commit_sha: "0123abc".into(),
                package_digest: "not_built".into(),
                host: "windows_and_linux_x86_64".into(),
                engine: "control_plane".into(),
                device_mode: "not_applicable".into(),
                transport: "ncb2_ipc".into(),
                outcome: "PASS".into(),
                evidence: vec!["xtask contracts-check".into()],
                blocker_reason: None,
            }],
        }
    }

    #[test]
    fn validates_matrix_and_report_coverage() -> Result<(), String> {
        let matrix = fixture();
        let summary = validate(&matrix, "| `G01.contracts` | PASS |")?;
        assert_eq!(
            (
                summary.total,
                summary.pass,
                summary.fail,
                summary.blocked,
                summary.not_run
            ),
            (1, 1, 0, 0, 0)
        );
        assert!(summary.report_synced);
        assert!(validate(&matrix, "`G01.contracts-extra`").is_err());
        Ok(())
    }

    #[test]
    fn pass_requires_evidence_and_a_commit_sha() {
        let mut matrix = fixture();
        matrix.records[0].evidence.clear();
        assert!(validate(&matrix, "`G01.contracts`").is_err());
        matrix.records[0].evidence.push("verified fixture".into());
        matrix.records[0].commit_sha = "pending-release".into();
        assert!(validate(&matrix, "`G01.contracts`").is_err());
    }

    #[test]
    fn blocked_requires_a_reason() -> Result<(), String> {
        let mut matrix = fixture();
        let row = &mut matrix.records[0];
        row.outcome = "BLOCKED".into();
        row.commit_sha = "pending-release".into();
        assert!(validate(&matrix, "`G01.contracts`").is_err());
        matrix.records[0].blocker_reason = Some("Awaiting external evidence.".into());
        assert_eq!(validate(&matrix, "`G01.contracts`")?.blocked, 1);
        Ok(())
    }
}
