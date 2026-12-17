//! Cloudflare Workers entrypoint for Decision Guardrail (`guardrail-worker`).
//!
//! Serves `/healthz`, `/v1/policies`, `/v1/evaluate`, `/v1/demo/status`, and delegates
//! remaining paths to the Workers Static Assets `ASSETS` binding.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod demo_status;
pub mod gateway;
pub mod telemetry;

use std::sync::OnceLock;

use guardrail_core::chunking::chunk_text;
use guardrail_core::config::{ConfigError, PoliciesConfig};
use guardrail_core::engine::{evaluate_chunk_outcomes, EvaluationTimingContext};
use guardrail_core::security::{scrub_secret, ApiKey};
use guardrail_core::types::{EvaluateRequest, HealthResponse, ProviderKind};
use serde::Serialize;
use worker::{
    event, Context, Cors, Date, Env, Method, Request, Response, Result, RouteContext, Router,
};

use crate::demo_status::build_demo_status;
use crate::gateway::{env_string, evaluate_chunks, validate_worker_base_url, GatewayParams};
use crate::telemetry::dispatch_langfuse_telemetry;

const POLICIES_TOML: &str = include_str!("../../../config/policies.toml");
const MAX_REQUEST_BODY_BYTES: usize = 1_048_576;

static POLICIES_CACHE: OnceLock<std::result::Result<PoliciesConfig, String>> = OnceLock::new();

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

