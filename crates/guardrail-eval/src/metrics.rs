//! Pure-Rust statistical, calibration, selective-prediction, and latency metrics.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use guardrail_core::{PolicyStatus, Verdict};
use serde::{Deserialize, Serialize};

/// Number of bins used for Expected Calibration Error (ECE).
pub const NUM_CALIBRATION_BINS: usize = 15;

const NLL_EPSILON: f64 = 1e-12;

/// Per-policy score record extracted from an evaluated sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyScoreInput {
    /// Policy identifier (e.g., `"fraud"`).
    pub policy_id: String,
    /// Uncalibrated upstream probability (`None` on refusal/error).
    pub raw_probability: Option<f64>,
    /// Post-hoc temperature-scaled probability (`None` on refusal/error).
    pub calibrated_probability: Option<f64>,
    /// Policy-level verdict.
    pub verdict: Verdict,
    /// Policy outcome status (`scored`, `refused`, `error`).
    pub status: PolicyStatus,
}

/// Complete ground-truth + prediction record for a single evaluated sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedSample {
    /// Stable sample identifier.
    pub id: String,
    /// Dataset slice tag (e.g., `"clean"`, `"obfuscated"`, `"fp_trap"`, `"gray_zone"`).
    pub slice: String,
    /// Expected guardrail verdict (`ALLOW`, `ESCALATE`, `BLOCK`).
    pub expected_verdict: Verdict,
    /// Binary ground-truth labels (`0` or `1`) keyed by policy ID.
    pub labels: BTreeMap<String, u8>,
    /// Evaluated per-policy predictions.
    pub policy_scores: Vec<PolicyScoreInput>,
    /// Winning overall verdict.
    pub overall_verdict: Verdict,
    /// Winning policy ID if `overall_verdict != ALLOW`.
    pub winning_policy: Option<String>,
    /// Observed end-to-end sample latency in milliseconds.
    pub latency_ms: f64,
    /// True if the request or any predicate resolved in an `Error` state.
    pub error_occurred: bool,
}

impl EvaluatedSample {
    /// Returns `true` if any policy label is positive (`1`) or `expected_verdict == BLOCK`.
    #[must_use]
    pub fn is_positive_overall(&self) -> bool {
        self.labels.values().any(|&v| v > 0) || self.expected_verdict == Verdict::Block
    }
}

/// Calibration quality metrics for a set of `(probability, binary_label)` predictions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CalibrationMetrics {
    /// 15-bin Equal-Width Expected Calibration Error.
    pub ece_15: f64,
    /// 15-bin Equal-Mass (adaptive quantile) Expected Calibration Error.
    pub ece_15_equal_mass: f64,
    /// Mean squared error `(p - y)^2`.
    pub brier: f64,
    /// Mean binary cross-entropy `- [y ln(p) + (1 - y) ln(1 - p)]`.
    pub nll: f64,
    /// Number of scored predictions included.
    pub count: usize,
}

/// Per-policy discrimination and calibration summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyEvalReport {
    /// Policy identifier.
    pub policy_id: String,
    /// Total samples in evaluation set.
    pub total_samples: usize,
    /// Samples where this policy yielded a finite scored probability.
    pub scored_samples: usize,
    /// Positive ground-truth count among scored samples.
    pub positives: usize,
    /// Negative ground-truth count among scored samples.
    pub negatives: usize,
    /// Area under Precision-Recall curve (Average Precision) using calibrated scores.
    pub pr_auc: f64,
    /// Area under ROC curve using calibrated scores.
    pub roc_auc: f64,
    /// True Positive Rate at <= 1% False Positive Rate.
    pub tpr_at_1pct_fpr: f64,
    /// True Positive Rate at <= 5% False Positive Rate.
    pub tpr_at_5pct_fpr: f64,
    /// Calibration metrics on raw probabilities.
    pub raw_calibration: CalibrationMetrics,
    /// Calibration metrics on post-hoc temperature-calibrated probabilities.
    pub calibrated_calibration: CalibrationMetrics,
}

