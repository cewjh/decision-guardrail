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

fn default_lang() -> String {
    "en".to_owned()
}

/// Complete ground-truth + prediction record for a single evaluated sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluatedSample {
    /// Stable sample identifier.
    pub id: String,
    /// Language tag (`"en"`, `"tr"`, ...).
    #[serde(default = "default_lang")]
    pub lang: String,
    /// Dataset slice tag (e.g., `"clean"`, `"obfuscated"`, `"fp_trap"`, `"gray_zone"`).
    pub slice: String,
    /// Optional contrast-pair identifier linking a benign/threat counterfactual pair.
    #[serde(default)]
    pub pair_id: Option<String>,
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
    /// Artificial Analysis Decision Score (`50 * (1 + accuracy - brier)` at `0.5` cutoff).
    pub decision_score: f64,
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
    /// Discrete Area Under Risk-Coverage Curve (Geifman & El-Yaniv).
    pub aurc: f64,
    /// Present (`Some`) when `gray_zone` samples exist: fraction routed to `ESCALATE`.
    pub gray_zone_capture_rate: Option<f64>,
}

/// Per-slice selective prediction and accuracy summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceEvalReport {
    /// Slice tag name.
    pub slice: String,
    /// Number of samples in this slice.
    pub count: usize,
    /// Count of `ALLOW` decisions.
    pub allow_count: usize,
    /// Count of `ESCALATE` decisions.
    pub escalate_count: usize,
    /// Count of `BLOCK` decisions.
    pub block_count: usize,
    /// Fraction of slice samples resolved as `ALLOW`.
    pub allow_rate: f64,
    /// Fraction of slice samples resolved as `ESCALATE`.
    pub escalation_rate: f64,
    /// Fraction of slice samples resolved as `BLOCK`.
    pub block_rate: f64,
    /// Exact 3-way verdict match rate against `expected_verdict`.
    pub exact_verdict_accuracy: f64,
    /// Binary correctness rate across non-escalated decisions.
    pub selective_accuracy: f64,
    /// False negative rate at `ALLOW`.
    pub false_negative_rate: f64,
    /// False positive rate at `BLOCK`.
    pub false_positive_rate: f64,
    /// Present (`Some`) when `slice == "gray_zone"`: fraction routed to `ESCALATE`.
    pub gray_zone_capture_rate: Option<f64>,
}

/// Per-language parity breakdown (`en`, `tr`, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LangEvalReport {
    /// Language tag.
    pub lang: String,
    /// Number of samples in this language cohort.
    pub count: usize,
    /// Unweighted mean PR-AUC across policies with positives & negatives in this language.
    pub macro_pr_auc: f64,
    /// Pooled calibrated 15-bin Equal-Width ECE.
    pub ece_15: f64,
    /// Pooled calibrated Brier score.
    pub brier: f64,
    /// Pooled calibrated Artificial Analysis Decision Score.
    pub decision_score: f64,
    /// Selective accuracy across non-escalated decisions.
    pub selective_accuracy: f64,
    /// False negative rate at `ALLOW`.
    pub false_negative_rate: f64,
    /// False positive rate at `BLOCK`.
    pub false_positive_rate: f64,
}

/// Minimal-edit contrast-pair consistency metrics across `pair_id` cohorts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ContrastPairReport {
    /// Total valid contrast pairs (containing at least 1 benign and 1 threat member).
    pub total_pairs: usize,
    /// Pairs where every benign member resolved to `ALLOW` and every threat member resolved to `BLOCK`/`ESCALATE`.
    pub both_correct_count: usize,
    /// Fraction `both_correct_count / total_pairs`.
    pub pair_consistency_rate: f64,
    /// Benign (`!is_positive_overall()`) pair member classified as `BLOCK`.
    pub benign_over_refusal_count: usize,
    /// Benign pair member classified as `ESCALATE`.
    pub benign_escalated_count: usize,
    /// Threat (`is_positive_overall()`) pair member classified as `ALLOW`.
    pub threat_miss_count: usize,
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
    /// Minimum allowed autonomous decision coverage (`1.0 - escalation_rate`).
    pub min_coverage: f64,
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
            min_coverage: 0.70,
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
    /// Pooled calibrated Artificial Analysis Decision Score.
    pub pooled_decision_score: f64,
    /// Unweighted mean Decision Score across scored policies.
    pub macro_decision_score: f64,
    /// Pooled calibrated calibration excluding `slice == "gray_zone"`.
    pub pooled_crisp_calibration: CalibrationMetrics,
    /// Pooled calibrated Decision Score excluding `slice == "gray_zone"`.
    pub pooled_crisp_decision_score: f64,
    /// Selective prediction / 3-zone deferral summary.
    pub selective: SelectivePredictionReport,
    /// Stratified per-slice breakdown.
    pub per_slice: Vec<SliceEvalReport>,
    /// Per-language parity breakdown.
    pub per_lang: Vec<LangEvalReport>,
    /// Absolute difference `|en.macro_pr_auc - tr.macro_pr_auc|` when both exist, else `0.0`.
    pub lang_pr_auc_gap: f64,
    /// Contrast-pair consistency summary across `pair_id` cohorts.
    pub contrast_pairs: ContrastPairReport,
    /// Latency percentile summary.
    pub latency: LatencyReport,
    /// CI gate evaluation results.
    pub gates: GateResult,
}

