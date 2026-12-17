//! Google Gemini Decisions API wire adapter (`gemini-decision-2`, `gemini-decision-1`).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::PolicySpec;
use crate::providers::{
    resolve_endpoint_url, validate_probability, PolicyRawOutcome, PreparedHttpRequest,
    ProviderError, ProviderRawOutput,
};
use crate::security::ApiKey;

const DEFAULT_GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta/decisions";

#[derive(Serialize)]
struct GeminiRequest<'a> {
    model: String,
    input: &'a str,
    questions: BTreeMap<&'a str, GeminiQuestion<'a>>,
}

#[derive(Serialize)]
struct GeminiQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'a str,
    criteria: GeminiCriteria<'a>,
}

#[derive(Serialize)]
struct GeminiCriteria<'a> {
    true_description: &'a str,
    false_description: &'a str,
}

/// Builds a [`PreparedHttpRequest`] for the Gemini Decisions API.
pub fn build_http_request(
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    input: &str,
    policies: &[&PolicySpec],
) -> Result<PreparedHttpRequest, ProviderError> {
    let key = api_key.ok_or(ProviderError::MissingApiKey("gemini_decisions"))?;
    let url = resolve_endpoint_url(base_url, DEFAULT_GEMINI_URL)?;

    let wire_model = if model.starts_with("models/") {
        model.to_owned()
    } else {
        format!("models/{model}")
    };

    let mut questions = BTreeMap::new();
    for policy in policies {
        questions.insert(
            policy.id.as_str(),
            GeminiQuestion {
                kind: "noul",
                instructions: policy.effective_instructions(),
                criteria: GeminiCriteria {
                    true_description: policy.true_description.as_str(),
                    false_description: policy.false_description.as_str(),
                },
            },
        );
    }

    let body_json = serde_json::to_string(&GeminiRequest {
        model: wire_model,
        input,
        questions,
    })
    .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))?;

    let headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        ("x-goog-api-key".to_owned(), key.expose().to_owned()),
    ];

    Ok(PreparedHttpRequest {
        url,
        headers,
        body_json,
    })
}

/// Parses a Gemini Decisions JSON response into [`ProviderRawOutput`].
pub fn parse_http_response(
    raw_json: &str,
    requested_policies: &[String],
) -> Result<ProviderRawOutput, ProviderError> {
    let root: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))?;

    if let Some(err_obj) = root.get("error") {
        let status = err_obj
            .get("code")
            .and_then(serde_json::Value::as_u64)
            .and_then(|c| u16::try_from(c).ok())
            .unwrap_or(502);
        let msg = err_obj
            .get("message")
            .and_then(serde_json::Value::as_str)
            .map_or_else(|| err_obj.to_string(), ToOwned::to_owned);
        return Err(ProviderError::UpstreamError {
            status,
            message: msg,
        });
    }

    let answers = root
        .get("answers")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| ProviderError::MissingField("answers".to_owned()))?;

    let mut outcomes = BTreeMap::new();
    for policy_id in requested_policies {
        let outcome = match answers.get(policy_id.as_str()) {
            None => PolicyRawOutcome::Error(format!("missing answer for policy '{policy_id}'")),
            Some(entry) => {
                if entry.get("type").and_then(serde_json::Value::as_str) == Some("refusal") {
                    PolicyRawOutcome::Refused
                } else if let Some(prob) = entry.get("noul").and_then(serde_json::Value::as_f64) {
                    validate_probability(policy_id, prob)
                } else {
                    PolicyRawOutcome::Error(format!(
                        "missing numeric 'noul' score for policy '{policy_id}'"
                    ))
                }
            }
        };
        outcomes.insert(policy_id.clone(), outcome);
    }

    let input_tokens = root
        .get("usageMetadata")
        .and_then(|u| u.get("promptTokenCount"))
        .and_then(serde_json::Value::as_u64)
        .or_else(|| {
            root.get("usage")
                .and_then(|u| u.get("input_tokens"))
                .and_then(serde_json::Value::as_u64)
        });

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
    fn builds_gemini_request_with_x_goog_api_key_and_noul_criteria() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let key = ApiKey::new("test-gemini-key").unwrap();

        let req = build_http_request("gemini-decision-2", None, Some(&key), "hello", &active)
            .expect("request");
        assert_eq!(req.url, DEFAULT_GEMINI_URL);
        assert!(req
            .headers
            .iter()
            .any(|(k, v)| k == "x-goog-api-key" && v == "test-gemini-key"));

        let parsed: serde_json::Value = serde_json::from_str(&req.body_json).unwrap();
        assert_eq!(parsed["model"], "models/gemini-decision-2");
        assert_eq!(parsed["input"], "hello");
        assert_eq!(parsed["questions"]["fraud"]["type"], "noul");
        assert!(parsed["questions"]["fraud"]["instructions"]
            .as_str()
            .unwrap()
            .contains(cfg.engine.instruction_directive.as_deref().unwrap()));
        assert!(parsed["questions"]["fraud"]["criteria"]["true_description"].is_string());
        assert!(parsed["questions"]["fraud"]["criteria"]["false_description"].is_string());
    }

    #[test]
    fn rejects_missing_api_key() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let err =
            build_http_request("gemini-decision-2", None, None, "hello", &active).unwrap_err();
        assert!(matches!(
            err,
            ProviderError::MissingApiKey("gemini_decisions")
        ));
    }

    #[test]
    fn parses_gemini_response_and_usage_metadata() {
        let raw = r#"{
            "answers": {
                "fraud": { "noul": 0.15 },
                "aggression": { "noul": 0.82 },
                "advertisement": { "noul": 0.03 }
            },
            "usageMetadata": { "promptTokenCount": 29 }
        }"#;
        let ids = vec![
            "fraud".to_owned(),
            "aggression".to_owned(),
            "advertisement".to_owned(),
        ];
        let out = parse_http_response(raw, &ids).unwrap();
        assert_eq!(out.input_tokens, Some(29));
        assert_eq!(out.outcomes["aggression"], PolicyRawOutcome::Scored(0.82));
    }

    #[test]
    fn rejects_upstream_error_and_marks_out_of_range_scores_as_error() {
        let err_json = r#"{"error": {"code": 429, "message": "quota exceeded"}}"#;
        let ids = vec!["fraud".to_owned()];
        let err = parse_http_response(err_json, &ids).unwrap_err();
        assert!(matches!(
            err,
            ProviderError::UpstreamError { status: 429, .. }
        ));

        let bad_probs = r#"{
            "answers": {
                "fraud": { "noul": 1.4 },
                "aggression": { "noul": -0.05 }
            }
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
