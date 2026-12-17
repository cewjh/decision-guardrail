//! Async non-blocking Langfuse v4 OTLP/JSON trace and batch score exporter.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::{HeaderName, HeaderValue};
use guardrail_core::telemetry::{
    build_langfuse_scores_payload, build_otlp_trace_payload, langfuse_v4_otlp_headers,
    OtlpTraceContext,
};
use guardrail_core::{scrub_secret, ApiKey, EvaluationResponse};
use zeroize::Zeroizing;

const TELEMETRY_TIMEOUT: Duration = Duration::from_secs(5);

/// Runtime configuration for optional Langfuse v4 observability.
#[derive(Clone)]
pub struct LangfuseConfig {
    host: String,
    project_id: String,
    auth_header: ApiKey,
}

impl LangfuseConfig {
    /// Reads Langfuse configuration from environment variables.
    ///
    /// Returns `None` unless both `LANGFUSE_SECRET_KEY` and `LANGFUSE_HOST` are non-empty.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let secret_key = read_non_empty_env("LANGFUSE_SECRET_KEY")?;
        let host = read_non_empty_env("LANGFUSE_HOST")?;
        let public_key = read_non_empty_env("LANGFUSE_PUBLIC_KEY");
        let project_id = read_non_empty_env("LANGFUSE_PROJECT_ID").unwrap_or_default();

        let auth_raw = Zeroizing::new(match public_key {
            Some(pub_key) => {
                let credentials = Zeroizing::new(format!("{pub_key}:{secret_key}"));
                format!("Basic {}", encode_base64(credentials.as_bytes()))
            }
            None => format!("Bearer {secret_key}"),
        });

        let auth_header = ApiKey::new(auth_raw.as_str())?;

        Some(Self {
            host: host.trim_end_matches('/').to_owned(),
            project_id,
            auth_header,
        })
    }
}

/// Returns the current Unix timestamp in nanoseconds, or `0` if system clock is pre-epoch.
#[must_use]
pub fn now_unix_nano() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    u64::try_from(nanos).unwrap_or(u64::MAX)
}

/// Spawns a non-blocking background task that exports OTLP/JSON trace and batch scores to Langfuse v4.
pub fn spawn_langfuse_export(
    client: reqwest::Client,
    config: Option<Arc<LangfuseConfig>>,
    response: EvaluationResponse,
    span_id: String,
    start_time_unix_nano: u64,
    end_time_unix_nano: u64,
) {
    let Some(cfg) = config else {
        return;
    };

    tokio::spawn(async move {
        export_trace_and_scores(
            &client,
            &cfg,
            &response,
            span_id,
            start_time_unix_nano,
            end_time_unix_nano,
        )
        .await;
    });
}

async fn export_trace_and_scores(
    client: &reqwest::Client,
    cfg: &LangfuseConfig,
    response: &EvaluationResponse,
    span_id: String,
    start_time_unix_nano: u64,
    end_time_unix_nano: u64,
) {
    let otlp_ctx = OtlpTraceContext {
        trace_id: response.trace_id.clone(),
        span_id,
        span_name: "guardrail.evaluate".to_owned(),
        start_time_unix_nano,
        end_time_unix_nano: end_time_unix_nano.max(start_time_unix_nano),
        experiment: None,
    };
    let trace_payload = build_otlp_trace_payload(response, &otlp_ctx);
    let traces_url = format!("{}/api/public/otel/v1/traces", cfg.host);

    let mut trace_req = client
        .post(&traces_url)
        .timeout(TELEMETRY_TIMEOUT)
        .json(&trace_payload);

    for (name, val) in langfuse_v4_otlp_headers(cfg.auth_header.expose(), &cfg.project_id) {
        if name.eq_ignore_ascii_case("langfuse-project-id") && cfg.project_id.trim().is_empty() {
            continue;
        }
        let zero_val = Zeroizing::new(val);
        if let (Ok(header_name), Ok(mut header_val)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(zero_val.as_str()),
        ) {
            if name.eq_ignore_ascii_case("authorization") {
                header_val.set_sensitive(true);
            }
            trace_req = trace_req.header(header_name, header_val);
        }
    }

    if let Err(err) = send_and_check(trace_req, &cfg.auth_header, "otlp_traces").await {
        tracing::warn!(error = %err, "langfuse OTLP trace export failed");
    }

    let scores_payload = build_langfuse_scores_payload(response);
    let scores_url = format!("{}/api/public/scores", cfg.host);
    let auth_val_str = Zeroizing::new(cfg.auth_header.expose().to_owned());
    let mut scores_req = client
        .post(&scores_url)
        .timeout(TELEMETRY_TIMEOUT)
        .header("Content-Type", "application/json")
        .json(&scores_payload);

    if let Ok(mut auth_val) = HeaderValue::from_str(auth_val_str.as_str()) {
        auth_val.set_sensitive(true);
        scores_req = scores_req.header(axum::http::header::AUTHORIZATION, auth_val);
    }

    if let Err(err) = send_and_check(scores_req, &cfg.auth_header, "scores").await {
        tracing::warn!(error = %err, "langfuse batch scores export failed");
    }
}