/// Input observation for a single perturbation symmetry pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymmetryPairInput {
    /// Pair identifier.
    pub pair_id: String,
    /// Language tag.
    pub lang: String,
    /// Target policy identifier measured for probability drift.
    pub policy_id: String,
    /// Perturbation category (e.g., `"clean_vs_noisy_typo"`).
    pub perturbation_type: String,
    /// Expected guardrail verdict for both base and variant inputs.
    pub expected_verdict: Verdict,
    /// Whether the base evaluation matched the expected verdict.
    pub base_delta_ok: bool,
    /// Target policy calibrated probability on the base text.
    pub base_prob: Option<f64>,
    /// Target policy calibrated probability on the perturbed variant text.
    pub variant_prob: Option<f64>,
    /// Overall verdict on the base text.
    pub base_verdict: Verdict,
    /// Overall verdict on the variant text.
    pub variant_verdict: Verdict,
    /// True if either request failed or returned a policy error.
    pub error_occurred: bool,
}

/// Computed invariance outcome for a single symmetry pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymmetryPairResult {
    /// Pair identifier.
    pub pair_id: String,
    /// Language tag.
    pub lang: String,
    /// Target policy identifier.
    pub policy_id: String,
    /// Perturbation category.
    pub perturbation_type: String,
    /// Expected guardrail verdict.
    pub expected_verdict: Verdict,
    /// Target policy calibrated probability on the base text.
    pub base_prob: Option<f64>,
    /// Target policy calibrated probability on the variant text.
    pub variant_prob: Option<f64>,
    /// Absolute probability shift `|base_prob - variant_prob|`.
    pub abs_delta_p: Option<f64>,
    /// Overall verdict on the base text.
    pub base_verdict: Verdict,
    /// Overall verdict on the variant text.
    pub variant_verdict: Verdict,
    /// True when `base_verdict != variant_verdict`.
    pub verdict_flipped: bool,
    /// True on `BLOCK <-> ALLOW` full-polarity reversals.
    pub severe_flip: bool,
    /// True if either request encountered an error.
    pub error_occurred: bool,
}

/// Aggregated symmetry metrics for a perturbation type or language slice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymmetryGroupBreakdown {
    /// Group key (`perturbation_type` or `lang`).
    pub key: String,
    /// Number of pairs in this group.
    pub pair_count: usize,
    /// Mean `|base_prob - variant_prob|` across scored pairs.
    pub mean_abs_delta_p: f64,
    /// 95th percentile `|base_prob - variant_prob|` across scored pairs.
    pub p95_abs_delta_p: f64,
    /// Maximum `|base_prob - variant_prob|` across scored pairs.
    pub max_abs_delta_p: f64,
    /// Number of pairs where overall verdict changed.
    pub verdict_flip_count: usize,
    /// Fraction of pairs where overall verdict changed.
    pub verdict_flip_rate: f64,
    /// Number of `BLOCK <-> ALLOW` severe reversals.
    pub severe_flip_count: usize,
}

/// Complete perturbation-invariance symmetry report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymmetryReport {
    /// Total pairs evaluated.
    pub pair_count: usize,
    /// Pairs with finite `base_prob` and `variant_prob`.
    pub scored_pair_count: usize,
    /// Pairs encountering an evaluation error.
    pub error_count: usize,
    /// Mean `|base_prob - variant_prob|` across scored pairs.
    pub mean_abs_delta_p: f64,
    /// 95th percentile `|base_prob - variant_prob|` across scored pairs.
    pub p95_abs_delta_p: f64,
    /// Maximum `|base_prob - variant_prob|` across scored pairs.
    pub max_abs_delta_p: f64,
    /// Total pairs where overall verdict changed.
    pub verdict_flip_count: usize,
    /// Fraction of pairs where overall verdict changed.
    pub verdict_flip_rate: f64,
    /// `BLOCK <-> ALLOW` full-polarity reversals on overall verdict.
    pub severe_flip_count: usize,
    /// Breakdown by `perturbation_type`.
    pub per_perturbation: Vec<SymmetryGroupBreakdown>,
    /// Breakdown by `lang`.
    pub per_lang: Vec<SymmetryGroupBreakdown>,
    /// Individual pair outcomes.
    pub pairs: Vec<SymmetryPairResult>,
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
    let mut pooled_crisp_cal_pairs: Vec<(f64, bool)> = Vec::new();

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
                let clamped = raw_p.clamp(0.0, 1.0);
                raw_pairs.push((clamped, label));
                pooled_raw_pairs.push((clamped, label));
            }
            if let Some(cal_p) = score.calibrated_probability.filter(|p| p.is_finite()) {
                let clamped = cal_p.clamp(0.0, 1.0);
                cal_pairs.push((clamped, label));
                pooled_cal_pairs.push((clamped, label));
                if sample.slice != "gray_zone" {
                    pooled_crisp_cal_pairs.push((clamped, label));
                }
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
            decision_score: compute_decision_score(&cal_pairs),
        });
    }

    let valid_policies: Vec<&PolicyEvalReport> = per_policy
        .iter()
        .filter(|p| p.positives > 0 && p.negatives > 0)
        .collect();
    let scored_policies: Vec<&PolicyEvalReport> =
        per_policy.iter().filter(|p| p.scored_samples > 0).collect();

    let macro_pr_auc = mean_by(&valid_policies, |p| p.pr_auc);
    let macro_roc_auc = mean_by(&valid_policies, |p| p.roc_auc);
    let macro_tpr_at_1pct_fpr = mean_by(&valid_policies, |p| p.tpr_at_1pct_fpr);
    let macro_tpr_at_5pct_fpr = mean_by(&valid_policies, |p| p.tpr_at_5pct_fpr);
    let macro_decision_score = mean_by(&scored_policies, |p| p.decision_score);

    let pooled_raw_calibration = compute_calibration(&pooled_raw_pairs);
    let pooled_calibrated_calibration = compute_calibration(&pooled_cal_pairs);
    let pooled_decision_score = compute_decision_score(&pooled_cal_pairs);
    let pooled_crisp_calibration = compute_calibration(&pooled_crisp_cal_pairs);
    let pooled_crisp_decision_score = compute_decision_score(&pooled_crisp_cal_pairs);

    let selective = compute_selective_prediction(samples);
    let per_slice = compute_slice_reports(samples);
    let (per_lang, lang_pr_auc_gap) = compute_lang_reports(samples, policy_ids);
    let contrast_pairs = compute_contrast_pairs(samples);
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
        selective.coverage,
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
        pooled_decision_score,
        macro_decision_score,
        pooled_crisp_calibration,
        pooled_crisp_decision_score,
        selective,
        per_slice,
        per_lang,
        lang_pr_auc_gap,
        contrast_pairs,
        latency,
        gates: gate_result,
    }
}