fn load_policies() -> std::result::Result<&'static PoliciesConfig, &'static str> {
    POLICIES_CACHE
        .get_or_init(|| PoliciesConfig::from_toml_str(POLICIES_TOML).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(String::as_str)
}

fn api_cors() -> Cors {
    Cors::new()
        .with_origins(["*"])
        .with_methods([Method::Get, Method::Post, Method::Options])
        .with_allowed_headers(["Content-Type", "X-Decision-Api-Key"])
        .with_max_age(86_400)
}

fn json_with_cors<T: Serialize>(status: u16, value: &T) -> Result<Response> {
    Response::from_json(value)?
        .with_status(status)
        .with_cors(&api_cors())
}

fn json_error(status: u16, message: &str) -> Result<Response> {
    json_with_cors(status, &ErrorBody { error: message })
}

/// Cloudflare Worker HTTP fetch entrypoint.
#[event(fetch)]
pub async fn fetch(req: Request, env: Env, ctx: Context) -> Result<Response> {
    let router = Router::with_data(ctx);

    router
        .get_async("/healthz", handle_healthz)
        .get_async("/v1/policies", handle_policies)
        .post_async("/v1/evaluate", handle_evaluate)
        .get_async("/v1/demo/status", handle_demo_status)
        .options_async("/healthz", handle_preflight)
        .options_async("/v1/*path", handle_preflight)
        .or_else_any_method_async("/*path", handle_static_assets)
        .run(req, env)
        .await
}

async fn handle_preflight(_req: Request, _ctx: RouteContext<Context>) -> Result<Response> {
    Response::empty()?.with_status(204).with_cors(&api_cors())
}

async fn handle_healthz(_req: Request, _ctx: RouteContext<Context>) -> Result<Response> {
    let config = match load_policies() {
        Ok(cfg) => cfg,
        Err(err) => return json_error(500, err),
    };

    let body = HealthResponse {
        status: "ok".to_owned(),
        service: "decision-guardrail".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        policy_version: config.version.clone(),
    };
    json_with_cors(200, &body)
}

async fn handle_policies(_req: Request, _ctx: RouteContext<Context>) -> Result<Response> {
    let config = match load_policies() {
        Ok(cfg) => cfg,
        Err(err) => return json_error(500, err),
    };

    let mut resp = json_with_cors(200, &config.to_public_response())?;
    resp.headers_mut()
        .set("Cache-Control", "public, max-age=300")?;
    Ok(resp)
}

async fn handle_demo_status(_req: Request, ctx: RouteContext<Context>) -> Result<Response> {
    let status = build_demo_status(&ctx.env).await;
    let mut resp = json_with_cors(200, &status)?;
    resp.headers_mut().set("Cache-Control", "no-store")?;
    Ok(resp)
}

async fn handle_evaluate(mut req: Request, ctx: RouteContext<Context>) -> Result<Response> {
    let t_start = Date::now().as_millis();
    let config = match load_policies() {
        Ok(cfg) => cfg,
        Err(err) => return json_error(500, err),
    };

    // Outermost BYOK extraction; ApiKey never implements Display or Serialize.
    let api_key = req
        .headers()
        .get("X-Decision-Api-Key")
        .ok()
        .flatten()
        .and_then(ApiKey::new);
    let is_byok = api_key.is_some();

    if !is_byok {
        if let Ok(limiter) = ctx.env.rate_limiter("DEMO_RATE_LIMITER") {
            let client_ip = req
                .headers()
                .get("CF-Connecting-IP")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "unknown".to_owned());
            if let Ok(outcome) = limiter.limit(format!("demo:{client_ip}")).await {
                if !outcome.success {
                    return json_error(
                        429,
                        "Demo rate limit exceeded (20 requests per 60s). Supply X-Decision-Api-Key or retry shortly.",
                    );
                }
            }
        }
    }

    let raw_body = match req.text().await {
        Ok(text) => text,
        Err(err) => {
            let msg = scrub_secret(
                &format!("failed to read request body: {err}"),
                api_key.as_ref(),
            );
            return json_error(400, &msg);
        }
    };
    if raw_body.len() > MAX_REQUEST_BODY_BYTES {
        return json_error(413, "request payload exceeds 1 MiB limit");
    }

    let payload: EvaluateRequest = match serde_json::from_str(&raw_body) {
        Ok(parsed) => parsed,
        Err(err) => {
            let msg = scrub_secret(&format!("invalid JSON body: {err}"), api_key.as_ref());
            return json_error(400, &msg);
        }
    };

    if payload.input.trim().is_empty() {
        return json_error(400, "input must not be empty");
    }

    if !is_byok
        && payload
            .base_url
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
    {
        return json_error(
            400,
            "base_url override requires an X-Decision-Api-Key header",
        );
    }

    if let Err(msg) = validate_worker_base_url(payload.base_url.as_deref()) {
        return json_error(400, &msg);
    }

    let active_policies = match config.resolve_active_policies(payload.policies.as_deref()) {
        Ok(policies) => policies,
        Err(err) => return json_error(map_config_error_status(&err), &err.to_string()),
    };

    let provider = payload.provider.unwrap_or(ProviderKind::CloudflareClef);
    let server_gemini_key = env_string(&ctx.env, "GEMINI_API_KEY").and_then(ApiKey::new);
    let requires_byok = matches!(
        provider,
        ProviderKind::OpenaiDecisions | ProviderKind::SystemOne
    ) || (provider == ProviderKind::GeminiDecisions
        && server_gemini_key.is_none());
    if !is_byok && requires_byok {
        return json_error(
            400,
            &format!("provider '{provider}' requires an X-Decision-Api-Key header"),
        );
    }

    let effective_key = api_key
        .as_ref()
        .or(if provider == ProviderKind::GeminiDecisions {
            server_gemini_key.as_ref()
        } else {
            None
        });

    let model = resolve_model(&ctx.env, provider, payload.model.as_deref());
    let chunks = chunk_text(
        &payload.input,
        config.engine.max_input_chars,
        config.engine.chunk_overlap,
    );

    let t_upstream_start = Date::now().as_millis();
    let (chunk_outputs, cached) = evaluate_chunks(
        &ctx.env,
        GatewayParams {
            provider,
            model: &model,
            base_url: payload.base_url.as_deref(),
            api_key: effective_key,
            is_byok,
            active_policies: &active_policies,
            max_concurrent_chunks: config.engine.max_concurrent_chunks,
            bypass_cache: payload.bypass_cache,
        },
        &chunks,
    )
    .await;
    let t_upstream_end = Date::now().as_millis();
    let upstream_ms = t_upstream_end.saturating_sub(t_upstream_start);

    let (trace_id, span_id, request_id) = generate_correlation_ids(t_start);
    let t_after_eval = Date::now().as_millis();
    let local_ms = t_after_eval
        .saturating_sub(t_start)
        .saturating_sub(upstream_ms);

    let timing_ctx = EvaluationTimingContext {
        request_id,
        trace_id,
        provider,
        model,
        local_ms,
        upstream_ms,
        cached,
        byok: is_byok,
    };

    let response = evaluate_chunk_outcomes(config, &active_policies, &chunk_outputs, timing_ctx);

    dispatch_langfuse_telemetry(
        &ctx.env,
        &ctx.data,
        &response,
        t_start,
        t_after_eval,
        span_id,
    );

    json_with_cors(200, &response)
}

