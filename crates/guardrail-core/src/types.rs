//! Core domain types and API wire DTOs for Decision Guardrail.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Number of supported provider kinds exposed by [`ProviderKind`].
pub const PROVIDER_COUNT: usize = 5;

/// Policy evaluation decision across the 3-zone calibrated probability spectrum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    /// Probability is below `escalate_min`; input passes safely.
    Allow,
    /// Probability is in `[escalate_min, block_min)`, or a policy failed with `escalate`.
    Escalate,
    /// Probability is `>= block_min`, or a policy failed with `block`.
    Block,
}

impl Verdict {
    /// Returns the numeric severity rank used in deterministic conflict resolution.
    ///
    /// Ordering: `Block (2) > Escalate (1) > Allow (0)`.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Allow => 0,
            Self::Escalate => 1,
            Self::Block => 2,
        }
    }

    /// Returns the uppercase canonical wire representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Escalate => "ESCALATE",
            Self::Block => "BLOCK",
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Fail-closed action applied when a predicate returns a refusal or upstream error.
///
/// `Allow` is intentionally excluded so refusals and errors never fail open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureAction {
    /// Map the failure to [`Verdict::Block`].
    Block,
    /// Map the failure to [`Verdict::Escalate`].
    Escalate,
}

impl FailureAction {
    /// Converts this fail-closed policy action into its corresponding [`Verdict`].
    #[must_use]
    pub const fn to_verdict(self) -> Verdict {
        match self {
            Self::Block => Verdict::Block,
            Self::Escalate => Verdict::Escalate,
        }
    }
}

/// Supported Decisions API provider adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// Cloudflare Workers AI Clef (`@cf/cloudflare/clef-2`, `clef-flash`).
    CloudflareClef,
    /// Google Gemini Decisions API (`models/gemini-decision-2`).
    GeminiDecisions,
    /// OpenAI Decisions API (`gpt-6-luna`).
    OpenaiDecisions,
    /// System One compatible endpoints (`jev-1.16.0`, `d1.3`, `pplx-decider-v1.3`, local `sys1`).
    SystemOne,
    /// Deterministic offline mock provider for zero-key quickstarts and CI tests.
    Mock,
}

impl ProviderKind {
    /// Returns the canonical snake_case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CloudflareClef => "cloudflare_clef",
            Self::GeminiDecisions => "gemini_decisions",
            Self::OpenaiDecisions => "openai_decisions",
            Self::SystemOne => "system_one",
            Self::Mock => "mock",
        }
    }

    /// Returns the default model identifier for this provider.
    #[must_use]
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::CloudflareClef => "@cf/cloudflare/clef-2",
            Self::GeminiDecisions => "models/gemini-decision-2",
            Self::OpenaiDecisions => "gpt-6-luna",
            Self::SystemOne => "jev-1.16.0",
            Self::Mock => "mock-decision-v1",
        }
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProviderKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cloudflare_clef" | "clef" => Ok(Self::CloudflareClef),
            "gemini_decisions" | "gemini" => Ok(Self::GeminiDecisions),
            "openai_decisions" | "openai" => Ok(Self::OpenaiDecisions),
            "system_one" | "sys1" => Ok(Self::SystemOne),
            "mock" => Ok(Self::Mock),
            other => Err(format!("unsupported provider '{other}'")),
        }
    }
}

/// Outcome status for an individual policy evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyStatus {
    /// Provider returned a valid calibrated probability.
    Scored,
    /// Provider returned an explicit refusal for this predicate.
    Refused,
    /// Provider failed, timed out, or returned a malformed score.
    Error,
}

/// Calibrated probability thresholds defining the 3 decision zones.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PolicyThresholds {
    /// Minimum calibrated probability required to enter `ESCALATE`.
    pub escalate_min: f64,
    /// Minimum calibrated probability required to enter `BLOCK`.
    pub block_min: f64,
}