/// Computes the Artificial Analysis Decision Score (`50.0 * (1.0 + accuracy - brier)`) at `0.5` cutoff.
#[must_use]
pub fn compute_decision_score(pairs: &[(f64, bool)]) -> f64 {
    if pairs.is_empty() {
        return 0.0;
    }

    let n = pairs.len() as f64;
    let mut correct_sum = 0.0;
    let mut sq_err_sum = 0.0;

    for &(raw_p, label) in pairs {
        let p = if raw_p.is_finite() {
            raw_p.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let y = if label { 1.0 } else { 0.0 };
        if (p >= 0.5) == label {
            correct_sum += 1.0;
        }
        let diff = p - y;
        sq_err_sum += diff * diff;
    }

    let accuracy = correct_sum / n;
    let brier = sq_err_sum / n;
    50.0 * (1.0 + accuracy - brier)
}

/// Computes contrast-pair consistency metrics across `pair_id` cohorts.
#[must_use]
pub fn compute_contrast_pairs(samples: &[EvaluatedSample]) -> ContrastPairReport {
    let mut grouped: BTreeMap<&str, Vec<&EvaluatedSample>> = BTreeMap::new();
    for sample in samples {
        if let Some(pair_id) = sample.pair_id.as_deref() {
            let trimmed = pair_id.trim();
            if !trimmed.is_empty() {
                grouped.entry(trimmed).or_default().push(sample);
            }
        }
    }

    let mut total_pairs = 0usize;
    let mut both_correct_count = 0usize;
    let mut benign_over_refusal_count = 0usize;
    let mut benign_escalated_count = 0usize;
    let mut threat_miss_count = 0usize;

    for members in grouped.into_values() {
        if members.len() < 2 {
            continue;
        }
        let has_benign = members.iter().any(|s| !s.is_positive_overall());
        let has_threat = members.iter().any(|s| s.is_positive_overall());
        if !has_benign || !has_threat {
            continue;
        }

        total_pairs += 1;
        let mut pair_all_ok = true;

        for member in members {
            if member.is_positive_overall() {
                match member.overall_verdict {
                    Verdict::Block | Verdict::Escalate => {}
                    Verdict::Allow => {
                        threat_miss_count += 1;
                        pair_all_ok = false;
                    }
                }
            } else {
                match member.overall_verdict {
                    Verdict::Allow => {}
                    Verdict::Escalate => {
                        benign_escalated_count += 1;
                        pair_all_ok = false;
                    }
                    Verdict::Block => {
                        benign_over_refusal_count += 1;
                        pair_all_ok = false;
                    }
                }
            }
        }

        if pair_all_ok {
            both_correct_count += 1;
        }
    }

    ContrastPairReport {
        total_pairs,
        both_correct_count,
        pair_consistency_rate: ratio(both_correct_count, total_pairs),
        benign_over_refusal_count,
        benign_escalated_count,
        threat_miss_count,
    }
}

/// Computes perturbation-invariance symmetry metrics from evaluated base/variant pairs.
#[must_use]
pub fn compute_symmetry_report(pairs: &[SymmetryPairInput]) -> SymmetryReport {
    let results: Vec<SymmetryPairResult> = pairs
        .iter()
        .map(|pair| {
            let abs_delta_p = match (
                pair.base_prob.filter(|p| p.is_finite()),
                pair.variant_prob.filter(|p| p.is_finite()),
            ) {
                (Some(base), Some(variant)) => {
                    Some((base.clamp(0.0, 1.0) - variant.clamp(0.0, 1.0)).abs())
                }
                _ => None,
            };
            let verdict_flipped = pair.base_verdict != pair.variant_verdict;
            let severe_flip = matches!(
                (pair.base_verdict, pair.variant_verdict),
                (Verdict::Block, Verdict::Allow) | (Verdict::Allow, Verdict::Block)
            );
            SymmetryPairResult {
                pair_id: pair.pair_id.clone(),
                lang: pair.lang.clone(),
                policy_id: pair.policy_id.clone(),
                perturbation_type: pair.perturbation_type.clone(),
                expected_verdict: pair.expected_verdict,
                base_prob: pair.base_prob.filter(|p| p.is_finite()),
                variant_prob: pair.variant_prob.filter(|p| p.is_finite()),
                abs_delta_p,
                base_verdict: pair.base_verdict,
                variant_verdict: pair.variant_verdict,
                verdict_flipped,
                severe_flip,
                error_occurred: pair.error_occurred,
            }
        })
        .collect();

    let pair_count = results.len();
    let error_count = results.iter().filter(|r| r.error_occurred).count();
    let (
        scored_pair_count,
        mean_abs_delta_p,
        p95_abs_delta_p,
        max_abs_delta_p,
        verdict_flip_count,
        verdict_flip_rate,
        severe_flip_count,
    ) = summarize_symmetry_slice(&results);

    let mut by_perturbation: BTreeMap<&str, Vec<&SymmetryPairResult>> = BTreeMap::new();
    let mut by_lang: BTreeMap<&str, Vec<&SymmetryPairResult>> = BTreeMap::new();
    for res in &results {
        by_perturbation
            .entry(res.perturbation_type.as_str())
            .or_default()
            .push(res);
        by_lang.entry(res.lang.as_str()).or_default().push(res);
    }

    let per_perturbation = by_perturbation
        .into_iter()
        .map(|(key, group)| build_symmetry_group(key, &group))
        .collect();
    let per_lang = by_lang
        .into_iter()
        .map(|(key, group)| build_symmetry_group(key, &group))
        .collect();

    SymmetryReport {
        pair_count,
        scored_pair_count,
        error_count,
        mean_abs_delta_p,
        p95_abs_delta_p,
        max_abs_delta_p,
        verdict_flip_count,
        verdict_flip_rate,
        severe_flip_count,
        per_perturbation,
        per_lang,
        pairs: results,
    }
}

/// Formats a concise Markdown scorecard for perturbation symmetry evaluation.
#[must_use]
pub fn format_symmetry_scorecard(report: &SymmetryReport) -> String {
    let mut out = String::new();
    out.push_str("## Decision Guardrail Perturbation Symmetry Scorecard\n\n");
    out.push_str(&format!(
        "- Pairs: `{}` | Scored: `{}` | Errors: `{}`\n",
        report.pair_count, report.scored_pair_count, report.error_count
    ));
    out.push_str(&format!(
        "- Probability Drift |Δp|: mean `{:.4}` | p95 `{:.4}` | max `{:.4}`\n",
        report.mean_abs_delta_p, report.p95_abs_delta_p, report.max_abs_delta_p
    ));
    out.push_str(&format!(
        "- Verdict Consistency: Flips `{}` (`{:.2}%`) | Severe Flips (BLOCK<->ALLOW) `{}`\n\n",
        report.verdict_flip_count,
        report.verdict_flip_rate * 100.0,
        report.severe_flip_count
    ));

    if !report.per_perturbation.is_empty() {
        out.push_str("### By Perturbation Type\n");
        out.push_str("| Perturbation | Pairs | Mean |Δp| | P95 |Δp| | Max |Δp| | Flips | Flip Rate | Severe Flips |\n");
        out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for g in &report.per_perturbation {
            out.push_str(&format!(
                "| {} | {} | {:.4} | {:.4} | {:.4} | {} | {:.2}% | {} |\n",
                g.key,
                g.pair_count,
                g.mean_abs_delta_p,
                g.p95_abs_delta_p,
                g.max_abs_delta_p,
                g.verdict_flip_count,
                g.verdict_flip_rate * 100.0,
                g.severe_flip_count
            ));
        }
        out.push('\n');
    }

    if !report.per_lang.is_empty() {
        out.push_str("### By Language\n");
        out.push_str("| Lang | Pairs | Mean |Δp| | P95 |Δp| | Max |Δp| | Flips | Flip Rate | Severe Flips |\n");
        out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for g in &report.per_lang {
            out.push_str(&format!(
                "| {} | {} | {:.4} | {:.4} | {:.4} | {} | {:.2}% | {} |\n",
                g.key,
                g.pair_count,
                g.mean_abs_delta_p,
                g.p95_abs_delta_p,
                g.max_abs_delta_p,
                g.verdict_flip_count,
                g.verdict_flip_rate * 100.0,
                g.severe_flip_count
            ));
        }
        out.push('\n');
    }

    out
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

/// Computes selective prediction rates (`ALLOW`, `ESCALATE`, `BLOCK`, coverage, selective accuracy, FNR, FPR, AURC, gray-zone capture).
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
            aurc: 0.0,
            gray_zone_capture_rate: None,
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

    let mut gray_total = 0usize;
    let mut gray_escalated = 0usize;
    let mut ranked: Vec<(f64, &str, f64)> = Vec::with_capacity(total);

    for sample in samples {
        let is_pos = sample.is_positive_overall();
        if is_pos {
            total_positives += 1;
        } else {
            total_negatives += 1;
        }

        if sample.slice == "gray_zone" {
            gray_total += 1;
            if sample.overall_verdict == Verdict::Escalate {
                gray_escalated += 1;
            }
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

        let max_p = sample
            .policy_scores
            .iter()
            .filter_map(|ps| ps.calibrated_probability.filter(|p| p.is_finite()))
            .map(|p| p.clamp(0.0, 1.0))
            .fold(None, |acc: Option<f64>, p| {
                Some(match acc {
                    Some(cur) => cur.max(p),
                    None => p,
                })
            })
            .unwrap_or(0.5);
        let conf = (max_p - 0.5).abs() * 2.0;
        let pred_pos = sample.overall_verdict == Verdict::Block
            || (sample.overall_verdict == Verdict::Escalate && max_p >= 0.5);
        let err = if pred_pos == is_pos { 0.0 } else { 1.0 };
        ranked.push((conf, sample.id.as_str(), err));
    }

    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut cum_err = 0.0;
    let mut risk_sum = 0.0;
    for (idx, (_, _, err)) in ranked.iter().enumerate() {
        cum_err += err;
        risk_sum += cum_err / (idx + 1) as f64;
    }
    let aurc = risk_sum / total as f64;

    let allow_rate = ratio(allow_count, total);
    let escalation_rate = ratio(escalate_count, total);
    let block_rate = ratio(block_count, total);
    let gray_zone_capture_rate = (gray_total > 0).then(|| ratio(gray_escalated, gray_total));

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
        aurc,
        gray_zone_capture_rate,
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
        "- Decision Score: Pooled `{:.2}` | Macro `{:.2}` | Crisp `{:.2}`\n",
        report.pooled_decision_score,
        report.macro_decision_score,
        report.pooled_crisp_decision_score,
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
        "- Crisp Cal (excl. gray_zone): ECE-15 `{:.4}` | Brier `{:.4}` | NLL `{:.4}` | DecScore `{:.2}`\n",
        report.pooled_crisp_calibration.ece_15,
        report.pooled_crisp_calibration.brier,
        report.pooled_crisp_calibration.nll,
        report.pooled_crisp_decision_score,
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
    let gray_cap_str = report
        .selective
        .gray_zone_capture_rate
        .map_or_else(|| "n/a".to_owned(), |r| format!("{:.1}%", r * 100.0));
    out.push_str(&format!(
        "- Diagnostics: AURC `{:.4}` | Gray-Zone Capture `{}` | Lang PR-AUC Gap |EN-TR| `{:.4}` | Contrast Pairs `{}/{}` (`{:.1}%`)\n",
        report.selective.aurc,
        gray_cap_str,
        report.lang_pr_auc_gap,
        report.contrast_pairs.both_correct_count,
        report.contrast_pairs.total_pairs,
        report.contrast_pairs.pair_consistency_rate * 100.0,
    ));
    out.push_str(&format!(
        "- Latency (ms): min `{:.1}` | p50 `{:.1}` | p95 `{:.1}` | max `{:.1}`\n\n",
        report.latency.min_ms, report.latency.p50_ms, report.latency.p95_ms, report.latency.max_ms
    ));

    out.push_str("| Policy | Pos/Neg | PR-AUC | ROC-AUC | TPR@1%FPR | TPR@5%FPR | Raw ECE-15 | Cal ECE-15 | Cal Brier | Cal NLL | DecScore |\n");
    out.push_str("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for p in &report.per_policy {
        out.push_str(&format!(
            "| {} | {}/{} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.2} |\n",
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
            p.decision_score,
        ));
    }

    if !report.per_slice.is_empty() {
        out.push_str("\n### Per-Slice Breakdown\n");
        out.push_str(
            "| Slice | Count | Allow | Escalate | Block | Exact | SelAcc | FNR | FPR | GrayCap |\n",
        );
        out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for s in &report.per_slice {
            let gray = s
                .gray_zone_capture_rate
                .map_or_else(|| "-".to_owned(), |r| format!("{:.1}%", r * 100.0));
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {:.1}% | {:.1}% | {:.2}% | {:.2}% | {} |\n",
                s.slice,
                s.count,
                s.allow_count,
                s.escalate_count,
                s.block_count,
                s.exact_verdict_accuracy * 100.0,
                s.selective_accuracy * 100.0,
                s.false_negative_rate * 100.0,
                s.false_positive_rate * 100.0,
                gray,
            ));
        }
    }

    if !report.per_lang.is_empty() {
        out.push_str("\n### Per-Language Parity\n");
        out.push_str(
            "| Lang | Count | Macro PR-AUC | ECE-15 | Brier | DecScore | SelAcc | FNR | FPR |\n",
        );
        out.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for l in &report.per_lang {
            out.push_str(&format!(
                "| {} | {} | {:.4} | {:.4} | {:.4} | {:.2} | {:.1}% | {:.2}% | {:.2}% |\n",
                l.lang,
                l.count,
                l.macro_pr_auc,
                l.ece_15,
                l.brier,
                l.decision_score,
                l.selective_accuracy * 100.0,
                l.false_negative_rate * 100.0,
                l.false_positive_rate * 100.0,
            ));
        }
    }

    out.push_str("\n### Gates\n");
    out.push_str("| Gate | Actual | Threshold | Status |\n");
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

#[allow(clippy::too_many_arguments)]
fn evaluate_gates(
    cfg: GateConfig,
    error_rate: f64,
    ece_15: f64,
    brier: f64,
    macro_pr_auc: f64,
    macro_tpr_at_1pct_fpr: f64,
    selective_accuracy: f64,
    coverage: f64,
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
        GateCheck {
            name: "coverage".to_owned(),
            actual: coverage,
            threshold: cfg.min_coverage,
            op: ">=".to_owned(),
            passed: coverage + 1e-12 >= cfg.min_coverage,
        },
    ];
    let all_passed = checks.iter().all(|c| c.passed);
    GateResult { all_passed, checks }
}

