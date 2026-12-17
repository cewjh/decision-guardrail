//! Asynchronous Langfuse v4.100.0 telemetry dispatcher via `ctx.wait_until(...)`.
//!
//! Emits OTLP/JSON traces (`x-langfuse-ingestion-version: 4`) and deterministic
//! idempotent scores without blocking the response or ever recording BYOK keys.

use guardrail_core::telemetry::{
    build_langfuse_scores_payload, build_otlp_trace_payload, langfuse_v4_otlp_headers,
    OtlpTraceContext,
};
use guardrail_core::types::EvaluationResponse;
use serde_json::Value;
use worker::{console_warn, Context, Env, Fetch, Headers, Method, Request, RequestInit};

use crate::gateway::env_string;

/// Dispatches non-blocking Langfuse v4 OTLP traces and batch scores when
/// `LANGFUSE_SECRET_KEY` and `LANGFUSE_HOST` are configured.
pub fn dispatch_langfuse_telemetry(
    env: &Env,
    ctx: &Context,
    response: &EvaluationResponse,
    start_ms: u64,
    end_ms: u64,
    span_id: String,
) {
    let Some(secret_key) = env_string(env, "LANGFUSE_SECRET_KEY") else {
        return;
    };
    let Some(host_raw) = env_string(env, "LANGFUSE_HOST") else {
        return;
    };
    let host = host_raw.trim_end_matches('/').to_owned();
    if !(host.starts_with("https://") || host.starts_with("http://")) {
        return;
    }

    let public_key = env_string(env, "LANGFUSE_PUBLIC_KEY");
    let project_id = env_string(env, "LANGFUSE_PROJECT_ID").unwrap_or_default();
    let auth_header = build_auth_header(public_key.as_deref(), &secret_key);

    let trace_ctx = OtlpTraceContext {
        trace_id: response.trace_id.clone(),
        span_id,
        span_name: "guardrail.evaluate".to_owned(),
        start_time_unix_nano: start_ms.saturating_mul(1_000_000),
        end_time_unix_nano: end_ms.max(start_ms).saturating_mul(1_000_000),
        experiment: None,
    };

    let otlp_payload = build_otlp_trace_payload(response, &trace_ctx);
    let scores_payload = build_langfuse_scores_payload(response);

    ctx.wait_until(async move {
        let trace_url = format!("{host}/api/public/otel/v1/traces");
        let otlp_headers = langfuse_v4_otlp_headers(&auth_header, &project_id);
        let filtered_otlp_headers: Vec<(String, String)> = otlp_headers
            .into_iter()
            .filter(|(k, v)| !(*k == "langfuse-project-id" && v.is_empty()))
            .map(|(k, v)| (k.to_owned(), v))
            .collect();

        if let Err(err) = post_json(&trace_url, &filtered_otlp_headers, &otlp_payload).await {
            console_warn!("langfuse OTLP trace dispatch skipped: {err}");
        }

        let scores_url = format!("{host}/api/public/scores");
        let score_headers = vec![
            ("Authorization".to_owned(), auth_header),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ];

        if let Err(err) = post_json(&scores_url, &score_headers, &scores_payload).await {
            console_warn!("langfuse batch scores dispatch skipped: {err}");
        }
    });
}

/// Builds a Langfuse `Authorization` header (`Basic` when public+secret exist, else `Bearer`).
pub fn build_auth_header(public_key: Option<&str>, secret_key: &str) -> String {
    match public_key.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pub_key) => format!(
            "Basic {}",
            base64_encode(format!("{pub_key}:{secret_key}").as_bytes())
        ),
        None => format!("Bearer {secret_key}"),
    }
}

async fn post_json(
    url: &str,
    headers_list: &[(String, String)],
    payload: &Value,
) -> std::result::Result<(), String> {
    let body = serde_json::to_string(payload).map_err(|e| format!("json error: {e}"))?;
    let headers = Headers::new();
    for (name, value) in headers_list {
        headers
            .set(name, value)
            .map_err(|e| format!("header '{name}' error: {e}"))?;
    }

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(worker::wasm_bindgen::JsValue::from_str(&body)));

    let req = Request::new_with_init(url, &init).map_err(|e| format!("request init error: {e}"))?;
    let resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("fetch error: {e}"))?;

    let status = resp.status_code();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }

    Ok(())
}

/// Standard RFC 4648 Base64 encoder for HTTP Basic Auth headers.
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);

    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_rfc4648_base64_and_auth_headers() {
        assert_eq!(base64_encode(b"pk-lf:sk-lf"), "cGstbGY6c2stbGY=");
        assert_eq!(
            build_auth_header(Some("pk-lf"), "sk-lf"),
            "Basic cGstbGY6c2stbGY="
        );
        assert_eq!(build_auth_header(None, "sk-lf"), "Bearer sk-lf");
    }
}