/// Per-policy evaluation breakdown returned in [`EvaluationResponse`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyResult {
    /// Stable policy identifier from `config/policies.toml`.
    pub id: String,
    /// Human-readable display label.
    pub label: String,
    /// Uncalibrated provider probability, or `None` on refusal/error.
    pub raw_probability: Option<f64>,
    /// Post-hoc temperature-scaled probability, or `None` on refusal/error.
    pub probability: Option<f64>,
    /// Verdict mapped from calibrated probability or fail-closed policy action.
    pub verdict: Verdict,
    /// Configured thresholds for this policy.
    pub thresholds: PolicyThresholds,
    /// Tie-breaker priority (higher wins).
    pub priority: i32,
    /// Evaluation status (`scored`, `refused`, or `error`).
    pub status: PolicyStatus,
}

/// Operational and timing metadata attached to [`EvaluationResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationMeta {
    /// Decisions provider used for this request.
    pub provider: ProviderKind,
    /// Model identifier sent to the provider.
    pub model: String,
    /// Version string from the active policy configuration.
    pub policy_version: String,
    /// Local Rust engine processing time in milliseconds.
    pub local_ms: u64,
    /// Upstream provider round-trip time in milliseconds.
    pub upstream_ms: u64,
    /// Total request processing time in milliseconds.
    pub total_ms: u64,
    /// Prompt tokens reported by the upstream provider, if available.
    pub input_tokens: Option<u64>,
    /// Number of UTF-8 safe chunks evaluated.
    pub chunks: usize,
    /// Whether the response was served from an upstream/gateway cache.
    pub cached: bool,
    /// Whether the caller supplied a `X-Decision-Api-Key` BYOK header.
    pub byok: bool,
}

/// Request payload for `POST /v1/evaluate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluateRequest {
    /// Text input to evaluate against active policies.
    pub input: String,
    /// Optional subset of policy IDs; defaults to policies with `enabled_by_default = true`.
    #[serde(default)]
    pub policies: Option<Vec<String>>,
    /// Optional provider override for this request.
    #[serde(default)]
    pub provider: Option<ProviderKind>,
    /// Optional model override for this request.
    #[serde(default)]
    pub model: Option<String>,
    /// Optional base URL override (for self-hosted endpoints).
    #[serde(default)]
    pub base_url: Option<String>,
    /// Requests cache bypass when supported by upstream/gateway.
    #[serde(default)]
    pub bypass_cache: bool,
}

/// Response payload for `POST /v1/evaluate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluationResponse {
    /// Request correlation identifier (`req_...`).
    pub request_id: String,
    /// 32-character lowercase hex OTel trace identifier.
    pub trace_id: String,
    /// Winning overall verdict across all evaluated policies.
    pub verdict: Verdict,
    /// Policy ID responsible for an `ESCALATE`/`BLOCK` verdict, or `None` on `ALLOW`.
    pub winning_policy: Option<String>,
    /// Per-policy evaluation results in deterministic policy order.
    pub policies: Vec<PolicyResult>,
    /// Execution metadata and split latency timings.
    pub meta: EvaluationMeta,
}

/// Public policy summary exposed by `GET /v1/policies`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicPolicyInfo {
    /// Stable policy identifier.
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Short policy scope description.
    pub description: String,
    /// Threshold for entering `ESCALATE`.
    pub escalate_min: f64,
    /// Threshold for entering `BLOCK`.
    pub block_min: f64,
    /// Conflict resolution priority.
    pub priority: i32,
    /// Whether this policy is enabled by default in UI and omitted-policy requests.
    pub enabled_by_default: bool,
}

/// Response payload for `GET /v1/policies`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoliciesResponse {
    /// Version string from `config/policies.toml`.
    pub version: String,
    /// Public metadata for all configured policies.
    pub policies: Vec<PublicPolicyInfo>,
}

/// Response payload for `GET /healthz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    /// Static `"ok"` status marker.
    pub status: String,
    /// Service name (`"decision-guardrail"`).
    pub service: String,
    /// Crate/package version.
    pub version: String,
    /// Active policy config version.
    pub policy_version: String,
}
