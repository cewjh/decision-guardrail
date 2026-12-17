//! Pure `serde_json` Langfuse v4.100.0 OTLP/JSON trace and batch score builders.
//!
//! Intentionally zero-I/O and zero-clock: callers supply timestamps so this module
//! stays 100% `wasm32-unknown-unknown` portable and never embeds BYOK secrets.

use serde::Serialize;
use serde_json::{json, Value};

use crate::types::EvaluationResponse;

/// Optional Langfuse v4 Experiment span attributes used by `guardrail-eval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LangfuseExperimentMeta {
    /// Experiment run identifier (`langfuse.experiment.id`).
    pub experiment_id: String,
    /// Dataset identifier (`langfuse.experiment.dataset.id`).
    pub dataset_id: String,
    /// Dataset item identifier (`langfuse.experiment.item.id`).
    pub item_id: String,
    /// Root observation identifier (`langfuse.experiment.item.root_observation_id`).
    pub root_observation_id: String,
}

/// Caller-supplied trace timing and span context for OTLP/JSON serialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtlpTraceContext {
    /// 32-character lowercase hex trace ID.
    pub trace_id: String,
    /// 16-character lowercase hex span ID.
    pub span_id: String,
    /// Span name (e.g. `"guardrail.evaluate"`).
    pub span_name: String,
    /// Start timestamp in Unix nanoseconds.
    pub start_time_unix_nano: u64,
    /// End timestamp in Unix nanoseconds.
    pub end_time_unix_nano: u64,
    /// Optional Langfuse v4 Experiment metadata.
    pub experiment: Option<LangfuseExperimentMeta>,
}

/// Single Langfuse score item suitable for `POST /api/public/scores`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LangfuseScoreItem {
    /// Idempotent deterministic score ID (`{traceId}-{policyId}` or `{traceId}-verdict`).
    pub id: String,
    /// Associated trace ID.
    pub trace_id: String,
    /// Score metric name.
    pub name: String,
    /// Score value (`f64` for `NUMERIC`, string verdict for `CATEGORICAL`).
    pub value: Value,
    /// Langfuse score data type (`"NUMERIC"` or `"CATEGORICAL"`).
    pub data_type: &'static str,
}

/// Returns the mandatory Langfuse v4 OTLP/JSON request headers.
///
/// Always sets `x-langfuse-ingestion-version: 4` and `langfuse-project-id`
/// to avoid v4 ingestion queue delays.
#[must_use]
pub fn langfuse_v4_otlp_headers(
    auth_header_value: &str,
    project_id: &str,
) -> Vec<(&'static str, String)> {
    vec![
        ("Authorization", auth_header_value.to_owned()),
        ("langfuse-project-id", project_id.to_owned()),
        ("x-langfuse-ingestion-version", "4".to_owned()),
        ("Content-Type", "application/json".to_owned()),
    ]
}

