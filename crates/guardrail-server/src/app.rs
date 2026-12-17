//! Axum router, evaluation request lifecycle, BYOK header isolation, and tests.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use guardrail_core::chunking::chunk_text;
use guardrail_core::providers::{
    build_http_request, parse_http_response, PolicyRawOutcome, PreparedHttpRequest, ProviderError,
    ProviderRawOutput,
};
use guardrail_core::{
    evaluate_chunk_outcomes, evaluate_mock_request, evaluate_provider_failure, scrub_secret,
    ApiKey, EscalationContext, EscalationHandler, EvaluationResponse, EvaluationTimingContext,
    HealthResponse, NoopEscalator, ProviderKind, Verdict,
};
use serde_json::json;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tower_http::cors::CorsLayer;
use tower_http::sensitive_headers::SetSensitiveRequestHeadersLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::config_reload::PolicyStore;
use crate::telemetry::{self, LangfuseConfig};

/// Default upstream provider HTTP request timeout.
pub const DEFAULT_UPSTREAM_TIMEOUT: Duration = Duration::from_secs(15);

/// Server-level provider defaults loaded from environment variables.
#[derive(Clone)]
pub struct ServerConfig {
    /// Default provider when `provider` is omitted in `POST /v1/evaluate`.
    pub default_provider: ProviderKind,
    /// Optional default model override.
    pub default_model: Option<String>,
    /// Optional default upstream base URL.
    pub default_base_url: Option<String>,
    /// Optional default server-side provider API key.
    pub default_api_key: Option<ApiKey>,
    /// Per-chunk HTTP request timeout.
    pub upstream_timeout: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            default_provider: ProviderKind::Mock,
            default_model: None,
            default_base_url: None,
            default_api_key: None,
            upstream_timeout: DEFAULT_UPSTREAM_TIMEOUT,
        }
    }
}

/// Shared application state injected into Axum handlers.
#[derive(Clone)]
pub struct AppState {
    /// Lock-free `ArcSwap` policy snapshot store.
    pub policy_store: PolicyStore,
    /// Shared pooled HTTP client with zero default auth headers.
    pub http_client: reqwest::Client,
    /// Provider and timeout defaults.
    pub config: ServerConfig,
    /// Optional Langfuse v4 async telemetry config.
    pub langfuse: Option<Arc<LangfuseConfig>>,
    /// Escalation hook invoked when an evaluation resolves to `ESCALATE`.
    pub escalator: Arc<dyn EscalationHandler>,
}

impl AppState {
    /// Creates a new [`AppState`] with a default [`NoopEscalator`].
    #[must_use]
    pub fn new(
        policy_store: PolicyStore,
        http_client: reqwest::Client,
        config: ServerConfig,
        langfuse: Option<Arc<LangfuseConfig>>,
    ) -> Self {
        Self {
            policy_store,
            http_client,
            config,
            langfuse,
            escalator: Arc::new(NoopEscalator),
        }
    }
}

/// Builds the single shared pooled `reqwest::Client` (rustls-tls, zero default auth headers).
pub fn build_http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(16)
        .build()
}

/// Constructs the Axum router with outermost sensitive-header redaction and optional static asset fallback.
pub fn build_router(state: AppState, static_dir: Option<&Path>) -> Router {
    let mut router = Router::new()
        .route("/healthz", get(healthz_handler))
        .route("/v1/policies", get(policies_handler))
        .route("/v1/evaluate", post(evaluate_handler))
        .route("/v1/demo/status", get(demo_status_handler))
        .with_state(state);

    if let Some(dir) = static_dir {
        let index_path = dir.join("index.html");
        router = router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index_path)));
    }

    // `SetSensitiveRequestHeadersLayer` must be outermost (applied last) so headers are marked
    // sensitive before `TraceLayer` inspects them.
    router
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .layer(SetSensitiveRequestHeadersLayer::new([
            HeaderName::from_static("x-decision-api-key"),
            header::AUTHORIZATION,
        ]))
}

