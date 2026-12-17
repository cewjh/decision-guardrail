//! System One & Cloudflare Workers AI Clef wire adapter.
//!
//! Covers `@cf/cloudflare/clef-2`, `clef-flash`, TypeSafe `jev-1.16.0`, Liquid `d1.3`,
//! Perplexity `pplx-decider-v1.3`, OpenRouter, and local `sys1`.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::PolicySpec;
use crate::providers::{
    resolve_endpoint_url, validate_probability, PolicyRawOutcome, PreparedHttpRequest,
    ProviderError, ProviderRawOutput,
};
use crate::security::ApiKey;
use crate::types::ProviderKind;

const DEFAULT_SYSTEM_ONE_URL: &str = "https://api.typesafe.ai/v1/decisions";

#[derive(Serialize)]
struct SystemOneRequest<'a> {
    model: &'a str,
    state: &'a str,
    questions: BTreeMap<&'a str, SystemOneQuestion<'a>>,
}

#[derive(Serialize)]
struct SystemOneQuestion<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'a str,
    criteria: SystemOneCriteria<'a>,
}

#[derive(Serialize)]
struct SystemOneCriteria<'a> {
    #[serde(rename = "true")]
    true_desc: &'a str,
    #[serde(rename = "false")]
    false_desc: &'a str,
}

/// Normalizes model names for the JSON `"model"` field.
///
/// Cloudflare Workers AI Clef expects `"clef-2"` (not `"@cf/cloudflare/clef-2"`)
/// inside the JSON payload body.
#[must_use]
pub fn normalize_wire_model(provider: ProviderKind, model: &str) -> &str {
    match provider {
        ProviderKind::CloudflareClef => model.strip_prefix("@cf/cloudflare/").unwrap_or(model),
        _ => model,
    }
}

/// Builds the JSON payload for System One or Workers AI Clef (`AI.run` binding or HTTP).
pub fn build_payload_json(
    provider: ProviderKind,
    model: &str,
    input: &str,
    policies: &[&PolicySpec],
) -> Result<String, ProviderError> {
    let wire_model = normalize_wire_model(provider, model);
    let mut questions = BTreeMap::new();
    for policy in policies {
        questions.insert(
            policy.id.as_str(),
            SystemOneQuestion {
                kind: "noul",
                instructions: policy.effective_instructions(),
                criteria: SystemOneCriteria {
                    true_desc: policy.true_description.as_str(),
                    false_desc: policy.false_description.as_str(),
                },
            },
        );
    }

    let payload = SystemOneRequest {
        model: wire_model,
        state: input,
        questions,
    };

    serde_json::to_string(&payload)
        .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))
}

/// Builds a [`PreparedHttpRequest`] for System One or Cloudflare Clef over HTTP.
pub fn build_http_request(
    provider: ProviderKind,
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    input: &str,
    policies: &[&PolicySpec],
) -> Result<PreparedHttpRequest, ProviderError> {
    let url = match provider {
        ProviderKind::CloudflareClef => match base_url {
            Some(_) => resolve_endpoint_url(base_url, "")?,
            None => {
                return Err(ProviderError::InvalidBaseUrl(
                    "cloudflare_clef HTTP mode requires base_url (or use build_payload_json with Workers AI binding)".to_owned(),
                ))
            }
        },
        _ => resolve_endpoint_url(base_url, DEFAULT_SYSTEM_ONE_URL)?,
    };

    let mut headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
    if let Some(key) = api_key {
        headers.push((
            "Authorization".to_owned(),
            format!("Bearer {}", key.expose()),
        ));
    }

    let body_json = build_payload_json(provider, model, input, policies)?;

    Ok(PreparedHttpRequest {
        url,
        headers,
        body_json,
    })
}

/// Parses a System One or Cloudflare Workers AI JSON response.
///
/// Unwraps optional Cloudflare `{"result": {...}, "success": true}` envelopes.
pub fn parse_http_response(
    raw_json: &str,
    requested_policies: &[String],
) -> Result<ProviderRawOutput, ProviderError> {
    let root: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|err| ProviderError::InvalidResponseJson(err.to_string()))?;

    if root.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
        let msg = root
            .get("errors")
            .and_then(|e| e.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("message"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("cloudflare workers ai returned success=false")
            .to_owned();
        return Err(ProviderError::UpstreamError {
            status: 502,
            message: msg,
        });
    }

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

    let body = if root.get("answers").is_none() {
        root.get("result").unwrap_or(&root)
    } else {
        &root
    };

    let answers = body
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

    let input_tokens = body
        .get("usage")
        .and_then(|u| u.get("input_tokens"))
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
    fn normalizes_clef_model_selector_in_payload() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let body = build_payload_json(
            ProviderKind::CloudflareClef,
            "@cf/cloudflare/clef-2",
            "hello world",
            &active,
        )
        .unwrap();

        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["model"], "clef-2");
        assert_eq!(parsed["state"], "hello world");
        assert_eq!(parsed["questions"]["fraud"]["type"], "noul");
        assert!(parsed["questions"]["fraud"]["instructions"]
            .as_str()
            .unwrap()
            .contains(cfg.engine.instruction_directive.as_deref().unwrap()));
        assert!(parsed["questions"]["fraud"]["criteria"]["true"].is_string());
        assert!(parsed["questions"]["fraud"]["criteria"]["false"].is_string());
    }

    #[test]
    fn unwraps_cloudflare_result_envelope() {
        let raw = r#"{
            "success": true,
            "result": {
                "answers": {
                    "fraud": { "noul": 0.91 },
                    "aggression": { "noul": 0.04 },
                    "advertisement": { "noul": 0.12 }
                },
                "usage": { "input_tokens": 42 }
            }
        }"#;
        let ids = vec![
            "fraud".to_owned(),
            "aggression".to_owned(),
            "advertisement".to_owned(),
        ];
        let out = parse_http_response(raw, &ids).unwrap();
        assert_eq!(out.input_tokens, Some(42));
        assert_eq!(out.outcomes["fraud"], PolicyRawOutcome::Scored(0.91));
        assert_eq!(out.outcomes["aggression"], PolicyRawOutcome::Scored(0.04));
        assert_eq!(
            out.outcomes["advertisement"],
            PolicyRawOutcome::Scored(0.12)
        );
    }

    #[test]
    fn parses_direct_system_one_response_and_handles_missing_policy() {
        let raw = r#"{
            "answers": {
                "fraud": { "noul": 0.2 }
            }
        }"#;
        let ids = vec!["fraud".to_owned(), "aggression".to_owned()];
        let out = parse_http_response(raw, &ids).unwrap();
        assert_eq!(out.outcomes["fraud"], PolicyRawOutcome::Scored(0.2));
        assert!(matches!(
            out.outcomes["aggression"],
            PolicyRawOutcome::Error(_)
        ));
    }
}
