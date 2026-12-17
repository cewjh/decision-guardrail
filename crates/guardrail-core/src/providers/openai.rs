//! OpenAI Decisions API wire adapter (`gpt-6-luna`).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::PolicySpec;
use crate::providers::{
    resolve_endpoint_url, validate_probability, PolicyRawOutcome, PreparedHttpRequest,
    ProviderError, ProviderRawOutput,
};
use crate::security::ApiKey;

const DEFAULT_OPENAI_URL: &str = "https://api.openai.com/v1/decisions";

#[derive(Serialize)]
struct OpenAiRequest<'a> {
    model: &'a str,
    input: &'a str,
    questions: Vec<OpenAiQuestion<'a>>,
}

#[derive(Serialize)]
struct OpenAiQuestion<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'a str,
}

/// Builds a [`PreparedHttpRequest`] for the OpenAI Decisions API.
pub fn build_http_request(
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    input: &str,
    policies: &[&PolicySpec],
) -> Result<PreparedHttpRequest, ProviderError> {
    let key = api_key.ok_or(ProviderError::MissingApiKey("openai_decisions"))?;
    let url = resolve_endpoint_url(base_url, DEFAULT_OPENAI_URL)?;

    let questions = policies
        .iter()
        .map(|policy| OpenAiQuestion {
            name: policy.id.as_str(),
            kind: "predicate",
            instructions: policy.effective_instructions(),
        })
        .collect();

    let body_json = serde_json::to_string(&OpenAiRequest {
        model,
        input,
        questions,
    })
    .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))?;

    let headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Authorization".to_owned(),
            format!("Bearer {}", key.expose()),
        ),
    ];

    Ok(PreparedHttpRequest {
        url,
        headers,
        body_json,
    })
}

/// Parses an OpenAI Decisions JSON response into [`ProviderRawOutput`].
///
/// Explicitly detects `{"type": "refusal", ...}` entries and returns
/// [`PolicyRawOutcome::Refused`] so callers fail closed per policy `on_refusal`.
pub fn parse_http_response(
    raw_json: &str,
    requested_policies: &[String],
) -> Result<ProviderRawOutput, ProviderError> {
    let root: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))?;

    if let Some(err_obj) = root.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(serde_json::Value::as_str)
            .map_or_else(|| err_obj.to_string(), ToOwned::to_owned);
        return Err(ProviderError::UpstreamError {
            status: 502,
            message: msg,
        });
    }

    let answers = root
        .get("answers")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ProviderError::MissingField("answers".to_owned()))?;

    let mut outcomes = BTreeMap::new();
    for (idx, item) in answers.iter().enumerate() {
        let policy_id = item
            .get("name")
            .and_then(serde_json::Value::as_str)
            .or_else(|| requested_policies.get(idx).map(String::as_str));

        let Some(pid) = policy_id else {
            continue;
        };
        if !requested_policies.iter().any(|p| p == pid) {
            continue;
        }

        let answer_type = item.get("type").and_then(serde_json::Value::as_str);
        let outcome = if answer_type == Some("refusal") {
            PolicyRawOutcome::Refused
        } else if let Some(prob) = item.get("probability").and_then(serde_json::Value::as_f64) {
            validate_probability(pid, prob)
        } else {
            PolicyRawOutcome::Error(format!("missing numeric 'probability' for policy '{pid}'"))
        };
        outcomes.insert(pid.to_owned(), outcome);
    }

    for pid in requested_policies {
        outcomes.entry(pid.clone()).or_insert_with(|| {
            PolicyRawOutcome::Error(format!("missing answer for policy '{pid}'"))
        });
    }

    let input_tokens = root
        .get("usage")
        .and_then(|u| u.get("input_tokens").or_else(|| u.get("prompt_tokens")))
        .and_then(serde_json::Value::as_u64);

    Ok(ProviderRawOutput {
        outcomes,
        input_tokens,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PoliciesConfig;

    const REPO_POLICIES_TOML: &str = include_str!("../../../../config/policies.toml");

    #[test]
    fn builds_openai_predicate_array_request() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let key = ApiKey::new("test-openai-key").unwrap();

        let req = build_http_request("gpt-6-luna", None, Some(&key), "check this", &active)
            .expect("request");
        assert_eq!(req.url, DEFAULT_OPENAI_URL);

        let parsed: serde_json::Value = serde_json::from_str(&req.body_json).unwrap();
        assert_eq!(parsed["model"], "gpt-6-luna");
        let arr = parsed["questions"].as_array().unwrap();
        assert_eq!(arr.len(), 6);
        assert_eq!(arr[0]["name"], "fraud");
        assert_eq!(arr[0]["type"], "predicate");
        assert!(arr[0]["instructions"]
            .as_str()
            .unwrap()
            .contains(cfg.engine.instruction_directive.as_deref().unwrap()));
    }

    #[test]
    fn refusal_variant_never_coerces_to_zero() {
        let raw = r#"{
            "answers": [
                { "type": "refusal", "name": "fraud", "reason": "safety_policy" },
                { "type": "predicate", "name": "aggression", "probability": 0.12 },
                { "type": "predicate", "name": "advertisement", "probability": 0.05 }
            ],
            "usage": { "input_tokens": 18 }
        }"#;
        let ids = vec![
            "fraud".to_owned(),
            "aggression".to_owned(),
            "advertisement".to_owned(),
        ];
        let out = parse_http_response(raw, &ids).unwrap();
        assert_eq!(out.outcomes["fraud"], PolicyRawOutcome::Refused);
        assert_eq!(out.outcomes["aggression"], PolicyRawOutcome::Scored(0.12));
        assert_eq!(
            out.outcomes["advertisement"],
            PolicyRawOutcome::Scored(0.05)
        );
        assert_eq!(out.input_tokens, Some(18));
    }

    #[test]
    fn rejects_upstream_error_and_marks_out_of_range_scores_as_error() {
        let err_json = r#"{"error": {"message": "rate limit exceeded"}}"#;
        let ids = vec!["fraud".to_owned()];
        let err = parse_http_response(err_json, &ids).unwrap_err();
        assert!(matches!(err, ProviderError::UpstreamError { .. }));

        let bad_probs = r#"{
            "answers": [
                { "type": "predicate", "name": "fraud", "probability": 1.25 },
                { "type": "predicate", "name": "aggression", "probability": -0.2 }
            ]
        }"#;
        let out = parse_http_response(
            bad_probs,
            &[
                "fraud".to_owned(),
                "aggression".to_owned(),
                "advertisement".to_owned(),
            ],
        )
        .unwrap();
        assert!(matches!(out.outcomes["fraud"], PolicyRawOutcome::Error(_)));
        assert!(matches!(
            out.outcomes["aggression"],
            PolicyRawOutcome::Error(_)
        ));
        assert!(matches!(
            out.outcomes["advertisement"],
            PolicyRawOutcome::Error(_)
        ));
    }
}