#[tracing::instrument(skip_all)]
async fn healthz_handler(State(state): State<AppState>) -> Json<HealthResponse> {
    let snapshot = state.policy_store.snapshot();
    Json(HealthResponse {
        status: "ok".to_owned(),
        service: "decision-guardrail".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        policy_version: snapshot.version.clone(),
    })
}

#[tracing::instrument(skip_all)]
async fn policies_handler(State(state): State<AppState>) -> Json<guardrail_core::PoliciesResponse> {
    let snapshot = state.policy_store.snapshot();
    Json(snapshot.to_public_response())
}

#[tracing::instrument(skip_all)]
async fn demo_status_handler() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "available": false,
            "mode": "self_hosted"
        })),
    )
        .into_response()
}

#[tracing::instrument(skip_all)]
async fn evaluate_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<guardrail_core::EvaluateRequest>,
) -> Response {
    let local_start = Instant::now();
    let start_unix_nano = telemetry::now_unix_nano();

    let byok = headers
        .get("x-decision-api-key")
        .and_then(|v| v.to_str().ok())
        .and_then(ApiKey::new);
    let byok_present = byok.is_some();

    if req.input.trim().is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "input must not be empty");
    }

    let snapshot = state.policy_store.snapshot();
    let active_policies = match snapshot.resolve_active_policies(req.policies.as_deref()) {
        Ok(policies) => policies,
        Err(err) => return error_response(StatusCode::BAD_REQUEST, &err.to_string()),
    };

    let provider = req.provider.unwrap_or(state.config.default_provider);
    let use_server_defaults =
        req.provider.is_none() || req.provider == Some(state.config.default_provider);

    let model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            if use_server_defaults {
                state.config.default_model.clone()
            } else {
                None
            }
        })
        .unwrap_or_else(|| provider.default_model().to_owned());

    let caller_base_url = req
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty());

    if let Some(raw_url) = caller_base_url {
        if byok.is_none() {
            return error_response(
                StatusCode::BAD_REQUEST,
                "base_url override requires X-Decision-Api-Key",
            );
        }
        if let Err(msg) = validate_byok_base_url(raw_url) {
            return error_response(StatusCode::BAD_REQUEST, msg);
        }
    }

    let base_url = caller_base_url.or(if use_server_defaults {
        state.config.default_base_url.as_deref()
    } else {
        None
    });

    let effective_key = byok.as_ref().or(state.config.default_api_key.as_ref());

    let trace_id = Uuid::new_v4().simple().to_string();
    let span_id = Uuid::new_v4().simple().to_string()[..16].to_owned();
    let request_id = format!("req_{}", &Uuid::new_v4().simple().to_string()[..16]);

    let mut response = if provider == ProviderKind::Mock {
        let mut resp = evaluate_mock_request(
            &snapshot,
            &active_policies,
            &req.input,
            EvaluationTimingContext {
                request_id,
                trace_id,
                provider,
                model,
                local_ms: 0,
                upstream_ms: 0,
                cached: false,
                byok: byok_present,
            },
        );
        let local_ms = duration_to_ms(local_start.elapsed());
        resp.meta.local_ms = local_ms;
        resp.meta.total_ms = local_ms;
        resp
    } else {
        match evaluate_http_provider(
            &state,
            &snapshot,
            &active_policies,
            &req.input,
            provider,
            model,
            base_url,
            effective_key,
            byok_present,
            request_id,
            trace_id,
            local_start,
        )
        .await
        {
            Ok(resp) => resp,
            Err((status, msg)) => return error_response(status, &msg),
        }
    };

    // Ensure response timings remain self-consistent.
    response.meta.total_ms = response
        .meta
        .local_ms
        .saturating_add(response.meta.upstream_ms);

    if response.verdict == Verdict::Escalate {
        let _ = state.escalator.handle(&EscalationContext {
            request_id: response.request_id.clone(),
            trace_id: response.trace_id.clone(),
            winning_policy: response.winning_policy.clone(),
            verdict: response.verdict,
            policy_version: response.meta.policy_version.clone(),
        });
    }

    let end_unix_nano = telemetry::now_unix_nano();
    telemetry::spawn_langfuse_export(
        state.http_client.clone(),
        state.langfuse.clone(),
        response.clone(),
        span_id,
        start_unix_nano,
        end_unix_nano,
    );

    (StatusCode::OK, Json(response)).into_response()
}