async fn send_and_check(
    request: reqwest::RequestBuilder,
    auth_header: &ApiKey,
    endpoint_kind: &'static str,
) -> Result<(), String> {
    let resp = request
        .send()
        .await
        .map_err(|err| scrub_secret(&err.without_url().to_string(), Some(auth_header)))?;

    let status = resp.status();
    if status.is_success() {
        return Ok(());
    }

    let body = resp.text().await.unwrap_or_default();
    let scrubbed_body = scrub_secret(&body, Some(auth_header));
    Err(format!(
        "langfuse {endpoint_kind} returned HTTP {}: {}",
        status.as_u16(),
        scrubbed_body.chars().take(256).collect::<String>()
    ))
}

fn read_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::{Json, Router};
    use guardrail_core::{
        evaluate_mock_request, EvaluationTimingContext, PoliciesConfig, ProviderKind,
    };
    use serde_json::Value;
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    #[test]
    fn base64_encodes_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"pk:sk"), "cGs6c2s=");
    }

    #[tokio::test]
    async fn langfuse_export_sends_v4_otlp_headers_and_scores_without_secrets() {
        let trace_captured: Arc<Mutex<Option<(HeaderMap, Value)>>> = Arc::new(Mutex::new(None));
        let scores_captured: Arc<Mutex<Option<(HeaderMap, Value)>>> = Arc::new(Mutex::new(None));
        let tc = Arc::clone(&trace_captured);
        let sc = Arc::clone(&scores_captured);

        let app = Router::new()
            .route(
                "/api/public/otel/v1/traces",
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    let tc = Arc::clone(&tc);
                    async move {
                        *tc.lock().await = Some((headers, body));
                        StatusCode::OK
                    }
                }),
            )
            .route(
                "/api/public/scores",
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    let sc = Arc::clone(&sc);
                    async move {
                        *sc.lock().await = Some((headers, body));
                        StatusCode::OK
                    }
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();
        let resp = evaluate_mock_request(
            &cfg,
            &active,
            "Urgent wire transfer verify your account",
            EvaluationTimingContext {
                request_id: "req_lf_1".to_owned(),
                trace_id: "0123456789abcdef0123456789abcdef".to_owned(),
                provider: ProviderKind::Mock,
                model: "mock-decision-v1".to_owned(),
                local_ms: 1,
                upstream_ms: 0,
                cached: false,
                byok: true,
            },
        );

        let lf_cfg = LangfuseConfig {
            host: format!("http://{addr}"),
            project_id: "proj_test_123".to_owned(),
            auth_header: ApiKey::new("Basic cGs6c2s=").unwrap(),
        };

        export_trace_and_scores(
            &reqwest::Client::new(),
            &lf_cfg,
            &resp,
            "0123456789abcdef".to_owned(),
            1_700_000_000_000_000_000,
            1_700_000_000_001_000_000,
        )
        .await;

        let (trace_headers, trace_body) = trace_captured.lock().await.clone().expect("trace");
        assert_eq!(trace_headers["x-langfuse-ingestion-version"], "4");
        assert_eq!(trace_headers["langfuse-project-id"], "proj_test_123");
        assert_eq!(trace_headers["authorization"], "Basic cGs6c2s=");
        assert!(
            trace_body["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["traceId"]
                .as_str()
                .is_some()
        );

        let (scores_headers, scores_body) = scores_captured.lock().await.clone().expect("scores");
        assert_eq!(scores_headers["authorization"], "Basic cGs6c2s=");
        let arr = scores_body.as_array().expect("batch scores array");
        assert_eq!(arr.len(), 4);

        // When project_id is empty/whitespace, langfuse-project-id header must be omitted.
        *trace_captured.lock().await = None;
        let lf_cfg_no_proj = LangfuseConfig {
            host: format!("http://{addr}"),
            project_id: "   ".to_owned(),
            auth_header: ApiKey::new("Basic cGs6c2s=").unwrap(),
        };
        export_trace_and_scores(
            &reqwest::Client::new(),
            &lf_cfg_no_proj,
            &resp,
            "0123456789abcdef".to_owned(),
            1_700_000_000_000_000_000,
            1_700_000_000_001_000_000,
        )
        .await;
        let (no_proj_headers, _) = trace_captured.lock().await.clone().expect("trace no proj");
        assert!(no_proj_headers.get("langfuse-project-id").is_none());
    }
}
