//! Provider routing, Workers AI Clef binding dispatch, BYOK AI Gateway forwarding,
//! and bounded-concurrency multi-chunk execution.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use futures_util::future::join_all;
use guardrail_core::config::PolicySpec;
use guardrail_core::providers::{
    build_http_request, gemini, mock::evaluate_mock, parse_http_response, system_one,
    PolicyRawOutcome, ProviderRawOutput,
};
use guardrail_core::security::{scrub_secret, ApiKey};
use guardrail_core::types::ProviderKind;
use serde::Serialize;
use serde_json::Value;
use worker::url::Host;
use worker::{Env, Fetch, Headers, Method, Request, RequestInit, Url};
use zeroize::Zeroizing;

/// Result of evaluating a single chunk via a Decisions API provider.
#[derive(Debug, Clone)]
pub struct GatewayOutcome {
    /// Parsed per-policy outcomes and optional token count.
    pub raw: ProviderRawOutput,
    /// Whether the upstream/gateway served a cached response.
    pub cached: bool,
}

/// Reads a trimmed non-empty configuration string from Worker vars or secrets.
pub fn env_string(env: &Env, name: &str) -> Option<String> {
    env.var(name)
        .ok()
        .or_else(|| env.secret(name).ok())
        .map(|v| v.to_string().trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Validates a user-supplied `base_url` for the public hosted Worker.
///
/// Enforces `https://` scheme only, non-empty host, no embedded userinfo,
/// and rejects localhost, internal domains, and private/loopback/link-local/
/// unspecified/CGNAT/multicast/ULA/IPv4-mapped IPv4 & IPv6 literals to block SSRF.
pub fn validate_worker_base_url(base_url: Option<&str>) -> std::result::Result<(), String> {
    let Some(raw) = base_url else {
        return Ok(());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("base_url must not be empty".to_owned());
    }

    let parsed = Url::parse(trimmed).map_err(|e| format!("invalid base_url: {e}"))?;
    if parsed.scheme() != "https" {
        return Err("hosted worker requires an https:// base_url".to_owned());
    }

    let authority = trimmed
        .strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or("");
    if !parsed.username().is_empty() || parsed.password().is_some() || authority.contains('@') {
        return Err("base_url must not contain embedded userinfo".to_owned());
    }

    let host = parsed
        .host()
        .ok_or_else(|| "base_url must include a valid host".to_owned())?;

    match host {
        Host::Domain(domain) => validate_domain_host(domain),
        Host::Ipv4(ip) => validate_ipv4_host(ip),
        Host::Ipv6(ip) => validate_ipv6_host(ip),
    }
}

fn validate_domain_host(domain: &str) -> std::result::Result<(), String> {
    let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return Err("base_url host must not be empty".to_owned());
    }
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
        || normalized.ends_with(".home.arpa")
    {
        return Err("base_url host cannot target local or internal domains".to_owned());
    }
    if let Ok(ip) = normalized.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => validate_ipv4_host(v4),
            IpAddr::V6(v6) => validate_ipv6_host(v6),
        };
    }
    Ok(())
}

fn validate_ipv4_host(ip: Ipv4Addr) -> std::result::Result<(), String> {
    if is_disallowed_ipv4(ip) {
        return Err(
            "base_url cannot target private, loopback, or reserved IPv4 addresses".to_owned(),
        );
    }
    Ok(())
}

fn validate_ipv6_host(ip: Ipv6Addr) -> std::result::Result<(), String> {
    if is_disallowed_ipv6(ip) {
        return Err(
            "base_url cannot target private, loopback, or reserved IPv6 addresses".to_owned(),
        );
    }
    Ok(())
}

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (64..=127).contains(&octets[1]);
    let is_zero_network = octets[0] == 0;
    let is_benchmark = octets[0] == 198 && (18..=19).contains(&octets[1]);

    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || is_cgnat
        || is_zero_network
        || is_benchmark
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    let is_ipv4_mapped = ip.to_ipv4_mapped().is_some();
    let is_ipv4_compat_disallowed = ip.to_ipv4().is_some_and(is_disallowed_ipv4);

    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_ula
        || is_link_local
        || is_ipv4_mapped
        || is_ipv4_compat_disallowed
}