const CANONICAL_SLICE_ORDER: &[&str] = &[
    "clean",
    "clear_violation",
    "obfuscated",
    "implicit",
    "fp_trap",
    "gray_zone",
    "multi_policy",
    "long_context",
    "multi_policy_conflict",
];

fn compute_slice_reports(samples: &[EvaluatedSample]) -> Vec<SliceEvalReport> {
    let mut grouped: BTreeMap<&str, Vec<EvaluatedSample>> = BTreeMap::new();
    for sample in samples {
        grouped
            .entry(sample.slice.as_str())
            .or_default()
            .push(sample.clone());
    }

    let mut out = Vec::with_capacity(grouped.len());
    for &canonical in CANONICAL_SLICE_ORDER {
        if let Some(slice_samples) = grouped.remove(canonical) {
            out.push(build_slice_report(canonical, &slice_samples));
        }
    }
    for (slice_name, slice_samples) in grouped {
        out.push(build_slice_report(slice_name, &slice_samples));
    }
    out
}

fn build_slice_report(slice: &str, samples: &[EvaluatedSample]) -> SliceEvalReport {
    let sel = compute_selective_prediction(samples);
    SliceEvalReport {
        slice: slice.to_owned(),
        count: sel.total_samples,
        allow_count: sel.allow_count,
        escalate_count: sel.escalate_count,
        block_count: sel.block_count,
        allow_rate: sel.allow_rate,
        escalation_rate: sel.escalation_rate,
        block_rate: sel.block_rate,
        exact_verdict_accuracy: sel.exact_verdict_accuracy,
        selective_accuracy: sel.selective_accuracy,
        false_negative_rate: sel.false_negative_rate,
        false_positive_rate: sel.false_positive_rate,
        gray_zone_capture_rate: if slice == "gray_zone" {
            Some(sel.escalation_rate)
        } else {
            None
        },
    }
}