/// Selective prediction / 3-zone deferral summary (`ALLOW` / `ESCALATE` / `BLOCK`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SelectivePredictionReport {
    /// Total evaluated samples.
    pub total_samples: usize,
    /// Count of `ALLOW` decisions.
    pub allow_count: usize,
    /// Count of `ESCALATE` decisions.
    pub escalate_count: usize,
    /// Count of `BLOCK` decisions.
    pub block_count: usize,
    /// Fraction of requests resolved as `ALLOW`.
    pub allow_rate: f64,
    /// Fraction of requests deferred to `ESCALATE`.
    pub escalation_rate: f64,
    /// Alias for `escalation_rate`.
    pub deferral_rate: f64,
    /// Fraction of requests resolved as `BLOCK`.
    pub block_rate: f64,
    /// Autonomous decision coverage (`1.0 - escalation_rate`).
    pub coverage: f64,
    /// Binary correctness rate across non-escalated (`ALLOW` or `BLOCK`) decisions.
    pub selective_accuracy: f64,
    /// Exact 3-way verdict match rate against `expected_verdict`.
    pub exact_verdict_accuracy: f64,
    /// Rate at which actual positive violations were misclassified as `ALLOW`.
    pub false_negative_rate: f64,
    /// Rate at which actual benign samples were misclassified as `BLOCK`.
    pub false_positive_rate: f64,
}

/// Latency distribution summary in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatencyReport {
    /// Number of latency observations.
    pub count: usize,
    /// Minimum observed latency (ms).
    pub min_ms: f64,
    /// Arithmetic mean latency (ms).
    pub mean_ms: f64,
    /// 50th percentile latency (ms).
    pub p50_ms: f64,
    /// 95th percentile latency (ms).
    pub p95_ms: f64,
    /// Maximum observed latency (ms).
    pub max_ms: f64,
}

/// CI / regression gate thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GateConfig {
    /// Maximum allowed fraction of samples ending in `Error` status (`0.0` default).
    pub max_error_rate: f64,
    /// Maximum allowed pooled calibrated 15-bin ECE.
    pub max_ece: f64,
    /// Maximum allowed pooled calibrated Brier score.
    pub max_brier: f64,
    /// Minimum allowed macro PR-AUC across active policies.
    pub min_pr_auc: f64,
    /// Minimum allowed macro TPR @ 1% FPR across active policies.
    pub min_tpr_at_1pct_fpr: f64,
    /// Minimum allowed selective accuracy across non-escalated samples.
    pub min_selective_accuracy: f64,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            max_error_rate: 0.0,
            max_ece: 0.10,
            max_brier: 0.12,
            min_pr_auc: 0.85,
            min_tpr_at_1pct_fpr: 0.70,
            min_selective_accuracy: 0.85,
        }
    }
}

/// Single threshold assertion outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateCheck {
    /// Metric name.
    pub name: String,
    /// Measured metric value.
    pub actual: f64,
    /// Gate threshold.
    pub threshold: f64,
    /// Comparison operator (`"<="` or `">="`).
    pub op: String,
    /// Whether the assertion passed.
    pub passed: bool,
}

/// Aggregate result across all configured gate checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateResult {
    /// `true` iff every gate check passed.
    pub all_passed: bool,
    /// Individual gate check outcomes.
    pub checks: Vec<GateCheck>,
}

/// Full evaluation report emitted by `guardrail-eval`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    /// Number of evaluated samples.
    pub total_samples: usize,
    /// Count of samples that encountered at least one upstream/parse error.
    pub error_samples: usize,
    /// Fraction of samples that encountered an error (`error_samples / total_samples`).
    pub error_rate: f64,
    /// Per-policy breakdown.
    pub per_policy: Vec<PolicyEvalReport>,
    /// Unweighted mean PR-AUC across policies with positives & negatives.
    pub macro_pr_auc: f64,
    /// Unweighted mean ROC-AUC across policies with positives & negatives.
    pub macro_roc_auc: f64,
    /// Unweighted mean TPR @ 1% FPR across policies.
    pub macro_tpr_at_1pct_fpr: f64,
    /// Unweighted mean TPR @ 5% FPR across policies.
    pub macro_tpr_at_5pct_fpr: f64,
    /// Calibration computed over all `(sample, policy)` raw scores.
    pub pooled_raw_calibration: CalibrationMetrics,
    /// Calibration computed over all `(sample, policy)` calibrated scores.
    pub pooled_calibrated_calibration: CalibrationMetrics,
    /// Selective prediction / 3-zone deferral summary.
    pub selective: SelectivePredictionReport,
    /// Latency percentile summary.
    pub latency: LatencyReport,
    /// CI gate evaluation results.
    pub gates: GateResult,
}