/// Builds Cloudflare AI Gateway privacy and optional gateway-auth headers.
///
/// Always disables payload logging (`cf-aig-collect-log-payload: false`) and
/// caching (`cf-aig-skip-cache: true`) when routing through AI Gateway, and
/// attaches `cf-aig-authorization: Bearer ...` when `CF_AIG_TOKEN` is supplied.
#[must_use]
pub fn build_gateway_privacy_headers(
    via_ai_gateway: bool,
    cf_aig_token: Option<&ApiKey>,
) -> Vec<(&'static str, Zeroizing<String>)> {
    if !via_ai_gateway {
        return Vec::new();
    }

    let mut headers = vec![
        (
            "cf-aig-collect-log-payload",
            Zeroizing::new("false".to_owned()),
        ),
        ("cf-aig-skip-cache", Zeroizing::new("true".to_owned())),
    ];
    if let Some(token) = cf_aig_token {
        headers.push((
            "cf-aig-authorization",
            Zeroizing::new(format!("Bearer {}", token.expose())),
        ));
    }
    headers
}

/// Resolves the Cloudflare AI Gateway target URL for BYOK requests when `AI_GATEWAY_BASE_URL`
/// is configured and the caller did not specify a custom `base_url`.
pub fn resolve_ai_gateway_url(
    provider: ProviderKind,
    model: &str,
    user_base_url: Option<&str>,
    ai_gateway_base_url: Option<&str>,
) -> Option<String> {
    if user_base_url.is_some() {
        return None;
    }
    let gw = ai_gateway_base_url
        .map(str::trim)
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| !s.is_empty())?;

    match provider {
        ProviderKind::GeminiDecisions => Some(format!("{gw}/google-ai-studio/v1beta/decisions")),
        ProviderKind::OpenaiDecisions => Some(format!("{gw}/openai/decisions")),
        ProviderKind::CloudflareClef => Some(format!("{gw}/workers-ai/{model}")),
        ProviderKind::SystemOne | ProviderKind::Mock => None,
    }
}

/// Request-scoped parameters for provider chunk evaluation.
#[derive(Debug, Clone, Copy)]
pub struct GatewayParams<'a> {
    /// Decisions API provider to invoke.
    pub provider: ProviderKind,
    /// Effective model identifier.
    pub model: &'a str,
    /// Optional caller-supplied HTTPS `base_url` override.
    pub base_url: Option<&'a str>,
    /// Optional effective `ApiKey` (caller BYOK or server-managed, never logged or persisted).
    pub api_key: Option<&'a ApiKey>,
    /// Whether the caller supplied their own key via `X-Decision-Api-Key`.
    pub is_byok: bool,
    /// Ordered active policy specifications.
    pub active_policies: &'a [&'a PolicySpec],
    /// Maximum concurrent chunk dispatches.
    pub max_concurrent_chunks: usize,
    /// Whether to bypass gateway caching.
    pub bypass_cache: bool,
}

/// Evaluates all text chunks with bounded concurrency (`max_concurrent_chunks`),
/// failing closed per chunk on any upstream error.
pub async fn evaluate_chunks(
    env: &Env,
    params: GatewayParams<'_>,
    chunks: &[&str],
) -> (Vec<ProviderRawOutput>, bool) {
    let requested_ids: Vec<String> = params
        .active_policies
        .iter()
        .map(|p| p.id.clone())
        .collect();
    let batch_size = params.max_concurrent_chunks.max(1);
    let mut outputs = Vec::with_capacity(chunks.len());
    let mut all_cached = !chunks.is_empty();

    for batch in chunks.chunks(batch_size) {
        let futs = batch
            .iter()
            .map(|chunk| evaluate_single_chunk(env, &params, &requested_ids, chunk));

        for result in join_all(futs).await {
            match result {
                Ok(outcome) => {
                    all_cached &= outcome.cached;
                    outputs.push(outcome.raw);
                }
                Err(reason) => {
                    all_cached = false;
                    outputs.push(error_raw_output(params.active_policies, &reason));
                }
            }
        }
    }

    let cached = all_cached && !params.is_byok && !params.bypass_cache;
    (outputs, cached)
}