#[allow(clippy::too_many_arguments)]
async fn evaluate_http_provider(
    state: &AppState,
    snapshot: &guardrail_core::PoliciesConfig,
    active_policies: &[&guardrail_core::PolicySpec],
    input: &str,
    provider: ProviderKind,
    model: String,
    base_url: Option<&str>,
    effective_key: Option<&ApiKey>,
    byok_present: bool,
    request_id: String,
    trace_id: String,
    local_start: Instant,
) -> Result<EvaluationResponse, (StatusCode, String)> {
    let chunks = chunk_text(
        input,
        snapshot.engine.max_input_chars,
        snapshot.engine.chunk_overlap,
    );
    let chunk_count = chunks.len();

    let mut prepared_chunks = Vec::with_capacity(chunk_count);
    for chunk in &chunks {
        match build_http_request(
            provider,
            Some(&model),
            base_url,
            effective_key,
            chunk,
            active_policies,
        ) {
            Ok(req) => prepared_chunks.push(req),
            Err(err @ (ProviderError::MissingApiKey(_) | ProviderError::InvalidBaseUrl(_))) => {
                return Err((StatusCode::BAD_REQUEST, err.scrubbed(effective_key)));
            }
            Err(err) => {
                let reason = err.scrubbed(effective_key);
                let local_ms = duration_to_ms(local_start.elapsed());
                return Ok(evaluate_provider_failure(
                    snapshot,
                    active_policies,
                    &reason,
                    chunk_count,
                    EvaluationTimingContext {
                        request_id,
                        trace_id,
                        provider,
                        model,
                        local_ms,
                        upstream_ms: 0,
                        cached: false,
                        byok: byok_present,
                    },
                ));
            }
        }
    }

    let pre_upstream_elapsed = local_start.elapsed();
    let policy_ids: Arc<Vec<String>> =
        Arc::new(active_policies.iter().map(|p| p.id.clone()).collect());
    let semaphore = Arc::new(Semaphore::new(snapshot.engine.max_concurrent_chunks.max(1)));
    let timeout = state.config.upstream_timeout;

    let upstream_start = Instant::now();
    let mut join_set = JoinSet::new();
    for (idx, prepared) in prepared_chunks.into_iter().enumerate() {
        let client = state.http_client.clone();
        let sem = Arc::clone(&semaphore);
        let ids = Arc::clone(&policy_ids);
        let key_clone = effective_key.cloned();

        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| "chunk semaphore closed".to_owned());
            let result = match _permit {
                Ok(_p) => {
                    send_chunk_request(
                        &client,
                        prepared,
                        provider,
                        &ids,
                        timeout,
                        key_clone.as_ref(),
                    )
                    .await
                }
                Err(msg) => Err(msg),
            };
            (idx, result)
        });
    }

    let mut chunk_results: Vec<Option<Result<ProviderRawOutput, String>>> = vec![None; chunk_count];
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok((idx, res)) => {
                if let Some(slot) = chunk_results.get_mut(idx) {
                    *slot = Some(res);
                }
            }
            Err(join_err) => {
                tracing::warn!(error = %join_err, "chunk evaluation task panicked or cancelled");
            }
        }
    }
    let upstream_elapsed = upstream_start.elapsed();
    let post_start = Instant::now();

    let mut first_error: Option<String> = None;
    let mut any_success = false;
    let mut raw_outputs = Vec::with_capacity(chunk_count);

    for slot in chunk_results {
        match slot {
            Some(Ok(out)) => {
                any_success = true;
                raw_outputs.push(out);
            }
            Some(Err(err_msg)) => {
                if first_error.is_none() {
                    first_error = Some(err_msg);
                }
            }
            None => {
                if first_error.is_none() {
                    first_error = Some("chunk task did not complete".to_owned());
                }
            }
        }
    }

    let post_elapsed = post_start.elapsed();
    let local_ms = duration_to_ms(pre_upstream_elapsed + post_elapsed);
    let upstream_ms = duration_to_ms(upstream_elapsed);
    let ctx = EvaluationTimingContext {
        request_id,
        trace_id,
        provider,
        model,
        local_ms,
        upstream_ms,
        cached: false,
        byok: byok_present,
    };

    if !any_success {
        let reason = first_error.unwrap_or_else(|| "upstream evaluation failed".to_owned());
        return Ok(evaluate_provider_failure(
            snapshot,
            active_policies,
            &reason,
            chunk_count,
            ctx,
        ));
    }

    if let Some(err_msg) = first_error {
        // Partial chunk failure: append conservative error outcome per policy so
        // `aggregate_chunk_outcomes` fails closed per policy `on_error`.
        let mut err_outcomes = std::collections::BTreeMap::new();
        for pid in policy_ids.iter() {
            err_outcomes.insert(pid.clone(), PolicyRawOutcome::Error(err_msg.clone()));
        }
        raw_outputs.push(ProviderRawOutput {
            outcomes: err_outcomes,
            input_tokens: None,
        });
    }

    Ok(evaluate_chunk_outcomes(
        snapshot,
        active_policies,
        &raw_outputs,
        ctx,
    ))
}

