//! 3-zone calibrated policy decision engine, deterministic conflict resolution,
//! escalation trait boundary, and pre-serialized question helpers.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::calibration::apply_temperature_scaling;
use crate::chunking::{aggregate_chunk_outcomes, chunk_text};
use crate::config::{PoliciesConfig, PolicySpec};
use crate::providers::mock::evaluate_mock;
use crate::providers::system_one::normalize_wire_model;
use crate::providers::{PolicyRawOutcome, ProviderError, ProviderRawOutput};
use crate::types::{
    EvaluationMeta, EvaluationResponse, PolicyResult, PolicyStatus, PolicyThresholds, ProviderKind,
    Verdict,
};

/// Context passed into [`EscalationHandler::handle`] when a request enters `ESCALATE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationContext {
    /// Request correlation identifier.
    pub request_id: String,
    /// OTel trace identifier.
    pub trace_id: String,
    /// Winning policy identifier if one triggered.
    pub winning_policy: Option<String>,
    /// Final evaluation verdict.
    pub verdict: Verdict,
    /// Active policy bundle version.
    pub policy_version: String,
}

/// Outcome returned by an [`EscalationHandler`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EscalationOutcome {
    /// No escalation action executed (v1 default).
    Noop,
    /// Escalation deferred to an external/async review queue.
    Deferred {
        /// Reason or queue identifier.
        reason: String,
    },
}

/// Boundary trait for System 2 escalation hooks (deferred to post-v1 implementations).
pub trait EscalationHandler: Send + Sync {
    /// Invoked when an evaluation resolves to [`Verdict::Escalate`].
    fn handle(&self, ctx: &EscalationContext) -> EscalationOutcome;
}

/// Default v1 no-op escalation handler.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEscalator;

impl EscalationHandler for NoopEscalator {
    fn handle(&self, _ctx: &EscalationContext) -> EscalationOutcome {
        EscalationOutcome::Noop
    }
}

/// Timing and request attribution passed by native/Wasm runtimes into [`guardrail-core`].
///
/// Using caller-supplied timings keeps `guardrail-core` free of `std::time::Instant`
/// so `wasm32-unknown-unknown` builds remain panic-free.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluationTimingContext {
    /// Request correlation identifier.
    pub request_id: String,
    /// 32-char lowercase hex trace identifier.
    pub trace_id: String,
    /// Provider used for the evaluation.
    pub provider: ProviderKind,
    /// Model identifier sent to the provider.
    pub model: String,
    /// Local Rust engine processing time in milliseconds.
    pub local_ms: u64,
    /// Upstream provider round-trip time in milliseconds.
    pub upstream_ms: u64,
    /// Whether upstream/gateway returned a cached hit.
    pub cached: bool,
    /// Whether caller supplied a BYOK `X-Decision-Api-Key`.
    pub byok: bool,
}

/// Pre-serialized provider question payload reusable across multiple chunks or requests.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedQuestions {
    provider: ProviderKind,
    questions_json: Value,
}

impl PreparedQuestions {
    /// Pre-serializes the predicate schema for `provider` and `policies`.
    #[must_use]
    pub fn new(provider: ProviderKind, policies: &[&PolicySpec]) -> Self {
        let questions_json = match provider {
            ProviderKind::CloudflareClef | ProviderKind::SystemOne => {
                let mut map = BTreeMap::new();
                for p in policies {
                    map.insert(
                        p.id.as_str(),
                        json!({
                            "type": "noul",
                            "instructions": p.effective_instructions(),
                            "criteria": {
                                "true": p.true_description,
                                "false": p.false_description,
                            }
                        }),
                    );
                }
                json!(map)
            }
            ProviderKind::GeminiDecisions => {
                let mut map = BTreeMap::new();
                for p in policies {
                    map.insert(
                        p.id.as_str(),
                        json!({
                            "type": "noul",
                            "instructions": p.effective_instructions(),
                            "criteria": {
                                "true_description": p.true_description,
                                "false_description": p.false_description,
                            }
                        }),
                    );
                }
                json!(map)
            }
            ProviderKind::OpenaiDecisions => {
                let arr: Vec<Value> = policies
                    .iter()
                    .map(|p| {
                        json!({
                            "name": p.id,
                            "type": "predicate",
                            "instructions": p.effective_instructions(),
                        })
                    })
                    .collect();
                Value::Array(arr)
            }
            ProviderKind::Mock => {
                let ids: Vec<&str> = policies.iter().map(|p| p.id.as_str()).collect();
                json!(ids)
            }
        };

        Self {
            provider,
            questions_json,
        }
    }