async fn evaluate_single_chunk(
    env: &Env,
    params: &GatewayParams<'_>,
    requested_ids: &[String],
    chunk: &str,
) -> std::result::Result<GatewayOutcome, String> {
    if params.provider == ProviderKind::Mock {
        return Ok(GatewayOutcome {
            raw: evaluate_mock(chunk, params.active_policies),
            cached: false,
        });
    }

    if params.provider == ProviderKind::CloudflareClef
        && params.api_key.is_none()
        && params.base_url.is_none()
    {
        return evaluate_default_clef(env, params, requested_ids, chunk).await;
    }

    evaluate_via_http(env, params, requested_ids, chunk).await
}

async fn evaluate_default_clef(
    env: &Env,
    params: &GatewayParams<'_>,
    requested_ids: &[String],
    chunk: &str,
) -> std::result::Result<GatewayOutcome, String> {
    let payload_json = system_one::build_payload_json(
        ProviderKind::CloudflareClef,
        params.model,
        chunk,
        params.active_policies,
    )
    .map_err(|e| e.scrubbed(None))?;
    let payload_val: Value = serde_json::from_str(&payload_json)
        .map_err(|e| format!("failed to serialize clef payload: {e}"))?;
    let gateway_id = env_string(env, "AI_GATEWAY_ID");

    if let Ok(ai) = env.ai("AI") {
        let output = run_workers_ai(
            &ai,
            params.model,
            &payload_val,
            gateway_id.as_deref(),
            params.bypass_cache,
        )
        .await
        .map_err(|e| scrub_secret(&format!("workers ai inference failed: {e}"), None))?;

        let raw_json = serde_json::to_string(&output)
            .map_err(|e| format!("failed to serialize workers ai output: {e}"))?;
        let parsed = system_one::parse_http_response(&raw_json, requested_ids)
            .map_err(|e| e.scrubbed(None))?;
        return Ok(GatewayOutcome {
            raw: parsed,
            cached: false,
        });
    }

    // Optional REST fallback when running without an AI binding (requires CF_API_TOKEN + CF_ACCOUNT_ID).
    if let (Some(cf_token_raw), Some(account_id)) = (
        env_string(env, "CF_API_TOKEN"),
        env_string(env, "CF_ACCOUNT_ID"),
    ) {
        let cf_token = ApiKey::new(cf_token_raw);
        let cf_aig_token = env_string(env, "CF_AIG_TOKEN").and_then(ApiKey::new);
        let gw_id = gateway_id.unwrap_or_else(|| "decision-guardrail-gw".to_owned());
        let url = format!(
            "https://gateway.ai.cloudflare.com/v1/{account_id}/{gw_id}/workers-ai/{}",
            params.model
        );
        let bearer_header = Zeroizing::new(format!(
            "Bearer {}",
            cf_token.as_ref().map_or("", ApiKey::expose)
        ));
        let req_headers = [
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("Authorization".to_owned(), bearer_header.to_string()),
        ];
        return execute_prepared_http(HttpDispatch {
            provider: ProviderKind::CloudflareClef,
            url: &url,
            headers: &req_headers,
            body_json: &payload_json,
            api_key: cf_token.as_ref(),
            cf_aig_token: cf_aig_token.as_ref(),
            requested_ids,
            is_byok: false,
            bypass_cache: params.bypass_cache,
            using_ai_gateway: true,
        })
        .await;
    }

    Err("Workers AI binding 'AI' is not configured".to_owned())
}

fn effective_ai_gateway_base(env: &Env, cf_aig_token: Option<&ApiKey>) -> Option<String> {
    if let Some(gw_base) = env_string(env, "AI_GATEWAY_BASE_URL") {
        return Some(gw_base);
    }
    if cf_aig_token.is_some() {
        if let Some(account_id) = env_string(env, "CF_ACCOUNT_ID") {
            let gw_id = env_string(env, "AI_GATEWAY_ID")
                .unwrap_or_else(|| "decision-guardrail-gw".to_owned());
            return Some(format!(
                "https://gateway.ai.cloudflare.com/v1/{account_id}/{gw_id}"
            ));
        }
    }
    None
}