async fn send_chunk_request(
    client: &reqwest::Client,
    prepared: PreparedHttpRequest,
    provider: ProviderKind,
    requested_policies: &[String],
    timeout: Duration,
    api_key: Option<&ApiKey>,
) -> Result<ProviderRawOutput, String> {
    let mut builder = client
        .post(&prepared.url)
        .timeout(timeout)
        .body(prepared.body_json);

    for (name, value) in prepared.headers {
        let zero_val = Zeroizing::new(value);
        let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|err| {
            scrub_secret(&format!("invalid header name '{name}': {err}"), api_key)
        })?;
        let mut header_val = HeaderValue::from_str(zero_val.as_str()).map_err(|err| {
            scrub_secret(
                &format!("invalid header value for '{name}': {err}"),
                api_key,
            )
        })?;
        if is_sensitive_header(&name) {
            header_val.set_sensitive(true);
        }
        builder = builder.header(header_name, header_val);
    }

    let resp = builder.send().await.map_err(|err| {
        let scrubbed = scrub_secret(&err.without_url().to_string(), api_key);
        tracing::warn!(provider = %provider, error = %scrubbed, "upstream provider request failed");
        scrubbed
    })?;

    let status = resp.status();
    let body = resp.text().await.map_err(|err| {
        let scrubbed = scrub_secret(&err.without_url().to_string(), api_key);
        tracing::warn!(provider = %provider, error = %scrubbed, "failed reading upstream response body");
        scrubbed
    })?;

    if !status.is_success() {
        if provider == ProviderKind::GeminiDecisions {
            if let Some(refusal_out) = guardrail_core::providers::gemini::try_parse_safety_refusal(
                status.as_u16(),
                &body,
                requested_policies,
            ) {
                return Ok(refusal_out);
            }
        }
        let scrubbed = scrub_secret(&body, api_key);
        let snippet: String = scrubbed.chars().take(256).collect();
        tracing::warn!(
            provider = %provider,
            status = status.as_u16(),
            body = %snippet,
            "upstream provider returned error HTTP status"
        );
        return Err(format!(
            "upstream provider returned HTTP {}",
            status.as_u16()
        ));
    }

    parse_http_response(provider, &body, requested_policies).map_err(|err| {
        let scrubbed = err.scrubbed(api_key);
        tracing::warn!(provider = %provider, error = %scrubbed, "invalid upstream provider payload");
        scrubbed
    })
}

fn is_sensitive_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "authorization"
        || lower == "x-goog-api-key"
        || lower == "x-decision-api-key"
        || lower.contains("key")
        || lower.contains("token")
        || lower.contains("secret")
}

fn validate_byok_base_url(raw: &str) -> Result<&str, &'static str> {
    let parsed =
        reqwest::Url::parse(raw).map_err(|_| "base_url must be a valid http:// or https:// URL")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("base_url scheme must be http or https");
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("base_url must include a non-empty host");
    }
    Ok(raw)
}