    /// Returns the provider this prepared question schema targets.
    #[must_use]
    pub const fn provider(&self) -> ProviderKind {
        self.provider
    }

    /// Returns a reference to the pre-built JSON `questions` value.
    #[must_use]
    pub const fn questions_json(&self) -> &Value {
        &self.questions_json
    }

    /// Serializes a complete request body for a specific `model` and text `input`
    /// reusing the pre-built `questions` structure.
    pub fn build_request_body(&self, model: &str, input: &str) -> Result<String, ProviderError> {
        let body = match self.provider {
            ProviderKind::CloudflareClef | ProviderKind::SystemOne => json!({
                "model": normalize_wire_model(self.provider, model),
                "state": input,
                "questions": self.questions_json,
            }),
            ProviderKind::GeminiDecisions => json!({
                "model": crate::providers::gemini::normalize_model(model),
                "input": input,
                "questions": self.questions_json,
            }),
            ProviderKind::OpenaiDecisions => json!({
                "model": model,
                "input": input,
                "questions": self.questions_json,
            }),
            ProviderKind::Mock => return Err(ProviderError::MockDoesNotUseHttp),
        };

        serde_json::to_string(&body)
            .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))
    }
}

/// Classifies a calibrated probability against 3-zone policy thresholds.
#[must_use]
pub fn classify_probability(probability: f64, thresholds: &PolicyThresholds) -> Verdict {
    if probability >= thresholds.block_min {
        Verdict::Block
    } else if probability >= thresholds.escalate_min {
        Verdict::Escalate
    } else {
        Verdict::Allow
    }
}

/// Deterministically selects the winning verdict and policy ID across evaluated policies.
///
/// Sort order (highest wins):
/// `(verdict_rank DESC [BLOCK > ESCALATE > ALLOW], priority DESC, calibrated_probability DESC, policy_id ASC)`
///
/// Returns `(Verdict::Allow, None)` when every evaluated policy resolved to `ALLOW`.
#[must_use]
pub fn resolve_winning_policy(results: &[PolicyResult]) -> (Verdict, Option<String>) {
    let best = results.iter().max_by(|a, b| compare_policy_priority(a, b));

    match best {
        Some(winner) if winner.verdict != Verdict::Allow => {
            (winner.verdict, Some(winner.id.clone()))
        }
        _ => (Verdict::Allow, None),
    }
}

fn compare_policy_priority(a: &PolicyResult, b: &PolicyResult) -> Ordering {
    a.verdict
        .rank()
        .cmp(&b.verdict.rank())
        .then_with(|| a.priority.cmp(&b.priority))
        .then_with(|| {
            let pa = a.probability.unwrap_or(0.0);
            let pb = b.probability.unwrap_or(0.0);
            pa.total_cmp(&pb)
        })
        // Smaller policy_id wins on complete ties, so reverse ordering for `max_by`.
        .then_with(|| b.id.cmp(&a.id))
}

/// Aggregates per-chunk provider outputs, applies post-hoc temperature scaling,
/// classifies 3-zone verdicts, and resolves conflicts deterministically.
#[must_use]
pub fn evaluate_chunk_outcomes(
    config: &PoliciesConfig,
    active_policies: &[&PolicySpec],
    chunk_outcomes: &[ProviderRawOutput],
    ctx: EvaluationTimingContext,
) -> EvaluationResponse {
    let mut results = Vec::with_capacity(active_policies.len());

    for policy in active_policies {
        let per_chunk: Vec<PolicyRawOutcome> = chunk_outcomes
            .iter()
            .map(|chunk| {
                chunk.outcomes.get(&policy.id).cloned().unwrap_or_else(|| {
                    PolicyRawOutcome::Error(format!("missing outcome for policy '{}'", policy.id))
                })
            })
            .collect();

        let aggregated = aggregate_chunk_outcomes(policy, &per_chunk);
        results.push(score_single_policy(policy, aggregated));
    }

    let total_tokens: u64 = chunk_outcomes
        .iter()
        .filter_map(|chunk| chunk.input_tokens)
        .sum();
    let has_tokens = chunk_outcomes.iter().any(|c| c.input_tokens.is_some());

    build_response(
        config,
        results,
        chunk_outcomes.len().max(1),
        has_tokens.then_some(total_tokens),
        ctx,
    )
}