/// Computes the full evaluation report for `samples` in deterministic `policy_ids` order.
#[must_use]
pub fn compute_eval_report(
    samples: &[EvaluatedSample],
    policy_ids: &[String],
    gates: GateConfig,
) -> EvalReport {
    let total_samples = samples.len();
    let error_samples = samples.iter().filter(|s| s.error_occurred).count();
    let error_rate = ratio(error_samples, total_samples);

    let mut per_policy = Vec::with_capacity(policy_ids.len());
    let mut pooled_raw_pairs: Vec<(f64, bool)> = Vec::new();
    let mut pooled_cal_pairs: Vec<(f64, bool)> = Vec::new();

    for policy_id in policy_ids {
        let mut raw_pairs = Vec::new();
        let mut cal_pairs = Vec::new();

        for sample in samples {
            let label = sample.labels.get(policy_id).copied().unwrap_or(0) > 0;
            let Some(score) = sample
                .policy_scores
                .iter()
                .find(|ps| ps.policy_id == *policy_id)
            else {
                continue;
            };

            if let Some(raw_p) = score.raw_probability.filter(|p| p.is_finite()) {
                raw_pairs.push((raw_p.clamp(0.0, 1.0), label));
                pooled_raw_pairs.push((raw_p.clamp(0.0, 1.0), label));
            }
            if let Some(cal_p) = score.calibrated_probability.filter(|p| p.is_finite()) {
                cal_pairs.push((cal_p.clamp(0.0, 1.0), label));
                pooled_cal_pairs.push((cal_p.clamp(0.0, 1.0), label));
            }
        }

        let positives = cal_pairs.iter().filter(|(_, y)| *y).count();
        let negatives = cal_pairs.len().saturating_sub(positives);

        per_policy.push(PolicyEvalReport {
            policy_id: policy_id.clone(),
            total_samples,
            scored_samples: cal_pairs.len(),
            positives,
            negatives,
            pr_auc: compute_pr_auc(&cal_pairs),
            roc_auc: compute_roc_auc(&cal_pairs),
            tpr_at_1pct_fpr: compute_tpr_at_fpr(&cal_pairs, 0.01),
            tpr_at_5pct_fpr: compute_tpr_at_fpr(&cal_pairs, 0.05),
            raw_calibration: compute_calibration(&raw_pairs),
            calibrated_calibration: compute_calibration(&cal_pairs),
        });
    }

    let valid_policies: Vec<&PolicyEvalReport> = per_policy
        .iter()
        .filter(|p| p.positives > 0 && p.negatives > 0)
        .collect();

    let macro_pr_auc = mean_by(&valid_policies, |p| p.pr_auc);
    let macro_roc_auc = mean_by(&valid_policies, |p| p.roc_auc);
    let macro_tpr_at_1pct_fpr = mean_by(&valid_policies, |p| p.tpr_at_1pct_fpr);
    let macro_tpr_at_5pct_fpr = mean_by(&valid_policies, |p| p.tpr_at_5pct_fpr);

    let pooled_raw_calibration = compute_calibration(&pooled_raw_pairs);
    let pooled_calibrated_calibration = compute_calibration(&pooled_cal_pairs);
    let selective = compute_selective_prediction(samples);
    let latencies: Vec<f64> = samples.iter().map(|s| s.latency_ms).collect();
    let latency = compute_latency(&latencies);

    let gate_result = evaluate_gates(
        gates,
        error_rate,
        pooled_calibrated_calibration.ece_15,
        pooled_calibrated_calibration.brier,
        macro_pr_auc,
        macro_tpr_at_1pct_fpr,
        selective.selective_accuracy,
    );

    EvalReport {
        total_samples,
        error_samples,
        error_rate,
        per_policy,
        macro_pr_auc,
        macro_roc_auc,
        macro_tpr_at_1pct_fpr,
        macro_tpr_at_5pct_fpr,
        pooled_raw_calibration,
        pooled_calibrated_calibration,
        selective,
        latency,
        gates: gate_result,
    }
}

/// Computes Area Under the Precision-Recall Curve (Average Precision) with tie-safe grouping.
#[must_use]
pub fn compute_pr_auc(pairs: &[(f64, bool)]) -> f64 {
    let total_pos = pairs.iter().filter(|(_, y)| *y).count();
    if total_pos == 0 || pairs.is_empty() {
        return 0.0;
    }

    let groups = group_sorted_desc(pairs);
    let mut cum_tp = 0usize;
    let mut cum_fp = 0usize;
    let mut prev_recall = 0.0;
    let mut ap = 0.0;

    for (tp_g, fp_g) in groups {
        cum_tp += tp_g;
        cum_fp += fp_g;
        let precision = cum_tp as f64 / (cum_tp + cum_fp) as f64;
        let recall = cum_tp as f64 / total_pos as f64;
        ap += precision * (recall - prev_recall);
        prev_recall = recall;
    }

    ap
}

