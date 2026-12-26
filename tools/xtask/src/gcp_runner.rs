//! Pure-Rust Google Cloud Spot runner planner, risk filter, and budget ledger.
#![forbid(unsafe_code)]
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Enforced default limits for Numera Core Browser Spot builds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyLimits {
    pub max_hourly_usd: f64,
    pub max_total_usd: f64,
    pub max_wall_seconds: u64,
    pub min_complete_days: usize,
    pub max_full_mean_rate: f64,
    pub max_recent7_mean_rate: f64,
    pub max_recent7_peak_rate: f64,
    pub min_obtainability: f64,
    pub min_estimated_uptime_s: u64,
    pub max_vcpus_quota: u32,
}

impl Default for PolicyLimits {
    fn default() -> Self {
        Self {
            max_hourly_usd: 3.00,
            max_total_usd: 25.00,
            max_wall_seconds: 5 * 3600,
            min_complete_days: 27,
            max_full_mean_rate: 0.05,
            max_recent7_mean_rate: 0.05,
            max_recent7_peak_rate: 0.15,
            min_obtainability: 0.70,
            min_estimated_uptime_s: 3600,
            max_vcpus_quota: 12,
        }
    }
}

/// One candidate zone + machine type evaluated in a global scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpotCandidate {
    pub region: String,
    pub zone: String,
    pub machine_type: String,
    pub vcpus: u32,
    pub hourly_usd: f64,
    pub complete_days: usize,
    pub mean_30d: f64,
    pub mean_7d: f64,
    pub peak_7d: f64,
    pub obtainability: f64,
    pub estimated_uptime_s: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RejectReason {
    ExceedsVcpuQuota,
    ExceedsHourlyCap,
    InsufficientHistory,
    ExcessiveFullMeanRisk,
    ExcessiveRecentMeanRisk,
    ExcessiveRecentPeakRisk,
    LowObtainability,
    ShortEstimatedUptime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionResult {
    pub selected: Option<SpotCandidate>,
    pub rejected: Vec<(String, RejectReason)>,
}

/// Decode Google Cloud `Money` (`units` + `nanos / 1_000_000_000`) accurately.
pub fn decode_money_usd(units: i64, nanos: i64) -> Option<f64> {
    if units < 0 || !(0..1_000_000_000).contains(&nanos) {
        return None;
    }
    Some(units as f64 + (nanos as f64 / 1_000_000_000.0))
}

/// Apply all hard compatibility, quota, risk, and live capacity filters before sorting by cost.
pub fn select_cheapest_spot(
    candidates: &[SpotCandidate],
    limits: &PolicyLimits,
    remaining_budget_usd: f64,
    estimated_hours: f64,
) -> SelectionResult {
    let mut survivors: Vec<SpotCandidate> = Vec::new();
    let mut rejected = Vec::new();

    for c in candidates {
        let key = format!("{}/{}", c.zone, c.machine_type);
        if c.vcpus > limits.max_vcpus_quota {
            rejected.push((key, RejectReason::ExceedsVcpuQuota));
        } else if !c.hourly_usd.is_finite()
            || c.hourly_usd <= 0.0
            || c.hourly_usd > limits.max_hourly_usd
            || c.hourly_usd * estimated_hours > remaining_budget_usd
        {
            rejected.push((key, RejectReason::ExceedsHourlyCap));
        } else if c.complete_days < limits.min_complete_days {
            rejected.push((key, RejectReason::InsufficientHistory));
        } else if c.mean_30d > limits.max_full_mean_rate {
            rejected.push((key, RejectReason::ExcessiveFullMeanRisk));
        } else if c.mean_7d > limits.max_recent7_mean_rate {
            rejected.push((key, RejectReason::ExcessiveRecentMeanRisk));
        } else if c.peak_7d > limits.max_recent7_peak_rate {
            rejected.push((key, RejectReason::ExcessiveRecentPeakRisk));
        } else if c.obtainability < limits.min_obtainability {
            rejected.push((key, RejectReason::LowObtainability));
        } else if c.estimated_uptime_s < limits.min_estimated_uptime_s {
            rejected.push((key, RejectReason::ShortEstimatedUptime));
        } else {
            survivors.push(c.clone());
        }
    }

    survivors.sort_by(|a, b| {
        a.hourly_usd
            .total_cmp(&b.hourly_usd)
            .then_with(|| a.mean_7d.total_cmp(&b.mean_7d))
            .then_with(|| a.mean_30d.total_cmp(&b.mean_30d))
            .then_with(|| b.complete_days.cmp(&a.complete_days))
            .then_with(|| b.obtainability.total_cmp(&a.obtainability))
            .then_with(|| b.estimated_uptime_s.cmp(&a.estimated_uptime_s))
            .then_with(|| a.region.cmp(&b.region))
            .then_with(|| a.zone.cmp(&b.zone))
            .then_with(|| a.machine_type.cmp(&b.machine_type))
    });

    SelectionResult {
        selected: survivors.into_iter().next(),
        rejected,
    }
}

/// Expand run-length-encoded `capacityHistory` intervals into daily preemption rates,
/// excluding any trailing interval whose `end_s` is still in the future (incomplete today).
pub fn expand_preemption_intervals(intervals: &[(i64, i64, f64)], now_epoch_s: i64) -> Vec<f64> {
    let mut expanded = Vec::new();
    for &(start_s, end_s, rate) in intervals {
        if end_s <= start_s || end_s > now_epoch_s {
            continue;
        }
        let days = ((end_s - start_s + 43_200) / 86_400).max(1) as usize;
        for _ in 0..days {
            expanded.push(rate);
        }
    }
    expanded
}

/// Redact bearer tokens, JIT configs, and signed query strings from logs.
pub fn redact_sensitive(input: &str) -> String {
    if input.contains("jitconfig")
        || input.contains("Bearer ")
        || input.contains("X-Goog-Signature")
    {
        return "[REDACTED]".to_owned();
    }
    input.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(
        zone: &str,
        hourly_usd: f64,
        mean_30d: f64,
        mean_7d: f64,
        peak_7d: f64,
        obtainability: f64,
    ) -> SpotCandidate {
        SpotCandidate {
            region: zone.rsplit_once('-').map_or(zone, |(r, _)| r).to_owned(),
            zone: zone.to_owned(),
            machine_type: "n2-standard-8".to_owned(),
            vcpus: 8,
            hourly_usd,
            complete_days: 30,
            mean_30d,
            mean_7d,
            peak_7d,
            obtainability,
            estimated_uptime_s: 3600,
        }
    }

    #[test]
    fn synthetic_abcd_decision_matrix_selects_c_then_d_then_none() {
        let limits = PolicyLimits::default();
        let a = cand("us-east1-a", 0.40, 0.08, 0.09, 0.12, 0.90);
        let b = cand("us-east1-b", 0.48, 0.02, 0.02, 0.04, 0.60);
        let c = cand("us-central1-a", 0.51, 0.03, 0.03, 0.06, 0.80);
        let d = cand("europe-west4-a", 0.54, 0.01, 0.01, 0.02, 0.90);

        let res1 = select_cheapest_spot(
            &[a.clone(), b.clone(), c.clone(), d.clone()],
            &limits,
            25.0,
            4.0,
        );
        assert_eq!(
            res1.selected.as_ref().map(|s| s.zone.as_str()),
            Some("us-central1-a")
        );
        assert!(res1.rejected.iter().any(
            |(k, r)| k.starts_with("us-east1-a/") && *r == RejectReason::ExcessiveFullMeanRisk
        ));
        assert!(
            res1.rejected
                .iter()
                .any(|(k, r)| k.starts_with("us-east1-b/") && *r == RejectReason::LowObtainability)
        );

        // C drops below capacity threshold -> D wins.
        let mut c_low = c;
        c_low.obtainability = 0.60;
        let res2 = select_cheapest_spot(
            &[a.clone(), b.clone(), c_low.clone(), d.clone()],
            &limits,
            25.0,
            4.0,
        );
        assert_eq!(
            res2.selected.as_ref().map(|s| s.zone.as_str()),
            Some("europe-west4-a")
        );

        // D loses recent history coverage -> provision nothing.
        let mut d_sparse = d;
        d_sparse.complete_days = 10;
        let res3 = select_cheapest_spot(&[a, b, c_low, d_sparse], &limits, 25.0, 4.0);
        assert!(res3.selected.is_none());
    }

    #[test]
    fn expand_preemption_intervals_unpacks_multiday_runs_and_skips_incomplete_today() {
        let day = 86_400_i64;
        let now = 100 * day;
        let intervals = [
            (70 * day, 73 * day, 0.0),   // 3 days
            (73 * day, 74 * day, 0.02),  // 1 day
            (74 * day, 100 * day, 0.0),  // 26 days
            (100 * day, 101 * day, 0.9), // incomplete trailing day -> excluded
        ];
        let expanded = expand_preemption_intervals(&intervals, now);
        assert_eq!(expanded.len(), 30);
        assert_eq!(expanded[3], 0.02);
        assert!(expanded.iter().all(|&r| r < 0.5));
    }

    #[test]
    fn money_decoding_quota_filter_and_redaction_work() {
        assert_eq!(decode_money_usd(0, 150_300_000), Some(0.1503));
        assert_eq!(decode_money_usd(-1, 0), None);
        assert_eq!(decode_money_usd(1, 1_000_000_000), None);
        assert_eq!(
            redact_sensitive("Authorization: Bearer secret"),
            "[REDACTED]"
        );
        assert_eq!(redact_sensitive("safe status ok"), "safe status ok");

        let mut big = cand("us-central1-a", 0.50, 0.01, 0.01, 0.02, 0.90);
        big.vcpus = 16;
        let res = select_cheapest_spot(&[big], &PolicyLimits::default(), 25.0, 4.0);
        assert_eq!(
            res.rejected.first().map(|(_, r)| r),
            Some(&RejectReason::ExceedsVcpuQuota)
        );
    }
}