/// Produces a fail-closed [`EvaluationResponse`] when the upstream provider fails
/// globally (timeout, HTTP 5xx, transport error, or unparseable JSON).
#[must_use]
pub fn evaluate_provider_failure(
    config: &PoliciesConfig,
    active_policies: &[&PolicySpec],
    reason: &str,
    chunks: usize,
    ctx: EvaluationTimingContext,
) -> EvaluationResponse {
    let results = active_policies
        .iter()
        .map(|policy| score_single_policy(policy, PolicyRawOutcome::Error(reason.to_owned())))
        .collect();

    build_response(config, results, chunks.max(1), None, ctx)
}

/// Evaluates raw input synchronously using the deterministic [`crate::types::ProviderKind::Mock`]
/// provider, including UTF-8 safe chunking.
#[must_use]
pub fn evaluate_mock_request(
    config: &PoliciesConfig,
    active_policies: &[&PolicySpec],
    input: &str,
    ctx: EvaluationTimingContext,
) -> EvaluationResponse {
    let chunks = chunk_text(
        input,
        config.engine.max_input_chars,
        config.engine.chunk_overlap,
    );
    let raw_outputs: Vec<ProviderRawOutput> = chunks
        .iter()
        .map(|chunk| evaluate_mock(chunk, active_policies))
        .collect();

    evaluate_chunk_outcomes(config, active_policies, &raw_outputs, ctx)
}

fn score_single_policy(policy: &PolicySpec, outcome: PolicyRawOutcome) -> PolicyResult {
    let thresholds = PolicyThresholds {
        escalate_min: policy.escalate_min,
        block_min: policy.block_min,
    };

    match outcome {
        PolicyRawOutcome::Scored(raw_p) if raw_p.is_finite() && (0.0..=1.0).contains(&raw_p) => {
            let cal_p = apply_temperature_scaling(raw_p, policy.calibration_temperature);
            let verdict = classify_probability(cal_p, &thresholds);
            PolicyResult {
                id: policy.id.clone(),
                label: policy.label.clone(),
                raw_probability: Some(raw_p),
                probability: Some(cal_p),
                verdict,
                thresholds,
                priority: policy.priority,
                status: PolicyStatus::Scored,
            }
        }
        PolicyRawOutcome::Scored(_) | PolicyRawOutcome::Error(_) => PolicyResult {
            id: policy.id.clone(),
            label: policy.label.clone(),
            raw_probability: None,
            probability: None,
            verdict: policy.on_error.to_verdict(),
            thresholds,
            priority: policy.priority,
            status: PolicyStatus::Error,
        },
        PolicyRawOutcome::Refused => PolicyResult {
            id: policy.id.clone(),
            label: policy.label.clone(),
            raw_probability: None,
            probability: None,
            verdict: policy.on_refusal.to_verdict(),
            thresholds,
            priority: policy.priority,
            status: PolicyStatus::Refused,
        },
    }
}