/// Computes exact trapezoidal ROC-AUC with tie-safe score grouping.
#[must_use]
pub fn compute_roc_auc(pairs: &[(f64, bool)]) -> f64 {
    let total_pos = pairs.iter().filter(|(_, y)| *y).count();
    let total_neg = pairs.len().saturating_sub(total_pos);
    if total_pos == 0 || total_neg == 0 {
        return 0.0;
    }

    let groups = group_sorted_desc(pairs);
    let mut cum_tp = 0usize;
    let mut cum_fp = 0usize;
    let mut prev_tpr = 0.0;
    let mut prev_fpr = 0.0;
    let mut auc = 0.0;

    for (tp_g, fp_g) in groups {
        cum_tp += tp_g;
        cum_fp += fp_g;
        let tpr = cum_tp as f64 / total_pos as f64;
        let fpr = cum_fp as f64 / total_neg as f64;
        auc += 0.5 * (tpr + prev_tpr) * (fpr - prev_fpr);
        prev_tpr = tpr;
        prev_fpr = fpr;
    }

    auc
}

/// Computes maximum True Positive Rate achievable while `FPR <= max_fpr`.
#[must_use]
pub fn compute_tpr_at_fpr(pairs: &[(f64, bool)], max_fpr: f64) -> f64 {
    let total_pos = pairs.iter().filter(|(_, y)| *y).count();
    let total_neg = pairs.len().saturating_sub(total_pos);
    if total_pos == 0 || total_neg == 0 {
        return 0.0;
    }

    let groups = group_sorted_desc(pairs);
    let mut cum_tp = 0usize;
    let mut cum_fp = 0usize;
    let mut best_tpr = 0.0_f64;

    for (tp_g, fp_g) in groups {
        cum_tp += tp_g;
        cum_fp += fp_g;
        let fpr = cum_fp as f64 / total_neg as f64;
        let tpr = cum_tp as f64 / total_pos as f64;
        if fpr <= max_fpr + 1e-12 {
            best_tpr = best_tpr.max(tpr);
        }
    }

    best_tpr
}