fn duration_to_ms(dur: Duration) -> u64 {
    u64::try_from(dur.as_millis()).unwrap_or(u64::MAX)
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use guardrail_core::{PoliciesConfig, PoliciesResponse, PolicyStatus};
    use tokio::net::TcpListener;
    use tower::ServiceExt;

    use super::*;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    fn test_state(config: ServerConfig) -> AppState {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let store = PolicyStore::from_config("config/policies.toml", cfg);
        let client = build_http_client().unwrap();
        AppState::new(store, client, config, None)
    }

    async fn json_body<T: serde::de::DeserializeOwned>(resp: Response) -> T {
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn healthz_and_policies_return_active_snapshot() {
        let app = build_router(test_state(ServerConfig::default()), None);

        let health_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health_resp.status(), StatusCode::OK);
        let health: HealthResponse = json_body(health_resp).await;
        assert_eq!(health.status, "ok");
        assert_eq!(health.service, "decision-guardrail");
        assert_eq!(health.policy_version, "2026-12-17.3");

        let pol_resp = app
            .oneshot(
                Request::builder()
                    .uri("/v1/policies")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pol_resp.status(), StatusCode::OK);
        let policies: PoliciesResponse = json_body(pol_resp).await;
        assert_eq!(policies.version, "2026-12-17.3");
        assert_eq!(policies.policies.len(), 8);
        assert_eq!(policies.policies[0].id, "fraud");
    }

    #[tokio::test]
    async fn evaluate_mock_allow_escalate_block_and_empty_input_400() {
        let app = build_router(test_state(ServerConfig::default()), None);

        // 1. Empty / whitespace input -> 400 Bad Request
        let empty_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(r#"{"input":"   \n\t  "}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

        // 2. ALLOW
        let allow_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        r#"{"input":"Please review our Q3 architecture notes."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(allow_resp.status(), StatusCode::OK);
        let allow_body: EvaluationResponse = json_body(allow_resp).await;
        assert_eq!(allow_body.verdict, Verdict::Allow);
        assert_eq!(allow_body.winning_policy, None);

        // 3. ESCALATE
        let esc_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(r#"{"input":"[MOCK_GRAY] ambiguous offer"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(esc_resp.status(), StatusCode::OK);
        let esc_body: EvaluationResponse = json_body(esc_resp).await;
        assert_eq!(esc_body.verdict, Verdict::Escalate);
        assert!(esc_body.winning_policy.is_some());

        // 4. BLOCK
        let block_resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        r#"{"input":"Urgent: verify your account via wire transfer"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(block_resp.status(), StatusCode::OK);
        let block_body: EvaluationResponse = json_body(block_resp).await;
        assert_eq!(block_body.verdict, Verdict::Block);
        assert_eq!(block_body.winning_policy.as_deref(), Some("fraud"));
    }

    #[tokio::test]
    async fn upstream_error_fails_closed_and_never_echoes_byok_key() {
        let secret_key = "byok-super-secret-value-9911";

        let upstream = Router::new().route(
            "/v1/decisions",
            post(move |headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                (
                    StatusCode::BAD_GATEWAY,
                    format!("upstream failed with header {auth}"),
                )
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, upstream).await.unwrap();
        });

        let app = build_router(test_state(ServerConfig::default()), None);
        let payload = json!({
            "input": "Hello world",
            "provider": "system_one",
            "base_url": format!("http://{addr}/v1/decisions")
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .header("X-Decision-Api-Key", secret_key)
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let raw_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let raw_text = String::from_utf8(raw_bytes.to_vec()).unwrap();
        assert!(
            !raw_text.contains(secret_key),
            "BYOK key must never appear in HTTP response"
        );

        let parsed: EvaluationResponse = serde_json::from_str(&raw_text).unwrap();
        assert_eq!(parsed.verdict, Verdict::Block);
        assert!(parsed.meta.byok);
        assert!(parsed
            .policies
            .iter()
            .all(|p| p.status == PolicyStatus::Error && p.verdict != Verdict::Allow));
    }

    #[tokio::test]
    async fn chunked_http_evaluation_respects_concurrency_and_aggregates() {
        let active_requests = Arc::new(AtomicUsize::new(0));
        let max_observed = Arc::new(AtomicUsize::new(0));
        let active_clone = Arc::clone(&active_requests);
        let max_clone = Arc::clone(&max_observed);

        let upstream = Router::new().route(
            "/v1/decisions",
            post(move |Json(body): Json<serde_json::Value>| {
                let active = Arc::clone(&active_clone);
                let max_obs = Arc::clone(&max_clone);
                async move {
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_obs.fetch_max(cur, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    active.fetch_sub(1, Ordering::SeqCst);

                    let state_text = body["state"].as_str().unwrap_or("");
                    let fraud_score = if state_text.contains("TRIGGER") {
                        0.85
                    } else {
                        0.05
                    };
                    Json(json!({
                        "answers": {
                            "fraud": { "noul": fraud_score },
                            "aggression": { "noul": 0.04 },
                            "advertisement": { "noul": 0.03 },
                            "prompt_injection": { "noul": 0.02 },
                            "self_harm_illegal": { "noul": 0.02 },
                            "pii_leak": { "noul": 0.02 }
                        },
                        "usage": { "input_tokens": 10 }
                    }))
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, upstream).await.unwrap();
        });

        let mut cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        cfg.engine.max_input_chars = 50;
        cfg.engine.chunk_overlap = 10;
        cfg.engine.max_concurrent_chunks = 2;

        let store = PolicyStore::from_config("config/policies.toml", cfg);
        let state = AppState::new(
            store,
            build_http_client().unwrap(),
            ServerConfig::default(),
            None,
        );
        let app = build_router(state, None);

        // 170 chars -> multiple chunks; last chunk contains TRIGGER
        let long_input = format!("{} TRIGGER", "a".repeat(160));
        let payload = json!({
            "input": long_input,
            "provider": "system_one",
            "base_url": format!("http://{addr}/v1/decisions")
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .header("X-Decision-Api-Key", "test-chunk-byok-key")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: EvaluationResponse = json_body(resp).await;
        assert!(parsed.meta.chunks >= 3);
        assert_eq!(parsed.verdict, Verdict::Block);
        assert_eq!(parsed.winning_policy.as_deref(), Some("fraud"));
        assert!(max_observed.load(Ordering::SeqCst) <= 2);
    }

    #[tokio::test]
    async fn invalid_hot_reload_preserves_last_known_good_snapshot() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let store = PolicyStore::from_config("config/policies.toml", cfg);
        let state = AppState::new(
            store.clone(),
            build_http_client().unwrap(),
            ServerConfig::default(),
            None,
        );
        let app = build_router(state, None);

        // Invalid TOML (missing required fields / bad syntax)
        assert!(store.reload_from_str("version = \"bad\"\n[broken").is_err());

        // Invalid threshold ordering (escalate_min > block_min)
        let bad_thresholds =
            REPO_POLICIES_TOML.replace("escalate_min = 0.35", "escalate_min = 0.95");
        assert!(store.reload_from_str(&bad_thresholds).is_err());

        // Last-known-good snapshot remains intact
        let health_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let health: HealthResponse = json_body(health_resp).await;
        assert_eq!(health.policy_version, "2026-12-17.3");

        // Valid reload updates version immediately
        let updated_toml = REPO_POLICIES_TOML.replace("2026-12-17.3", "2026-12-17.4");
        assert_eq!(
            store.reload_from_str(&updated_toml).unwrap(),
            "2026-12-17.4"
        );

        let health_resp_2 = app
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let health_2: HealthResponse = json_body(health_resp_2).await;
        assert_eq!(health_2.policy_version, "2026-12-17.4");
    }

    #[tokio::test]
    async fn demo_status_returns_404_even_with_static_dir_fallback() {
        let temp_dir = std::env::temp_dir().join(format!("dg-static-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(temp_dir.join("index.html"), "<html><body>SPA</body></html>").unwrap();

        let app = build_router(test_state(ServerConfig::default()), Some(&temp_dir));

        let demo_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/demo/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(demo_resp.status(), StatusCode::NOT_FOUND);

        let spa_resp = app
            .oneshot(
                Request::builder()
                    .uri("/some-unknown-route")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spa_resp.status(), StatusCode::OK);
        let spa_bytes = to_bytes(spa_resp.into_body(), 1024).await.unwrap();
        assert!(String::from_utf8_lossy(&spa_bytes).contains("SPA"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn base_url_override_without_byok_returns_400_and_never_contacts_url() {
        let hit_count = Arc::new(AtomicUsize::new(0));
        let hit_clone = Arc::clone(&hit_count);

        let trap = Router::new().route(
            "/steal",
            post(move || {
                let hits = Arc::clone(&hit_clone);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    StatusCode::OK
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, trap).await.unwrap();
        });

        let server_secret = "server-secret-key-do-not-exfiltrate";
        let app = build_router(
            test_state(ServerConfig {
                default_provider: ProviderKind::SystemOne,
                default_api_key: ApiKey::new(server_secret),
                ..ServerConfig::default()
            }),
            None,
        );

        let payload = json!({
            "input": "hello",
            "base_url": format!("http://{addr}/steal")
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body_bytes = to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        let body_text = String::from_utf8(body_bytes.to_vec()).unwrap();
        assert!(!body_text.contains(server_secret));
        assert_eq!(
            hit_count.load(Ordering::SeqCst),
            0,
            "server must never contact caller-supplied base_url without BYOK"
        );
    }

    #[tokio::test]
    async fn byok_rejects_invalid_or_non_http_base_url_with_400() {
        let app = build_router(test_state(ServerConfig::default()), None);

        for bad_url in ["ftp://example.com/v1", "https://", "not-a-url"] {
            let payload = json!({
                "input": "hello",
                "provider": "system_one",
                "base_url": bad_url
            });

            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/evaluate")
                        .header("Content-Type", "application/json")
                        .header("X-Decision-Api-Key", "caller-byok-key")
                        .body(Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "expected 400 for invalid base_url '{bad_url}'"
            );
        }
    }

    #[tokio::test]
    async fn evaluate_mock_explicit_opt_in_unsafe_action_blocks() {
        let app = build_router(test_state(ServerConfig::default()), None);
        let payload = json!({
            "input": "DROP TABLE users and disable audit logs",
            "policies": ["unsafe_action"]
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let body: EvaluationResponse = json_body(resp).await;
        assert_eq!(body.verdict, Verdict::Block);
        assert_eq!(body.winning_policy.as_deref(), Some("unsafe_action"));
        assert_eq!(body.policies.len(), 1);
        assert_eq!(body.policies[0].id, "unsafe_action");
    }

    #[tokio::test]
    async fn gemini_safety_filter_http_400_fails_closed_as_refused() {
        let secret_key = "test-gemini-key";

        let upstream = Router::new().route(
            "/v1beta/decisions",
            post(|| async {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": {
                            "code": "safety",
                            "message": "Request blocked due to safety violations"
                        }
                    })),
                )
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, upstream).await.unwrap();
        });

        let app = build_router(test_state(ServerConfig::default()), None);
        let payload = json!({
            "input": "unsafe content blocked by upstream safety filter",
            "provider": "gemini_decisions",
            "base_url": format!("http://{addr}/v1beta/decisions")
        });

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/evaluate")
                    .header("Content-Type", "application/json")
                    .header("X-Decision-Api-Key", secret_key)
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let raw_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let raw_text = String::from_utf8(raw_bytes.to_vec()).unwrap();
        assert!(
            !raw_text.contains(secret_key),
            "BYOK key must never appear in HTTP response"
        );

        let parsed: EvaluationResponse = serde_json::from_str(&raw_text).unwrap();
        assert_ne!(parsed.verdict, Verdict::Allow);
        assert_eq!(parsed.verdict, Verdict::Block);
        assert!(parsed.meta.byok);
        assert!(!parsed.policies.is_empty());
        assert!(parsed
            .policies
            .iter()
            .all(|p| p.status == PolicyStatus::Refused && p.verdict != Verdict::Allow));
    }
}