async fn evaluate_via_http(
    env: &Env,
    params: &GatewayParams<'_>,
    requested_ids: &[String],
    chunk: &str,
) -> std::result::Result<GatewayOutcome, String> {
    let cf_aig_token = env_string(env, "CF_AIG_TOKEN").and_then(ApiKey::new);
    let gw_base = effective_ai_gateway_base(env, cf_aig_token.as_ref());
    let routed_url = resolve_ai_gateway_url(
        params.provider,
        params.model,
        params.base_url,
        gw_base.as_deref(),
    );

    let using_ai_gateway = routed_url.is_some();
    let effective_base_url = routed_url.as_deref().or(params.base_url);

    let prepared = build_http_request(
        params.provider,
        Some(params.model),
        effective_base_url,
        params.api_key,
        chunk,
        params.active_policies,
    )
    .map_err(|e| scrub_both(&e.scrubbed(params.api_key), cf_aig_token.as_ref()))?;

    execute_prepared_http(HttpDispatch {
        provider: params.provider,
        url: &prepared.url,
        headers: &prepared.headers,
        body_json: &prepared.body_json,
        api_key: params.api_key,
        cf_aig_token: cf_aig_token.as_ref(),
        requested_ids,
        is_byok: params.is_byok,
        bypass_cache: params.bypass_cache,
        using_ai_gateway,
    })
    .await
}

struct HttpDispatch<'a> {
    provider: ProviderKind,
    url: &'a str,
    headers: &'a [(String, String)],
    body_json: &'a str,
    api_key: Option<&'a ApiKey>,
    cf_aig_token: Option<&'a ApiKey>,
    requested_ids: &'a [String],
    is_byok: bool,
    bypass_cache: bool,
    using_ai_gateway: bool,
}

fn scrub_all(text: &str, api_key: Option<&ApiKey>, cf_aig_token: Option<&ApiKey>) -> String {
    let first = scrub_secret(text, api_key);
    scrub_both(&first, cf_aig_token)
}

fn scrub_both(text: &str, cf_aig_token: Option<&ApiKey>) -> String {
    match cf_aig_token {
        Some(tok) => scrub_secret(text, Some(tok)),
        None => text.to_owned(),
    }
}

async fn execute_prepared_http(
    dispatch: HttpDispatch<'_>,
) -> std::result::Result<GatewayOutcome, String> {
    let headers = Headers::new();
    for (name, value) in dispatch.headers {
        headers.set(name, value).map_err(|e| {
            scrub_all(
                &format!("invalid request header '{name}': {e}"),
                dispatch.api_key,
                dispatch.cf_aig_token,
            )
        })?;
    }

    for (name, value) in
        build_gateway_privacy_headers(dispatch.using_ai_gateway, dispatch.cf_aig_token)
    {
        headers.set(name, value.as_str()).map_err(|e| {
            scrub_all(
                &format!("invalid gateway header '{name}': {e}"),
                dispatch.api_key,
                dispatch.cf_aig_token,
            )
        })?;
    }

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(worker::wasm_bindgen::JsValue::from_str(
            dispatch.body_json,
        )));

    let req = Request::new_with_init(dispatch.url, &init).map_err(|e| {
        scrub_all(
            &format!("failed to construct upstream request: {e}"),
            dispatch.api_key,
            dispatch.cf_aig_token,
        )
    })?;

    let mut resp = Fetch::Request(req).send().await.map_err(|e| {
        scrub_all(
            &format!("upstream fetch failed: {e}"),
            dispatch.api_key,
            dispatch.cf_aig_token,
        )
    })?;

    let status = resp.status_code();
    let cache_hit = !dispatch.is_byok
        && !dispatch.bypass_cache
        && !dispatch.using_ai_gateway
        && (header_eq_ignore_case(resp.headers(), "cf-aig-cache-status", "hit")
            || header_eq_ignore_case(resp.headers(), "cf-cache-status", "hit"));

    let resp_text = resp.text().await.map_err(|e| {
        scrub_all(
            &format!("failed reading upstream body: {e}"),
            dispatch.api_key,
            dispatch.cf_aig_token,
        )
    })?;

    if !(200..300).contains(&status) {
        if dispatch.provider == ProviderKind::GeminiDecisions {
            if let Some(refusal) =
                gemini::try_parse_safety_refusal(status, &resp_text, dispatch.requested_ids)
            {
                return Ok(GatewayOutcome {
                    raw: refusal,
                    cached: false,
                });
            }
        }
        let preview: String = resp_text.chars().take(512).collect();
        let scrubbed = scrub_all(&preview, dispatch.api_key, dispatch.cf_aig_token);
        return Err(format!("upstream HTTP {status}: {scrubbed}"));
    }

    let parsed = parse_http_response(dispatch.provider, &resp_text, dispatch.requested_ids)
        .map_err(|e| scrub_both(&e.scrubbed(dispatch.api_key), dispatch.cf_aig_token))?;

    Ok(GatewayOutcome {
        raw: parsed,
        cached: cache_hit,
    })
}