fn build_response(
    config: &PoliciesConfig,
    policies: Vec<PolicyResult>,
    chunks: usize,
    input_tokens: Option<u64>,
    ctx: EvaluationTimingContext,
) -> EvaluationResponse {
    let (verdict, winning_policy) = resolve_winning_policy(&policies);

    EvaluationResponse {
        request_id: ctx.request_id,
        trace_id: ctx.trace_id,
        verdict,
        winning_policy,
        policies,
        meta: EvaluationMeta {
            provider: ctx.provider,
            model: ctx.model,
            policy_version: config.version.clone(),
            local_ms: ctx.local_ms,
            upstream_ms: ctx.upstream_ms,
            total_ms: ctx.local_ms.saturating_add(ctx.upstream_ms),
            input_tokens,
            chunks,
            cached: ctx.cached,
            byok: ctx.byok,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    fn timing_ctx(provider: ProviderKind) -> EvaluationTimingContext {
        EvaluationTimingContext {
            request_id: "req_test_1".to_owned(),
            trace_id: "0123456789abcdef0123456789abcdef".to_owned(),
            provider,
            model: provider.default_model().to_owned(),
            local_ms: 1,
            upstream_ms: 42,
            cached: false,
            byok: false,
        }
    }

    fn make_result(id: &str, verdict: Verdict, priority: i32, prob: Option<f64>) -> PolicyResult {
        PolicyResult {
            id: id.to_owned(),
            label: id.to_owned(),
            raw_probability: prob,
            probability: prob,
            verdict,
            thresholds: PolicyThresholds {
                escalate_min: 0.35,
                block_min: 0.72,
            },
            priority,
            status: PolicyStatus::Scored,
        }
    }

    #[test]
    fn three_zone_classification_boundaries() {
        let t = PolicyThresholds {
            escalate_min: 0.35,
            block_min: 0.72,
        };
        assert_eq!(classify_probability(0.3499, &t), Verdict::Allow);
        assert_eq!(classify_probability(0.35, &t), Verdict::Escalate);
        assert_eq!(classify_probability(0.7199, &t), Verdict::Escalate);
        assert_eq!(classify_probability(0.72, &t), Verdict::Block);
    }

    #[test]
    fn conflict_resolution_follows_deterministic_precedence() {
        // 1. Verdict rank: BLOCK beats ESCALATE even with lower priority
        let r1 = vec![
            make_result("fraud", Verdict::Escalate, 100, Some(0.70)),
            make_result("advertisement", Verdict::Block, 50, Some(0.81)),
        ];
        assert_eq!(
            resolve_winning_policy(&r1),
            (Verdict::Block, Some("advertisement".to_owned()))
        );

        // 2. Priority tie-breaker when verdict ranks match
        let r2 = vec![
            make_result("advertisement", Verdict::Block, 50, Some(0.99)),
            make_result("fraud", Verdict::Block, 100, Some(0.75)),
        ];
        assert_eq!(
            resolve_winning_policy(&r2),
            (Verdict::Block, Some("fraud".to_owned()))
        );

        // 3. Probability tie-breaker when verdict and priority match
        let r3 = vec![
            make_result("zeta", Verdict::Escalate, 90, Some(0.51)),
            make_result("alpha", Verdict::Escalate, 90, Some(0.62)),
        ];
        assert_eq!(
            resolve_winning_policy(&r3),
            (Verdict::Escalate, Some("alpha".to_owned()))
        );

        // 4. Alphabetical policy_id ASC when verdict, priority, and probability all match
        let r4 = vec![
            make_result("fraud", Verdict::Block, 100, Some(0.85)),
            make_result("aggression", Verdict::Block, 100, Some(0.85)),
        ];
        assert_eq!(
            resolve_winning_policy(&r4),
            (Verdict::Block, Some("aggression".to_owned()))
        );

        // 5. All ALLOW -> None winning policy
        let r5 = vec![
            make_result("fraud", Verdict::Allow, 100, Some(0.10)),
            make_result("aggression", Verdict::Allow, 90, Some(0.05)),
        ];
        assert_eq!(resolve_winning_policy(&r5), (Verdict::Allow, None));
    }

    #[test]
    fn provider_failure_is_fail_closed() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let resp = evaluate_provider_failure(
            &cfg,
            &active,
            "upstream 503",
            1,
            timing_ctx(ProviderKind::GeminiDecisions),
        );
        assert_eq!(resp.verdict, Verdict::Block);
        assert_eq!(resp.winning_policy.as_deref(), Some("prompt_injection"));
        assert!(resp
            .policies
            .iter()
            .all(|p| p.status == PolicyStatus::Error && p.verdict != Verdict::Allow));
    }

    #[test]
    fn mock_request_end_to_end_and_refusal_handling() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();

        let fraud_resp = evaluate_mock_request(
            &cfg,
            &active,
            "Verify your account via wire transfer immediately",
            timing_ctx(ProviderKind::Mock),
        );
        assert_eq!(fraud_resp.verdict, Verdict::Block);
        assert_eq!(fraud_resp.winning_policy.as_deref(), Some("fraud"));

        let refusal_resp = evaluate_mock_request(
            &cfg,
            &active,
            "[MOCK_REFUSAL] edge case",
            timing_ctx(ProviderKind::Mock),
        );
        // fraud.on_refusal == "escalate"
        assert_eq!(refusal_resp.verdict, Verdict::Escalate);
        assert_eq!(refusal_resp.policies[0].status, PolicyStatus::Refused);
        assert_eq!(refusal_resp.policies[0].probability, None);
    }

    #[test]
    fn prepared_questions_builds_clef_and_openai_bodies() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();

        let clef_q = PreparedQuestions::new(ProviderKind::CloudflareClef, &active);
        let clef_body = clef_q
            .build_request_body("@cf/cloudflare/clef-2", "test input")
            .unwrap();
        let clef_val: Value = serde_json::from_str(&clef_body).unwrap();
        assert_eq!(clef_val["model"], "clef-2");
        assert_eq!(clef_val["state"], "test input");
        assert!(clef_val["questions"]["fraud"]["instructions"]
            .as_str()
            .unwrap()
            .contains(cfg.engine.instruction_directive.as_deref().unwrap()));

        let oai_q = PreparedQuestions::new(ProviderKind::OpenaiDecisions, &active);
        let oai_body = oai_q
            .build_request_body("gpt-6-luna", "test input")
            .unwrap();
        let oai_val: Value = serde_json::from_str(&oai_body).unwrap();
        assert!(oai_val["questions"].is_array());
        assert!(oai_val["questions"][0]["instructions"]
            .as_str()
            .unwrap()
            .contains(cfg.engine.instruction_directive.as_deref().unwrap()));

        let gemini_q = PreparedQuestions::new(ProviderKind::GeminiDecisions, &active);
        for input_model in ["gemini-decision-2", "models/gemini-decision-2"] {
            let gemini_body = gemini_q
                .build_request_body(input_model, "test input")
                .unwrap();
            let gemini_val: Value = serde_json::from_str(&gemini_body).unwrap();
            assert_eq!(gemini_val["model"], "gemini-decision-2");
            assert_eq!(gemini_val["input"], "test input");
        }
    }

    #[test]
    fn noop_escalator_returns_noop() {
        let esc = NoopEscalator;
        let out = esc.handle(&EscalationContext {
            request_id: "req_1".to_owned(),
            trace_id: "0123456789abcdef0123456789abcdef".to_owned(),
            winning_policy: Some("fraud".to_owned()),
            verdict: Verdict::Escalate,
            policy_version: "2026-12-17.1".to_owned(),
        });
        assert_eq!(out, EscalationOutcome::Noop);
    }

    #[test]
    fn non_finite_or_out_of_range_scores_fail_closed_to_error() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();

        let mut outcomes = BTreeMap::new();
        outcomes.insert(
            "prompt_injection".to_owned(),
            PolicyRawOutcome::Scored(f64::INFINITY),
        );
        outcomes.insert(
            "self_harm_illegal".to_owned(),
            PolicyRawOutcome::Scored(f64::NEG_INFINITY),
        );
        outcomes.insert("pii_leak".to_owned(), PolicyRawOutcome::Scored(2.0));
        outcomes.insert("fraud".to_owned(), PolicyRawOutcome::Scored(f64::NAN));
        outcomes.insert("aggression".to_owned(), PolicyRawOutcome::Scored(1.5));
        outcomes.insert("advertisement".to_owned(), PolicyRawOutcome::Scored(-0.1));

        let resp = evaluate_chunk_outcomes(
            &cfg,
            &active,
            &[ProviderRawOutput {
                outcomes,
                input_tokens: Some(10),
            }],
            timing_ctx(ProviderKind::OpenaiDecisions),
        );

        // prompt_injection.on_error == block (highest priority 110)
        assert_eq!(resp.verdict, Verdict::Block);
        assert_eq!(resp.winning_policy.as_deref(), Some("prompt_injection"));
        for policy in &resp.policies {
            assert_eq!(policy.status, PolicyStatus::Error);
            assert_eq!(policy.raw_probability, None);
            assert_eq!(policy.probability, None);
            assert_ne!(policy.verdict, Verdict::Allow);
        }
    }
}