/// Builds a lightweight OTLP/JSON `ExportTraceServiceRequest` payload for Langfuse v4.
///
/// Never includes BYOK secrets or raw sensitive headers.
#[must_use]
pub fn build_otlp_trace_payload(response: &EvaluationResponse, ctx: &OtlpTraceContext) -> Value {
    let mut attributes = vec![
        str_attr("guardrail.request_id", &response.request_id),
        str_attr("guardrail.verdict", response.verdict.as_str()),
        str_attr("guardrail.provider", response.meta.provider.as_str()),
        str_attr("guardrail.model", &response.meta.model),
        str_attr("guardrail.policy_version", &response.meta.policy_version),
        int_attr("guardrail.local_ms", response.meta.local_ms),
        int_attr("guardrail.upstream_ms", response.meta.upstream_ms),
        int_attr("guardrail.total_ms", response.meta.total_ms),
        int_attr("guardrail.chunks", response.meta.chunks as u64),
        bool_attr("guardrail.byok", response.meta.byok),
        bool_attr("guardrail.cached", response.meta.cached),
    ];

    if let Some(ref winner) = response.winning_policy {
        attributes.push(str_attr("guardrail.winning_policy", winner));
    }
    if let Some(tokens) = response.meta.input_tokens {
        attributes.push(int_attr("guardrail.input_tokens", tokens));
    }
    if let Some(ref exp) = ctx.experiment {
        attributes.push(str_attr("langfuse.experiment.id", &exp.experiment_id));
        attributes.push(str_attr("langfuse.experiment.dataset.id", &exp.dataset_id));
        attributes.push(str_attr("langfuse.experiment.item.id", &exp.item_id));
        attributes.push(str_attr(
            "langfuse.experiment.item.root_observation_id",
            &exp.root_observation_id,
        ));
    }

    json!({
        "resourceSpans": [
            {
                "resource": {
                    "attributes": [
                        str_attr("service.name", "decision-guardrail")
                    ]
                },
                "scopeSpans": [
                    {
                        "scope": {
                            "name": "guardrail-core",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "spans": [
                            {
                                "traceId": ctx.trace_id,
                                "spanId": ctx.span_id,
                                "name": ctx.span_name,
                                "kind": 2,
                                "startTimeUnixNano": ctx.start_time_unix_nano.to_string(),
                                "endTimeUnixNano": ctx.end_time_unix_nano.to_string(),
                                "attributes": attributes,
                                "status": { "code": 1 }
                            }
                        ]
                    }
                ]
            }
        ]
    })
}

/// Builds deterministic idempotent Langfuse score items for an evaluation response.
///
/// Emits one `NUMERIC` score per scored policy (`id = "{traceId}-{policyId}"`)
/// and one `CATEGORICAL` overall verdict score (`id = "{traceId}-verdict"`).
#[must_use]
pub fn build_langfuse_score_items(response: &EvaluationResponse) -> Vec<LangfuseScoreItem> {
    let mut items = Vec::with_capacity(response.policies.len() + 1);

    for policy in &response.policies {
        if let Some(prob) = policy.probability {
            items.push(LangfuseScoreItem {
                id: format!("{}-{}", response.trace_id, policy.id),
                trace_id: response.trace_id.clone(),
                name: format!("guardrail.policy.{}", policy.id),
                value: json!(prob),
                data_type: "NUMERIC",
            });
        }
    }

    items.push(LangfuseScoreItem {
        id: format!("{}-verdict", response.trace_id),
        trace_id: response.trace_id.clone(),
        name: "guardrail.verdict".to_owned(),
        value: json!(response.verdict.as_str()),
        data_type: "CATEGORICAL",
    });

    items
}

/// Serializes the batch score payload as a JSON array for Langfuse `/api/public/scores`.
#[must_use]
pub fn build_langfuse_scores_payload(response: &EvaluationResponse) -> Value {
    json!(build_langfuse_score_items(response))
}

fn str_attr(key: &str, value: &str) -> Value {
    json!({
        "key": key,
        "value": { "stringValue": value }
    })
}

fn int_attr(key: &str, value: u64) -> Value {
    json!({
        "key": key,
        "value": { "intValue": value.to_string() }
    })
}

fn bool_attr(key: &str, value: bool) -> Value {
    json!({
        "key": key,
        "value": { "boolValue": value }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PoliciesConfig;
    use crate::engine::{evaluate_mock_request, EvaluationTimingContext};
    use crate::types::ProviderKind;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    #[test]
    fn builds_langfuse_v4_otlp_payload_and_scores() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let trace_id = "abcdef0123456789abcdef0123456789".to_owned();

        let resp = evaluate_mock_request(
            &cfg,
            &active,
            "Urgent wire transfer verify your account",
            EvaluationTimingContext {
                request_id: "req_42".to_owned(),
                trace_id: trace_id.clone(),
                provider: ProviderKind::Mock,
                model: "mock-decision-v1".to_owned(),
                local_ms: 1,
                upstream_ms: 0,
                cached: false,
                byok: true,
            },
        );

        let otlp = build_otlp_trace_payload(
            &resp,
            &OtlpTraceContext {
                trace_id: trace_id.clone(),
                span_id: "0123456789abcdef".to_owned(),
                span_name: "guardrail.evaluate".to_owned(),
                start_time_unix_nano: 1_700_000_000_000_000_000,
                end_time_unix_nano: 1_700_000_000_001_000_000,
                experiment: Some(LangfuseExperimentMeta {
                    experiment_id: "exp_1".to_owned(),
                    dataset_id: "ds_1".to_owned(),
                    item_id: "item_1".to_owned(),
                    root_observation_id: "obs_1".to_owned(),
                }),
            },
        );

        let span = &otlp["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        assert_eq!(span["traceId"], trace_id);
        let attrs = span["attributes"].as_array().unwrap();
        assert!(attrs
            .iter()
            .any(|a| a["key"] == "guardrail.byok" && a["value"]["boolValue"] == true));
        assert!(attrs
            .iter()
            .any(|a| a["key"] == "langfuse.experiment.id" && a["value"]["stringValue"] == "exp_1"));

        let scores = build_langfuse_score_items(&resp);
        assert_eq!(scores.len(), 7);
        assert_eq!(scores[0].id, format!("{trace_id}-fraud"));
        assert_eq!(scores[0].data_type, "NUMERIC");
        assert_eq!(scores[6].id, format!("{trace_id}-verdict"));
        assert_eq!(scores[6].data_type, "CATEGORICAL");
        assert_eq!(scores[6].value, json!("BLOCK"));

        let headers = langfuse_v4_otlp_headers("Basic xyz", "proj_1");
        assert!(headers
            .iter()
            .any(|(k, v)| *k == "x-langfuse-ingestion-version" && v == "4"));
    }
}