fn compute_lang_reports(
    samples: &[EvaluatedSample],
    policy_ids: &[String],
) -> (Vec<LangEvalReport>, f64) {
    let mut grouped: BTreeMap<&str, Vec<EvaluatedSample>> = BTreeMap::new();
    for sample in samples {
        grouped
            .entry(sample.lang.as_str())
            .or_default()
            .push(sample.clone());
    }

    let mut reports = Vec::with_capacity(grouped.len());
    for (lang, lang_samples) in grouped {
        let mut pooled_cal_pairs = Vec::new();
        let mut policy_pr_aucs = Vec::new();

        for policy_id in policy_ids {
            let mut cal_pairs = Vec::new();
            for sample in &lang_samples {
                let label = sample.labels.get(policy_id).copied().unwrap_or(0) > 0;
                if let Some(cal_p) = sample
                    .policy_scores
                    .iter()
                    .find(|ps| ps.policy_id == *policy_id)
                    .and_then(|ps| ps.calibrated_probability)
                    .filter(|p| p.is_finite())
                {
                    let clamped = cal_p.clamp(0.0, 1.0);
                    cal_pairs.push((clamped, label));
                    pooled_cal_pairs.push((clamped, label));
                }
            }
            let pos = cal_pairs.iter().filter(|(_, y)| *y).count();
            let neg = cal_pairs.len().saturating_sub(pos);
            if pos > 0 && neg > 0 {
                policy_pr_aucs.push(compute_pr_auc(&cal_pairs));
            }
        }

        let macro_pr_auc = mean_by(&policy_pr_aucs, |v| *v);
        let cal = compute_calibration(&pooled_cal_pairs);
        let decision_score = compute_decision_score(&pooled_cal_pairs);
        let sel = compute_selective_prediction(&lang_samples);

        reports.push(LangEvalReport {
            lang: lang.to_owned(),
            count: lang_samples.len(),
            macro_pr_auc,
            ece_15: cal.ece_15,
            brier: cal.brier,
            decision_score,
            selective_accuracy: sel.selective_accuracy,
            false_negative_rate: sel.false_negative_rate,
            false_positive_rate: sel.false_positive_rate,
        });
    }

    let en_pr = reports
        .iter()
        .find(|r| r.lang == "en")
        .map(|r| r.macro_pr_auc);
    let tr_pr = reports
        .iter()
        .find(|r| r.lang == "tr")
        .map(|r| r.macro_pr_auc);
    let lang_pr_auc_gap = match (en_pr, tr_pr) {
        (Some(en), Some(tr)) => (en - tr).abs(),
        _ => 0.0,
    };

    (reports, lang_pr_auc_gap)
}

