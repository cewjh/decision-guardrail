//! Transport-decoupled wire adapters for Decisions API providers.

pub mod gemini;
pub mod mock;
pub mod openai;
pub mod system_one;

use std::collections::BTreeMap;
use std::fmt;

use thiserror::Error;

use crate::config::PolicySpec;
use crate::security::{scrub_secret, ApiKey};
use crate::types::ProviderKind;

/// Transport-agnostic outbound HTTP request prepared by a provider adapter.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedHttpRequest {
    /// Target endpoint URL.
    pub url: String,
    /// HTTP headers as `(name, value)` pairs. Sensitive values are redacted in [`fmt::Debug`];
    /// callers must never log raw headers.
    pub headers: Vec<(String, String)>,
    /// Serialized JSON request payload.
    pub body_json: String,
}

impl fmt::Debug for PreparedHttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(k, v)| {
                let lower = k.to_ascii_lowercase();
                let is_sensitive = lower == "authorization"
                    || lower == "x-goog-api-key"
                    || lower.contains("key")
                    || lower.contains("token")
                    || lower.contains("secret");
                let display_val = if is_sensitive {
                    "[REDACTED]"
                } else {
                    v.as_str()
                };
                (k.as_str(), display_val)
            })
            .collect();

        f.debug_struct("PreparedHttpRequest")
            .field("url", &self.url)
            .field("headers", &redacted_headers)
            .field("body_json", &self.body_json)
            .finish()
    }
}

/// Raw outcome for a single predicate returned by an upstream provider.
#[derive(Debug, Clone, PartialEq)]
pub enum PolicyRawOutcome {
    /// Valid probability in `[0.0, 1.0]`.
    Scored(f64),
    /// Provider explicitly refused to evaluate this predicate.
    Refused,
    /// Missing, malformed, or out-of-range answer for this predicate.
    Error(String),
}

/// Parsed provider response for a single input or chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRawOutput {
    /// Per-policy outcomes keyed by policy ID in deterministic order.
    pub outcomes: BTreeMap<String, PolicyRawOutcome>,
    /// Optional prompt token count reported by the provider.
    pub input_tokens: Option<u64>,
}

/// Errors produced when building or parsing provider wire payloads.
#[derive(Debug, Error)]
pub enum ProviderError {
    /// Required API key header/credential was not provided.
    #[error("missing required API key for provider '{0}'")]
    MissingApiKey(&'static str),
    /// Base URL is missing or malformed.
    #[error("invalid base URL: {0}")]
    InvalidBaseUrl(String),
    /// Mock provider was asked to build an HTTP request instead of running locally.
    #[error("mock provider executes locally without HTTP transport")]
    MockDoesNotUseHttp,
    /// Response payload was not valid JSON.
    #[error("invalid provider JSON response: {0}")]
    InvalidResponseJson(String),
    /// Required top-level field was missing or had an unexpected type.
    #[error("missing or invalid provider response field: {0}")]
    MissingField(String),
    /// Upstream returned a structured JSON error payload.
    #[error("upstream provider error (status {status}): {message}")]
    UpstreamError {
        /// Upstream status code or `502` when unspecified.
        status: u16,
        /// Provider error description.
        message: String,
    },
}

impl ProviderError {
    /// Formats this error after scrubbing any secret key material and query tokens.
    #[must_use]
    pub fn scrubbed(&self, api_key: Option<&ApiKey>) -> String {
        scrub_secret(&self.to_string(), api_key)
    }
}

/// Validates and trims an optional `base_url` override.
pub(crate) fn resolve_endpoint_url(
    base_url: Option<&str>,
    default_url: &str,
) -> Result<String, ProviderError> {
    match base_url {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            {
                return Err(ProviderError::InvalidBaseUrl(trimmed.to_owned()));
            }
            Ok(trimmed.to_owned())
        }
        None => Ok(default_url.to_owned()),
    }
}

/// Validates that a probability reported by an upstream model is finite and within `[0.0, 1.0]`.
pub(crate) fn validate_probability(policy_id: &str, value: f64) -> PolicyRawOutcome {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        PolicyRawOutcome::Scored(value)
    } else {
        PolicyRawOutcome::Error(format!(
            "out-of-range probability '{value}' for policy '{policy_id}'"
        ))
    }
}

/// Builds a [`PreparedHttpRequest`] for the requested HTTP-backed provider.
pub fn build_http_request(
    provider: ProviderKind,
    model: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&ApiKey>,
    input: &str,
    policies: &[&PolicySpec],
) -> Result<PreparedHttpRequest, ProviderError> {
    let effective_model = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| provider.default_model());

    match provider {
        ProviderKind::CloudflareClef | ProviderKind::SystemOne => system_one::build_http_request(
            provider,
            effective_model,
            base_url,
            api_key,
            input,
            policies,
        ),
        ProviderKind::GeminiDecisions => {
            gemini::build_http_request(effective_model, base_url, api_key, input, policies)
        }
        ProviderKind::OpenaiDecisions => {
            openai::build_http_request(effective_model, base_url, api_key, input, policies)
        }
        ProviderKind::Mock => Err(ProviderError::MockDoesNotUseHttp),
    }
}

/// Parses an HTTP JSON response body for the requested provider.
pub fn parse_http_response(
    provider: ProviderKind,
    raw_json: &str,
    requested_policies: &[String],
) -> Result<ProviderRawOutput, ProviderError> {
    match provider {
        ProviderKind::CloudflareClef | ProviderKind::SystemOne => {
            system_one::parse_http_response(raw_json, requested_policies)
        }
        ProviderKind::GeminiDecisions => gemini::parse_http_response(raw_json, requested_policies),
        ProviderKind::OpenaiDecisions => openai::parse_http_response(raw_json, requested_policies),
        ProviderKind::Mock => Err(ProviderError::MockDoesNotUseHttp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_http_request_debug_redacts_sensitive_headers() {
        let req = PreparedHttpRequest {
            url: "https://example.com/v1/decisions".to_owned(),
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                (
                    "Authorization".to_owned(),
                    "Bearer super-secret-openai-val".to_owned(),
                ),
                (
                    "x-goog-api-key".to_owned(),
                    "super-secret-gemini-val".to_owned(),
                ),
                ("X-Custom-Token".to_owned(), "custom-secret-tok".to_owned()),
            ],
            body_json: "{}".to_owned(),
        };

        let dbg = format!("{req:?}");
        assert!(!dbg.contains("super-secret-openai-val"));
        assert!(!dbg.contains("super-secret-gemini-val"));
        assert!(!dbg.contains("custom-secret-tok"));
        assert!(dbg.contains("application/json"));
        assert!(dbg.contains("[REDACTED]"));
    }
}
