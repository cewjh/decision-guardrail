//! `guardrail-core`: pure, `wasm32-unknown-unknown`-clean policy engine,
//! post-hoc calibration math, UTF-8 safe chunking, provider wire adapters,
//! BYOK secret scrubbing, and Langfuse v4 OTLP/JSON builders.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod calibration;
pub mod chunking;
pub mod config;
pub mod engine;
pub mod providers;
pub mod security;
pub mod telemetry;
pub mod types;

pub use config::{ConfigError, EngineConfig, PoliciesConfig, PolicySpec};
pub use engine::{
    classify_probability, evaluate_chunk_outcomes, evaluate_mock_request,
    evaluate_provider_failure, resolve_winning_policy, EscalationContext, EscalationHandler,
    EscalationOutcome, EvaluationTimingContext, NoopEscalator, PreparedQuestions,
};
pub use providers::{
    build_http_request, parse_http_response, PolicyRawOutcome, PreparedHttpRequest, ProviderError,
    ProviderRawOutput,
};
pub use security::{scrub_secret, ApiKey};
pub use types::{
    EvaluateRequest, EvaluationMeta, EvaluationResponse, FailureAction, HealthResponse,
    PoliciesResponse, PolicyResult, PolicyStatus, PolicyThresholds, ProviderKind, PublicPolicyInfo,
    Verdict, PROVIDER_COUNT,
};