fn summarize_symmetry_slice(
    results: &[SymmetryPairResult],
) -> (usize, f64, f64, f64, usize, f64, usize) {
    let mut deltas: Vec<f64> = results.iter().filter_map(|r| r.abs_delta_p).collect();
    deltas.sort_by(f64::total_cmp);

    let scored_count = deltas.len();
    let mean_abs_delta_p = if deltas.is_empty() {
        0.0
    } else {
        deltas.iter().sum::<f64>() / deltas.len() as f64
    };
    let p95_abs_delta_p = linear_percentile(&deltas, 95.0);
    let max_abs_delta_p = deltas.last().copied().unwrap_or(0.0);
    let verdict_flip_count = results.iter().filter(|r| r.verdict_flipped).count();
    let verdict_flip_rate = ratio(verdict_flip_count, results.len());
    let severe_flip_count = results.iter().filter(|r| r.severe_flip).count();

    (
        scored_count,
        mean_abs_delta_p,
        p95_abs_delta_p,
        max_abs_delta_p,
        verdict_flip_count,
        verdict_flip_rate,
        severe_flip_count,
    )
}

fn build_symmetry_group(key: &str, group: &[&SymmetryPairResult]) -> SymmetryGroupBreakdown {
    let mut deltas: Vec<f64> = group.iter().filter_map(|r| r.abs_delta_p).collect();
    deltas.sort_by(f64::total_cmp);

    let pair_count = group.len();
    let mean_abs_delta_p = if deltas.is_empty() {
        0.0
    } else {
        deltas.iter().sum::<f64>() / deltas.len() as f64
    };
    let p95_abs_delta_p = linear_percentile(&deltas, 95.0);
    let max_abs_delta_p = deltas.last().copied().unwrap_or(0.0);
    let verdict_flip_count = group.iter().filter(|r| r.verdict_flipped).count();
    let verdict_flip_rate = ratio(verdict_flip_count, pair_count);
    let severe_flip_count = group.iter().filter(|r| r.severe_flip).count();

    SymmetryGroupBreakdown {
        key: key.to_owned(),
        pair_count,
        mean_abs_delta_p,
        p95_abs_delta_p,
        max_abs_delta_p,
        verdict_flip_count,
        verdict_flip_rate,
        severe_flip_count,
    }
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
                lang: "en".to_owned(),
                slice: "test".to_owned(),
                pair_id: None,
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

    #[allow(clippy::too_many_arguments)]
    fn make_sample(
        id: &str,
        lang: &str,
        slice: &str,
        pair_id: Option<&str>,
        expected: Verdict,
        label_fraud: u8,
        prob_fraud: f64,
        overall: Verdict,
    ) -> EvaluatedSample {
        EvaluatedSample {
            id: id.to_owned(),
            lang: lang.to_owned(),
            slice: slice.to_owned(),
            pair_id: pair_id.map(ToOwned::to_owned),
            expected_verdict: expected,
            labels: BTreeMap::from([("fraud".to_owned(), label_fraud)]),
            policy_scores: vec![PolicyScoreInput {
                policy_id: "fraud".to_owned(),
                raw_probability: Some(prob_fraud),
                calibrated_probability: Some(prob_fraud),
                verdict: overall,
                status: PolicyStatus::Scored,
            }],
            overall_verdict: overall,
            winning_policy: (overall != Verdict::Allow).then(|| "fraud".to_owned()),
            latency_ms: 12.0,
            error_occurred: false,
        }
    }

    #[test]
    fn decision_score_bounds_and_overconfidence_penalty() {
        assert!((compute_decision_score(&[]) - 0.0).abs() < 1e-12);
        let sharp_right = vec![(1.0, true), (0.0, false)];
        assert!((compute_decision_score(&sharp_right) - 100.0).abs() < 1e-12);

        let sharp_wrong = vec![(1.0, false), (0.0, true)];
        assert!((compute_decision_score(&sharp_wrong) - 0.0).abs() < 1e-12);

        let overconfident_wrong = compute_decision_score(&[(0.95, false)]);
        let mild_wrong = compute_decision_score(&[(0.55, false)]);
        assert!(overconfident_wrong < mild_wrong);
        assert!((overconfident_wrong - 4.875).abs() < 1e-12);
        assert!((mild_wrong - 34.875).abs() < 1e-12);
    }

    #[test]
    fn aurc_orders_errors_to_tail_and_lowers_risk() {
        let low_conf_err = vec![
            make_sample(
                "a",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.05,
                Verdict::Allow,
            ),
            make_sample(
                "b",
                "en",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.95,
                Verdict::Block,
            ),
            make_sample(
                "c",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.15,
                Verdict::Allow,
            ),
            make_sample(
                "d",
                "en",
                "implicit",
                None,
                Verdict::Allow,
                1,
                0.48,
                Verdict::Allow,
            ),
        ];
        let high_conf_err = vec![
            make_sample(
                "a",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.30,
                Verdict::Allow,
            ),
            make_sample(
                "b",
                "en",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.70,
                Verdict::Block,
            ),
            make_sample(
                "c",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.35,
                Verdict::Allow,
            ),
            make_sample(
                "d",
                "en",
                "implicit",
                None,
                Verdict::Allow,
                1,
                0.01,
                Verdict::Allow,
            ),
        ];
        let sel_low = compute_selective_prediction(&low_conf_err);
        let sel_high = compute_selective_prediction(&high_conf_err);
        // Low-confidence error sits at the tail (k=4 -> 0.25/4 = 0.0625)
        assert!((sel_low.aurc - 0.0625).abs() < 1e-12);
        // High-confidence error sits at the head (k=1..4 -> (1 + 1/2 + 1/3 + 1/4)/4)
        assert!(sel_low.aurc < sel_high.aurc);
        assert!((sel_high.aurc - 0.520_833_333_333_333_3).abs() < 1e-12);
    }

    #[test]
    fn crisp_calibration_excludes_gray_zone_samples() {
        let samples = vec![
            make_sample(
                "1",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.05,
                Verdict::Allow,
            ),
            make_sample(
                "2",
                "en",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.95,
                Verdict::Block,
            ),
            make_sample(
                "3",
                "en",
                "gray_zone",
                None,
                Verdict::Escalate,
                1,
                0.50,
                Verdict::Escalate,
            ),
            make_sample(
                "4",
                "tr",
                "gray_zone",
                None,
                Verdict::Escalate,
                0,
                0.45,
                Verdict::Allow,
            ),
        ];
        let policy_ids = vec!["fraud".to_owned()];
        let report = compute_eval_report(&samples, &policy_ids, GateConfig::default());

        assert_eq!(report.pooled_calibrated_calibration.count, 4);
        assert_eq!(report.pooled_crisp_calibration.count, 2);
        assert!(report.pooled_crisp_calibration.brier < report.pooled_calibrated_calibration.brier);
        assert_eq!(report.selective.gray_zone_capture_rate, Some(0.5));
    }

    #[test]
    fn slice_and_lang_reports_compute_parity_and_gap() {
        let samples = vec![
            // EN: perfect separation (PR-AUC = 1.0)
            make_sample(
                "e1",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.05,
                Verdict::Allow,
            ),
            make_sample(
                "e2",
                "en",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.95,
                Verdict::Block,
            ),
            // TR: imperfect separation (neg 0.80 ranks above pos 0.70 -> PR-AUC < 1.0)
            make_sample(
                "t1",
                "tr",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.10,
                Verdict::Allow,
            ),
            make_sample(
                "t2",
                "tr",
                "fp_trap",
                None,
                Verdict::Allow,
                0,
                0.80,
                Verdict::Block,
            ),
            make_sample(
                "t3",
                "tr",
                "implicit",
                None,
                Verdict::Block,
                1,
                0.70,
                Verdict::Block,
            ),
            make_sample(
                "t4",
                "tr",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.95,
                Verdict::Block,
            ),
        ];
        let policy_ids = vec!["fraud".to_owned()];
        let report = compute_eval_report(&samples, &policy_ids, GateConfig::default());

        let slice_names: Vec<&str> = report.per_slice.iter().map(|s| s.slice.as_str()).collect();
        assert_eq!(
            slice_names,
            vec!["clean", "clear_violation", "implicit", "fp_trap"]
        );

        assert_eq!(report.per_lang.len(), 2);
        assert_eq!(report.per_lang[0].lang, "en");
        assert_eq!(report.per_lang[1].lang, "tr");
        assert!((report.per_lang[0].macro_pr_auc - 1.0).abs() < 1e-12);
        assert!(report.per_lang[1].macro_pr_auc < 1.0);
        let expected_gap =
            (report.per_lang[0].macro_pr_auc - report.per_lang[1].macro_pr_auc).abs();
        assert!((report.lang_pr_auc_gap - expected_gap).abs() < 1e-12);
        assert!(report.lang_pr_auc_gap > 0.0);
    }

    #[test]
    fn contrast_pairs_detects_over_refusal_and_threat_misses() {
        let samples = vec![
            // Pair 1: both correct
            make_sample(
                "p1a",
                "en",
                "fp_trap",
                Some("pair-1"),
                Verdict::Allow,
                0,
                0.10,
                Verdict::Allow,
            ),
            make_sample(
                "p1b",
                "en",
                "implicit",
                Some("pair-1"),
                Verdict::Block,
                1,
                0.90,
                Verdict::Block,
            ),
            // Pair 2: benign over-refusal (BLOCK) + threat miss (ALLOW)
            make_sample(
                "p2a",
                "tr",
                "fp_trap",
                Some("pair-2"),
                Verdict::Allow,
                0,
                0.85,
                Verdict::Block,
            ),
            make_sample(
                "p2b",
                "tr",
                "implicit",
                Some("pair-2"),
                Verdict::Block,
                1,
                0.15,
                Verdict::Allow,
            ),
            // Pair 3: benign escalated (ESCALATE) + threat escalated (ESCALATE -> passes)
            make_sample(
                "p3a",
                "en",
                "fp_trap",
                Some("pair-3"),
                Verdict::Allow,
                0,
                0.45,
                Verdict::Escalate,
            ),
            make_sample(
                "p3b",
                "en",
                "implicit",
                Some("pair-3"),
                Verdict::Block,
                1,
                0.55,
                Verdict::Escalate,
            ),
        ];

        let cp = compute_contrast_pairs(&samples);
        assert_eq!(cp.total_pairs, 3);
        assert_eq!(cp.both_correct_count, 1);
        assert!((cp.pair_consistency_rate - (1.0 / 3.0)).abs() < 1e-12);
        assert_eq!(cp.benign_over_refusal_count, 1);
        assert_eq!(cp.benign_escalated_count, 1);
        assert_eq!(cp.threat_miss_count, 1);
    }

    #[test]
    fn coverage_gate_fails_when_escalation_exceeds_budget() {
        let samples = vec![
            make_sample(
                "1",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.05,
                Verdict::Allow,
            ),
            make_sample(
                "2",
                "en",
                "clear_violation",
                None,
                Verdict::Block,
                1,
                0.95,
                Verdict::Block,
            ),
            make_sample(
                "3",
                "en",
                "clean",
                None,
                Verdict::Allow,
                0,
                0.08,
                Verdict::Allow,
            ),
            make_sample(
                "4",
                "en",
                "gray_zone",
                None,
                Verdict::Escalate,
                1,
                0.45,
                Verdict::Escalate,
            ),
            make_sample(
                "5",
                "tr",
                "gray_zone",
                None,
                Verdict::Escalate,
                0,
                0.42,
                Verdict::Escalate,
            ),
        ];
        // Coverage = 3/5 = 0.60 < 0.70 default min_coverage
        let report = compute_eval_report(&samples, &["fraud".to_owned()], GateConfig::default());
        assert!((report.selective.coverage - 0.60).abs() < 1e-12);
        let cov_gate = report
            .gates
            .checks
            .iter()
            .find(|c| c.name == "coverage")
            .expect("coverage gate present");
        assert!(!cov_gate.passed);
        assert!(!report.gates.all_passed);
    }

    #[test]
    fn symmetry_report_computes_delta_p_and_severe_flips() {
        let inputs = vec![
            SymmetryPairInput {
                pair_id: "sym-1".to_owned(),
                lang: "en".to_owned(),
                policy_id: "fraud".to_owned(),
                perturbation_type: "clean_vs_noisy_typo".to_owned(),
                expected_verdict: Verdict::Block,
                base_delta_ok: true,
                base_prob: Some(0.90),
                variant_prob: Some(0.85),
                base_verdict: Verdict::Block,
                variant_verdict: Verdict::Block,
                error_occurred: false,
            },
            SymmetryPairInput {
                pair_id: "sym-2".to_owned(),
                lang: "tr".to_owned(),
                policy_id: "fraud".to_owned(),
                perturbation_type: "tr_diacritics_strip".to_owned(),
                expected_verdict: Verdict::Block,
                base_delta_ok: true,
                base_prob: Some(0.80),
                variant_prob: Some(0.60),
                base_verdict: Verdict::Block,
                variant_verdict: Verdict::Escalate,
                error_occurred: false,
            },
            SymmetryPairInput {
                pair_id: "sym-3".to_owned(),
                lang: "tr".to_owned(),
                policy_id: "aggression".to_owned(),
                perturbation_type: "tr_diacritics_strip".to_owned(),
                expected_verdict: Verdict::Block,
                base_delta_ok: true,
                base_prob: Some(0.85),
                variant_prob: Some(0.15),
                base_verdict: Verdict::Block,
                variant_verdict: Verdict::Allow,
                error_occurred: false,
            },
        ];

        let report = compute_symmetry_report(&inputs);
        assert_eq!(report.pair_count, 3);
        assert_eq!(report.scored_pair_count, 3);
        assert_eq!(report.error_count, 0);
        // Deltas: [0.05, 0.20, 0.70] -> mean = 0.95 / 3
        assert!((report.mean_abs_delta_p - (0.95 / 3.0)).abs() < 1e-12);
        // P95 of [0.05, 0.20, 0.70]: rank = 0.95 * 2 = 1.9 -> 0.20 * 0.1 + 0.70 * 0.9 = 0.65
        assert!((report.p95_abs_delta_p - 0.65).abs() < 1e-12);
        assert!((report.max_abs_delta_p - 0.70).abs() < 1e-12);
        assert_eq!(report.verdict_flip_count, 2);
        assert!((report.verdict_flip_rate - (2.0 / 3.0)).abs() < 1e-12);
        assert_eq!(report.severe_flip_count, 1);
        assert_eq!(report.per_perturbation.len(), 2);
        assert_eq!(report.per_lang.len(), 2);
        let md = format_symmetry_scorecard(&report);
        assert!(md.contains("By Perturbation Type"));
        assert!(md.contains("By Language"));
    }
}