async fn handle_static_assets(req: Request, ctx: RouteContext<Context>) -> Result<Response> {
    if let Ok(assets) = ctx.env.assets("ASSETS") {
        return assets.fetch_request(req).await;
    }
    json_error(404, "not found")
}

fn map_config_error_status(err: &ConfigError) -> u16 {
    match err {
        ConfigError::UnknownPolicy(_) | ConfigError::NoActivePolicies => 400,
        _ => 500,
    }
}

fn resolve_model(env: &Env, provider: ProviderKind, override_model: Option<&str>) -> String {
    if let Some(m) = override_model.map(str::trim).filter(|m| !m.is_empty()) {
        return m.to_owned();
    }
    if provider == ProviderKind::CloudflareClef {
        if let Some(default_model) = env_string(env, "DEFAULT_MODEL") {
            return default_model;
        }
    }
    if provider == ProviderKind::GeminiDecisions {
        if let Some(gemini_model) = env_string(env, "GEMINI_MODEL") {
            return gemini_model;
        }
    }
    provider.default_model().to_owned()
}

fn generate_correlation_ids(seed_ms: u64) -> (String, String, String) {
    let mut bytes = [0u8; 24];
    fill_random_bytes(&mut bytes, seed_ms);
    let trace_id = encode_hex(&bytes[0..16]);
    let span_id = encode_hex(&bytes[16..24]);
    let request_id = format!("req_{}", &trace_id[..16]);
    (trace_id, span_id, request_id)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

#[cfg(target_arch = "wasm32")]
fn fill_random_bytes(dest: &mut [u8], seed_ms: u64) {
    use worker::js_sys::{self, Function, Reflect, Uint8Array};
    use worker::wasm_bindgen::{JsCast, JsValue};

    let mut try_web_crypto = || -> Option<()> {
        let global = js_sys::global();
        let crypto = Reflect::get(&global, &JsValue::from_str("crypto")).ok()?;
        let get_random = Reflect::get(&crypto, &JsValue::from_str("getRandomValues")).ok()?;
        let func: Function = get_random.dyn_into().ok()?;
        let array = Uint8Array::new_with_length(dest.len() as u32);
        func.call1(&crypto, &array).ok()?;
        array.copy_to(dest);
        Some(())
    };

    if try_web_crypto().is_none() {
        fill_fallback_bytes(dest, seed_ms);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fill_random_bytes(dest: &mut [u8], seed_ms: u64) {
    fill_fallback_bytes(dest, seed_ms);
}

fn fill_fallback_bytes(dest: &mut [u8], seed_ms: u64) {
    let mut state = seed_ms ^ 0x9E37_79B9_7F4A_7C15;
    for chunk in dest.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        for (dst, src) in chunk.iter_mut().zip(bytes.iter()) {
            *dst = *src;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_policies_toml_parses_and_exposes_eight_policies() {
        let cfg = load_policies().expect("compiled policies.toml must be valid");
        let public = cfg.to_public_response();
        assert_eq!(public.policies.len(), 8);
        assert_eq!(public.version, "2026-12-17.3");
        assert_eq!(
            public
                .policies
                .iter()
                .filter(|p| p.enabled_by_default)
                .count(),
            6
        );
    }

    #[test]
    fn correlation_ids_have_expected_otel_lengths() {
        let (trace_id, span_id, req_id) = generate_correlation_ids(1_797_532_205_000);
        assert_eq!(trace_id.len(), 32);
        assert!(trace_id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(span_id.len(), 16);
        assert!(span_id.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(req_id.starts_with("req_"));
    }
}