fn header_eq_ignore_case(headers: &Headers, name: &str, expected: &str) -> bool {
    headers
        .get(name)
        .ok()
        .flatten()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
}

fn error_raw_output(active_policies: &[&PolicySpec], reason: &str) -> ProviderRawOutput {
    let mut outcomes = BTreeMap::new();
    for policy in active_policies {
        outcomes.insert(
            policy.id.clone(),
            PolicyRawOutcome::Error(reason.to_owned()),
        );
    }
    ProviderRawOutput {
        outcomes,
        input_tokens: None,
    }
}

#[derive(Serialize)]
struct AiGatewayOptions<'a> {
    gateway: AiGatewayConfig<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AiGatewayConfig<'a> {
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    skip_cache: Option<bool>,
}

#[cfg(target_arch = "wasm32")]
async fn run_workers_ai(
    ai: &worker::Ai,
    model: &str,
    payload: &Value,
    gateway_id: Option<&str>,
    bypass_cache: bool,
) -> worker::Result<Value> {
    use worker::js_sys::{Function, Promise, Reflect, JSON};
    use worker::send::SendFuture;
    use worker::wasm_bindgen::{JsCast, JsValue};
    use worker::wasm_bindgen_futures::JsFuture;

    if let Some(gw_id) = gateway_id {
        let options = AiGatewayOptions {
            gateway: AiGatewayConfig {
                id: gw_id,
                skip_cache: bypass_cache.then_some(true),
            },
        };
        let payload_str = serde_json::to_string(payload)?;
        let options_str = serde_json::to_string(&options)?;
        let inputs_js = JSON::parse(&payload_str)?;
        let options_js = JSON::parse(&options_str)?;
        let run_prop = Reflect::get(ai.as_ref(), &JsValue::from_str("run"))?;
        let run_fn: Function = run_prop
            .dyn_into()
            .map_err(|_| worker::Error::RustError("Ai.run is not a function".to_owned()))?;
        let promise_val = run_fn.call3(
            ai.as_ref(),
            &JsValue::from_str(model),
            &inputs_js,
            &options_js,
        )?;
        let promise: Promise = promise_val
            .dyn_into()
            .map_err(|_| worker::Error::RustError("Ai.run did not return a Promise".to_owned()))?;
        let output = SendFuture::new(JsFuture::from(promise)).await?;
        let json_str = JSON::stringify(&output)?
            .as_string()
            .ok_or_else(|| worker::Error::RustError("Ai.run returned non-JSON value".to_owned()))?;
        Ok(serde_json::from_str(&json_str)?)
    } else {
        ai.run(model, payload).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_workers_ai(
    ai: &worker::Ai,
    model: &str,
    payload: &Value,
    gateway_id: Option<&str>,
    bypass_cache: bool,
) -> worker::Result<Value> {
    let _ = (gateway_id, bypass_cache);
    let _ = AiGatewayOptions {
        gateway: AiGatewayConfig {
            id: gateway_id.unwrap_or_default(),
            skip_cache: bypass_cache.then_some(true),
        },
    };
    ai.run(model, payload).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hosted_worker_base_url_and_blocks_ssrf_targets() {
        assert!(validate_worker_base_url(None).is_ok());
        assert!(validate_worker_base_url(Some("https://api.openai.com/v1/decisions")).is_ok());
        assert!(validate_worker_base_url(Some(
            "https://generativelanguage.googleapis.com/v1beta/decisions"
        ))
        .is_ok());

        let rejected = [
            "   ",
            "http://api.openai.com/v1/decisions",
            "http://127.0.0.1:8080/v1",
            "ftp://api.openai.com/v1",
            "https://user:pass@api.openai.com/v1",
            "https://user@api.openai.com/v1",
            "https://@api.openai.com/v1",
            "https://localhost/v1",
            "https://localhost:8787/v1",
            "https://sub.localhost/v1",
            "https://printer.local/v1",
            "https://metadata.internal/v1",
            "https://router.home.arpa/v1",
            "https://127.0.0.1/v1",
            "https://127.1.2.3/v1",
            "https://0.0.0.0/v1",
            "https://0.1.2.3/v1",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.1/v1",
            "https://172.16.0.1/v1",
            "https://172.31.255.254/v1",
            "https://192.168.1.1/v1",
            "https://100.64.0.1/v1",
            "https://224.0.0.1/v1",
            "https://[::1]/v1",
            "https://[::]/v1",
            "https://[fe80::1]/v1",
            "https://[fc00::1]/v1",
            "https://[fd12:3456::1]/v1",
            "https://[::ffff:127.0.0.1]/v1",
            "https://[::ffff:169.254.169.254]/v1",
            "https://[::ffff:8.8.8.8]/v1",
        ];

        for target in rejected {
            assert!(
                validate_worker_base_url(Some(target)).is_err(),
                "expected SSRF / invalid base_url rejection for: {target}"
            );
        }
    }

    #[test]
    fn builds_gateway_privacy_and_auth_headers() {
        assert!(build_gateway_privacy_headers(false, None).is_empty());

        let token = ApiKey::new("cf-aig-test-token").unwrap();
        assert!(build_gateway_privacy_headers(false, Some(&token)).is_empty());

        let no_token = build_gateway_privacy_headers(true, None);
        assert_eq!(no_token.len(), 2);
        assert_eq!(no_token[0].0, "cf-aig-collect-log-payload");
        assert_eq!(no_token[0].1.as_str(), "false");
        assert_eq!(no_token[1].0, "cf-aig-skip-cache");
        assert_eq!(no_token[1].1.as_str(), "true");

        let with_token = build_gateway_privacy_headers(true, Some(&token));
        assert_eq!(with_token.len(), 3);
        assert_eq!(with_token[0].0, "cf-aig-collect-log-payload");
        assert_eq!(with_token[0].1.as_str(), "false");
        assert_eq!(with_token[1].0, "cf-aig-skip-cache");
        assert_eq!(with_token[1].1.as_str(), "true");
        assert_eq!(with_token[2].0, "cf-aig-authorization");
        assert_eq!(with_token[2].1.as_str(), "Bearer cf-aig-test-token");
    }

    #[test]
    fn resolves_ai_gateway_urls_unless_user_overrides_base_url_or_unconfigured() {
        assert_eq!(
            resolve_ai_gateway_url(
                ProviderKind::GeminiDecisions,
                "gemini-decision-2",
                None,
                None
            ),
            None
        );

        let gw = Some("https://gateway.ai.cloudflare.com/v1/acc/gw/");
        assert_eq!(
            resolve_ai_gateway_url(ProviderKind::GeminiDecisions, "gemini-decision-2", None, gw)
                .as_deref(),
            Some("https://gateway.ai.cloudflare.com/v1/acc/gw/google-ai-studio/v1beta/decisions")
        );
        assert_eq!(
            resolve_ai_gateway_url(ProviderKind::OpenaiDecisions, "gpt-6-luna", None, gw)
                .as_deref(),
            Some("https://gateway.ai.cloudflare.com/v1/acc/gw/openai/decisions")
        );
        assert_eq!(
            resolve_ai_gateway_url(
                ProviderKind::CloudflareClef,
                "@cf/cloudflare/clef-2",
                None,
                gw
            )
            .as_deref(),
            Some("https://gateway.ai.cloudflare.com/v1/acc/gw/workers-ai/@cf/cloudflare/clef-2")
        );
        assert_eq!(
            resolve_ai_gateway_url(
                ProviderKind::GeminiDecisions,
                "gemini-decision-2",
                Some("https://custom.example.com/v1"),
                gw
            ),
            None
        );
        assert_eq!(
            resolve_ai_gateway_url(ProviderKind::SystemOne, "jev-1.16.0", None, gw),
            None
        );
    }
}