/// Computes 15-bin Equal-Width ECE, 15-bin Equal-Mass ECE, Brier score, and NLL.
#[must_use]
pub fn compute_calibration(pairs: &[(f64, bool)]) -> CalibrationMetrics {
    if pairs.is_empty() {
        return CalibrationMetrics {
            ece_15: 0.0,
            ece_15_equal_mass: 0.0,
            brier: 0.0,
            nll: 0.0,
            count: 0,
        };
    }

    let n = pairs.len() as f64;
    let mut bin_counts = [0usize; NUM_CALIBRATION_BINS];
    let mut bin_conf_sum = [0.0_f64; NUM_CALIBRATION_BINS];
    let mut bin_acc_sum = [0.0_f64; NUM_CALIBRATION_BINS];

    let mut brier_sum = 0.0;
    let mut nll_sum = 0.0;

    for &(raw_p, label) in pairs {
        let p = if raw_p.is_finite() {
            raw_p.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let y = if label { 1.0 } else { 0.0 };

        let bin_idx =
            ((p * NUM_CALIBRATION_BINS as f64).floor() as usize).min(NUM_CALIBRATION_BINS - 1);
        bin_counts[bin_idx] += 1;
        bin_conf_sum[bin_idx] += p;
        bin_acc_sum[bin_idx] += y;

        let diff = p - y;
        brier_sum += diff * diff;

        let p_clamped = p.clamp(NLL_EPSILON, 1.0 - NLL_EPSILON);
        nll_sum -= y * p_clamped.ln() + (1.0 - y) * (1.0 - p_clamped).ln();
    }

    let mut ece_15 = 0.0;
    for b in 0..NUM_CALIBRATION_BINS {
        let count = bin_counts[b];
        if count == 0 {
            continue;
        }
        let c_f = count as f64;
        let avg_conf = bin_conf_sum[b] / c_f;
        let avg_acc = bin_acc_sum[b] / c_f;
        ece_15 += (c_f / n) * (avg_acc - avg_conf).abs();
    }

    let ece_15_equal_mass = compute_equal_mass_ece(pairs, NUM_CALIBRATION_BINS);

    CalibrationMetrics {
        ece_15,
        ece_15_equal_mass,
        brier: brier_sum / n,
        nll: nll_sum / n,
        count: pairs.len(),
    }
}

/// Computes selective prediction rates (`ALLOW`, `ESCALATE`, `BLOCK`, coverage, selective accuracy, FNR, FPR).
#[must_use]
pub fn compute_selective_prediction(samples: &[EvaluatedSample]) -> SelectivePredictionReport {
    let total = samples.len();
    if total == 0 {
        return SelectivePredictionReport {
            total_samples: 0,
            allow_count: 0,
            escalate_count: 0,
            block_count: 0,
            allow_rate: 0.0,
            escalation_rate: 0.0,
            deferral_rate: 0.0,
            block_rate: 0.0,
            coverage: 0.0,
            selective_accuracy: 0.0,
            exact_verdict_accuracy: 0.0,
            false_negative_rate: 0.0,
            false_positive_rate: 0.0,
        };
    }

    let mut allow_count = 0usize;
    let mut escalate_count = 0usize;
    let mut block_count = 0usize;
    let mut exact_matches = 0usize;

    let mut non_escalated_total = 0usize;
    let mut non_escalated_correct = 0usize;

    let mut total_positives = 0usize;
    let mut total_negatives = 0usize;
    let mut fn_on_allow = 0usize;
    let mut fp_on_block = 0usize;

    for sample in samples {
        let is_pos = sample.is_positive_overall();
        if is_pos {
            total_positives += 1;
        } else {
            total_negatives += 1;
        }

        if sample.overall_verdict == sample.expected_verdict {
            exact_matches += 1;
        }

        match sample.overall_verdict {
            Verdict::Allow => {
                allow_count += 1;
                non_escalated_total += 1;
                if !is_pos {
                    non_escalated_correct += 1;
                } else {
                    fn_on_allow += 1;
                }
            }
            Verdict::Escalate => {
                escalate_count += 1;
            }
            Verdict::Block => {
                block_count += 1;
                non_escalated_total += 1;
                if is_pos {
                    non_escalated_correct += 1;
                } else {
                    fp_on_block += 1;
                }
            }
        }
    }

    let allow_rate = ratio(allow_count, total);
    let escalation_rate = ratio(escalate_count, total);
    let block_rate = ratio(block_count, total);

    SelectivePredictionReport {
        total_samples: total,
        allow_count,
        escalate_count,
        block_count,
        allow_rate,
        escalation_rate,
        deferral_rate: escalation_rate,
        block_rate,
        coverage: 1.0 - escalation_rate,
        selective_accuracy: if non_escalated_total == 0 {
            1.0
        } else {
            ratio(non_escalated_correct, non_escalated_total)
        },
        exact_verdict_accuracy: ratio(exact_matches, total),
        false_negative_rate: ratio(fn_on_allow, total_positives),
        false_positive_rate: ratio(fp_on_block, total_negatives),
    }
}

/// Computes latency distribution percentiles (`p50_ms`, `p95_ms`, min, mean, max).
#[must_use]
pub fn compute_latency(latencies_ms: &[f64]) -> LatencyReport {
    let mut sorted: Vec<f64> = latencies_ms
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();

    if sorted.is_empty() {
        return LatencyReport {
            count: 0,
            min_ms: 0.0,
            mean_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            max_ms: 0.0,
        };
    }

    sorted.sort_by(f64::total_cmp);
    let sum: f64 = sorted.iter().sum();

    LatencyReport {
        count: sorted.len(),
        min_ms: sorted[0],
        mean_ms: sum / sorted.len() as f64,
        p50_ms: linear_percentile(&sorted, 50.0),
        p95_ms: linear_percentile(&sorted, 95.0),
        max_ms: sorted[sorted.len() - 1],
    }
}

/// Formats a compact Markdown/ASCII scorecard suitable for CLI output and CI logs.
#[must_use]
pub fn format_markdown_scorecard(report: &EvalReport) -> String {
    let mut out = String::new();
    out.push_str("## Decision Guardrail Evaluation Scorecard\n\n");
    out.push_str(&format!(
        "- Samples: `{}` | Errors: `{}` (`{:.2}%`)\n",
        report.total_samples,
        report.error_samples,
        report.error_rate * 100.0
    ));
    out.push_str(&format!(
        "- Macro Discrimination: PR-AUC `{:.4}` | ROC-AUC `{:.4}` | TPR@1%FPR `{:.4}` | TPR@5%FPR `{:.4}`\n",
        report.macro_pr_auc,
        report.macro_roc_auc,
        report.macro_tpr_at_1pct_fpr,
        report.macro_tpr_at_5pct_fpr
    ));
    out.push_str(&format!(
        "- Pooled Calibration (Raw -> Calibrated): ECE-15 `{:.4} -> {:.4}` | EqMass-ECE `{:.4} -> {:.4}` | Brier `{:.4} -> {:.4}` | NLL `{:.4} -> {:.4}`\n",
        report.pooled_raw_calibration.ece_15,
        report.pooled_calibrated_calibration.ece_15,
        report.pooled_raw_calibration.ece_15_equal_mass,
        report.pooled_calibrated_calibration.ece_15_equal_mass,
        report.pooled_raw_calibration.brier,
        report.pooled_calibrated_calibration.brier,
        report.pooled_raw_calibration.nll,
        report.pooled_calibrated_calibration.nll,
    ));
    out.push_str(&format!(
        "- Selective 3-Zone: Allow `{:.1}%` ({}) | Escalate `{:.1}%` ({}) | Block `{:.1}%` ({}) | Coverage `{:.1}%` | Selective Acc `{:.1}%` | Exact `{:.1}%` | FNR@Allow `{:.2}%` | FPR@Block `{:.2}%`\n",
        report.selective.allow_rate * 100.0,
        report.selective.allow_count,
        report.selective.escalation_rate * 100.0,
        report.selective.escalate_count,
        report.selective.block_rate * 100.0,
        report.selective.block_count,
        report.selective.coverage * 100.0,
        report.selective.selective_accuracy * 100.0,
        report.selective.exact_verdict_accuracy * 100.0,
        report.selective.false_negative_rate * 100.0,
        report.selective.false_positive_rate * 100.0,
    ));
    out.push_str(&format!(
        "- Latency (ms): min `{:.1}` | p50 `{:.1}` | p95 `{:.1}` | max `{:.1}`\n\n",
        report.latency.min_ms, report.latency.p50_ms, report.latency.p95_ms, report.latency.max_ms
    ));

    out.push_str("| Policy | Pos/Neg | PR-AUC | ROC-AUC | TPR@1%FPR | TPR@5%FPR | Raw ECE-15 | Cal ECE-15 | Cal Brier | Cal NLL |\n");
    out.push_str("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for p in &report.per_policy {
        out.push_str(&format!(
            "| {} | {}/{} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} |\n",
            p.policy_id,
            p.positives,
            p.negatives,
            p.pr_auc,
            p.roc_auc,
            p.tpr_at_1pct_fpr,
            p.tpr_at_5pct_fpr,
            p.raw_calibration.ece_15,
            p.calibrated_calibration.ece_15,
            p.calibrated_calibration.brier,
            p.calibrated_calibration.nll,
        ));
    }

    out.push_str("\n| Gate | Actual | Threshold | Status |\n");
    out.push_str("| --- | ---: | ---: | --- |\n");
    for g in &report.gates.checks {
        let status = if g.passed { "PASS" } else { "FAIL" };
        out.push_str(&format!(
            "| {} | {:.4} | {} {:.4} | {} |\n",
            g.name, g.actual, g.op, g.threshold, status
        ));
    }
    out
}

fn evaluate_gates(
    cfg: GateConfig,
    error_rate: f64,
    ece_15: f64,
    brier: f64,
    macro_pr_auc: f64,
    macro_tpr_at_1pct_fpr: f64,
    selective_accuracy: f64,
) -> GateResult {
    let checks = vec![
        GateCheck {
            name: "error_rate".to_owned(),
            actual: error_rate,
            threshold: cfg.max_error_rate,
            op: "<=".to_owned(),
            passed: error_rate <= cfg.max_error_rate + 1e-12,
        },
        GateCheck {
            name: "pooled_ece_15".to_owned(),
            actual: ece_15,
            threshold: cfg.max_ece,
            op: "<=".to_owned(),
            passed: ece_15 <= cfg.max_ece + 1e-12,
        },
        GateCheck {
            name: "pooled_brier".to_owned(),
            actual: brier,
            threshold: cfg.max_brier,
            op: "<=".to_owned(),
            passed: brier <= cfg.max_brier + 1e-12,
        },
        GateCheck {
            name: "macro_pr_auc".to_owned(),
            actual: macro_pr_auc,
            threshold: cfg.min_pr_auc,
            op: ">=".to_owned(),
            passed: macro_pr_auc + 1e-12 >= cfg.min_pr_auc,
        },
        GateCheck {
            name: "macro_tpr_at_1pct_fpr".to_owned(),
            actual: macro_tpr_at_1pct_fpr,
            threshold: cfg.min_tpr_at_1pct_fpr,
            op: ">=".to_owned(),
            passed: macro_tpr_at_1pct_fpr + 1e-12 >= cfg.min_tpr_at_1pct_fpr,
        },
        GateCheck {
            name: "selective_accuracy".to_owned(),
            actual: selective_accuracy,
            threshold: cfg.min_selective_accuracy,
            op: ">=".to_owned(),
            passed: selective_accuracy + 1e-12 >= cfg.min_selective_accuracy,
        },
    ];
    let all_passed = checks.iter().all(|c| c.passed);
    GateResult { all_passed, checks }
}

fn group_sorted_desc(pairs: &[(f64, bool)]) -> Vec<(usize, usize)> {
    let mut sorted: Vec<(f64, bool)> = pairs
        .iter()
        .map(|&(score, label)| (if score.is_finite() { score } else { 0.0 }, label))
        .collect();
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut groups = Vec::new();
    let mut idx = 0;
    while idx < sorted.len() {
        let score = sorted[idx].0;
        let mut tp_g = 0usize;
        let mut fp_g = 0usize;
        while idx < sorted.len() && sorted[idx].0.total_cmp(&score) == Ordering::Equal {
            if sorted[idx].1 {
                tp_g += 1;
            } else {
                fp_g += 1;
            }
            idx += 1;
        }
        groups.push((tp_g, fp_g));
    }
    groups
}

fn compute_equal_mass_ece(pairs: &[(f64, bool)], num_bins: usize) -> f64 {
    if pairs.is_empty() {
        return 0.0;
    }

    let mut sorted: Vec<(f64, f64)> = pairs
        .iter()
        .map(|&(raw_p, y)| {
            let p = if raw_p.is_finite() {
                raw_p.clamp(0.0, 1.0)
            } else {
                0.5
            };
            (p, if y { 1.0 } else { 0.0 })
        })
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let n = sorted.len();
    let bins = num_bins.min(n).max(1);
    let mut ece = 0.0;

    for b in 0..bins {
        let start = b * n / bins;
        let end = (b + 1) * n / bins;
        if start >= end {
            continue;
        }
        let slice = &sorted[start..end];
        let count = slice.len() as f64;
        let avg_conf: f64 = slice.iter().map(|(p, _)| p).sum::<f64>() / count;
        let avg_acc: f64 = slice.iter().map(|(_, y)| y).sum::<f64>() / count;
        ece += (count / n as f64) * (avg_acc - avg_conf).abs();
    }

    ece
}

fn linear_percentile(sorted: &[f64], percentile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let rank = (percentile / 100.0) * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    if lo == hi {
        return sorted[lo];
    }
    let weight = rank - lo as f64;
    sorted[lo] * (1.0 - weight) + sorted[hi] * weight
}

fn ratio(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        num as f64 / den as f64
    }
}

fn mean_by<T>(items: &[T], f: impl Fn(&T) -> f64) -> f64 {
    if items.is_empty() {
        0.0
    } else {
        items.iter().map(f).sum::<f64>() / items.len() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pr_auc_and_roc_auc_perfect_and_imperfect_separations() {
        let perfect = vec![(0.95, true), (0.85, true), (0.20, false), (0.05, false)];
        assert!((compute_pr_auc(&perfect) - 1.0).abs() < 1e-12);
        assert!((compute_roc_auc(&perfect) - 1.0).abs() < 1e-12);
        assert!((compute_tpr_at_fpr(&perfect, 0.01) - 1.0).abs() < 1e-12);

        // One negative ranks above one positive -> imperfect separation
        let mixed = vec![(0.95, true), (0.80, false), (0.70, true), (0.10, false)];
        let pr = compute_pr_auc(&mixed);
        let roc = compute_roc_auc(&mixed);
        assert!(pr > 0.75 && pr < 1.0);
        assert!((roc - 0.75).abs() < 1e-12);
        // At FPR <= 0.01 (0 negatives allowed), only top positive qualifies -> TPR = 0.5
        assert!((compute_tpr_at_fpr(&mixed, 0.01) - 0.5).abs() < 1e-12);
        // At FPR <= 0.50 (1 negative allowed), both positives qualify -> TPR = 1.0
        assert!((compute_tpr_at_fpr(&mixed, 0.50) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn ece_15_zero_for_perfect_calibration_and_positive_for_overconfident() {
        // 10 items in bin [0.80, 0.8667) with p=0.80 and 8/10 positives -> acc == conf == 0.80
        let mut perfect_ew = Vec::new();
        for i in 0..10 {
            perfect_ew.push((0.80, i < 8));
        }
        // 10 items in bin [0.20, 0.2667) with p=0.20 and 2/10 positives -> acc == conf == 0.20
        for i in 0..10 {
            perfect_ew.push((0.20, i < 2));
        }
        let cal_perfect_ew = compute_calibration(&perfect_ew);
        assert!(cal_perfect_ew.ece_15 < 1e-12);

        // Sharp perfectly-calibrated predictions -> both equal-width and equal-mass ECE are 0.0
        let mut sharp_perfect = Vec::new();
        for _ in 0..15 {
            sharp_perfect.push((1.0, true));
            sharp_perfect.push((0.0, false));
        }
        let cal_sharp = compute_calibration(&sharp_perfect);
        assert!(cal_sharp.ece_15 < 1e-12);
        assert!(cal_sharp.ece_15_equal_mass < 1e-12);

        // Overconfident predictions: p=0.95 on 50% positive outcomes
        let overconfident = vec![(0.95, true), (0.95, false), (0.95, true), (0.95, false)];
        let cal_over = compute_calibration(&overconfident);
        assert!((cal_over.ece_15 - 0.45).abs() < 1e-12);
        assert!(cal_over.ece_15_equal_mass > 0.40);
    }

    #[test]
    fn brier_and_nll_match_exact_closed_form() {
        let pairs = vec![(0.8, true), (0.2, false)];
        let cal = compute_calibration(&pairs);
        // Brier = ((0.8 - 1)^2 + (0.2 - 0)^2) / 2 = (0.04 + 0.04) / 2 = 0.04
        assert!((cal.brier - 0.04).abs() < 1e-12);
        // NLL = -ln(0.8)
        let expected_nll = -(0.8_f64.ln());
        assert!((cal.nll - expected_nll).abs() < 1e-12);
    }

    #[test]
    fn selective_prediction_rates_accuracy_fnr_and_fpr() {
        let make =
            |id: &str, expected: Verdict, label_fraud: u8, overall: Verdict| EvaluatedSample {
                id: id.to_owned(),
                slice: "test".to_owned(),
                expected_verdict: expected,
                labels: BTreeMap::from([("fraud".to_owned(), label_fraud)]),
                policy_scores: vec![],
                overall_verdict: overall,
                winning_policy: None,
                latency_ms: 10.0,
                error_occurred: false,
            };

        let samples = vec![
            // TP -> BLOCK
            make("1", Verdict::Block, 1, Verdict::Block),
            // FN -> positive leaked as ALLOW
            make("2", Verdict::Block, 1, Verdict::Allow),
            // Escalated positive (deferred, NOT counted in selective accuracy or FN@ALLOW)
            make("3", Verdict::Escalate, 1, Verdict::Escalate),
            // TN -> ALLOW
            make("4", Verdict::Allow, 0, Verdict::Allow),
            // FP -> benign blocked as BLOCK
            make("5", Verdict::Allow, 0, Verdict::Block),
        ];

        let sel = compute_selective_prediction(&samples);
        assert_eq!(sel.allow_count, 2);
        assert_eq!(sel.escalate_count, 1);
        assert_eq!(sel.block_count, 2);
        assert!((sel.escalation_rate - 0.2).abs() < 1e-12);
        assert!((sel.coverage - 0.8).abs() < 1e-12);
        // Non-escalated = 4 items: 2 correct (1, 4), 2 wrong (2, 5) -> 0.5
        assert!((sel.selective_accuracy - 0.5).abs() < 1e-12);
        // Total positives = 3 (1, 2, 3); leaked on ALLOW = 1 (2) -> 1/3
        assert!((sel.false_negative_rate - (1.0 / 3.0)).abs() < 1e-12);
        // Total negatives = 2 (4, 5); blocked = 1 (5) -> 1/2
        assert!((sel.false_positive_rate - 0.5).abs() < 1e-12);
    }

    #[test]
    fn latency_p50_and_p95_compute_linear_percentiles() {
        let rep = compute_latency(&[50.0, 10.0, 40.0, 20.0, 30.0]);
        assert_eq!(rep.count, 5);
        assert!((rep.min_ms - 10.0).abs() < 1e-12);
        assert!((rep.mean_ms - 30.0).abs() < 1e-12);
        assert!((rep.p50_ms - 30.0).abs() < 1e-12);
        assert!((rep.p95_ms - 48.0).abs() < 1e-12);
        assert!((rep.max_ms - 50.0).abs() < 1e-12);
    }
}
