//! `GET /v1/demo/status` handler with tiered Cloudflare Worker Cache API caching.
//!
//! - Model metadata (`/ai/models/search?q=clef`) is cached for 3 hours (`10,800s`).
//! - Daily Workers AI Neurons (GraphQL `aiInferenceAdaptiveGroups`) are cached for 3 minutes (`180s`)
//!   and degrade gracefully to `neurons_quota: null` when analytics credentials are absent or lag.

use guardrail_core::types::ProviderKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use worker::{Cache, Date, Env, Fetch, Headers, Method, Request, RequestInit, Response};

use crate::gateway::{env_string, resolve_ai_gateway_url};

const MODEL_CACHE_TTL_SECS: u32 = 10_800;
const NEURONS_CACHE_TTL_SECS: u32 = 180;
const GEMINI_USAGE_CACHE_TTL_SECS: u32 = 180;
const FREE_DAILY_NEURONS_LIMIT: u64 = 10_000;
const MODEL_CACHE_KEY: &str = "https://cache.internal/v1/demo/model-info";

/// Public model metadata returned inside `/v1/demo/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Model identifier (`@cf/cloudflare/clef-2`).
    pub name: String,
    /// Human-readable description from Cloudflare AI catalog or static fallback.
    pub description: String,
    /// UTC ISO-8601 timestamp when this metadata was fetched/cached.
    pub cached_at: String,
}

/// Approximate daily Workers AI Neurons usage on the Workers Free tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeuronsQuota {
    /// Workers Free daily allowance (`10000`).
    pub daily_limit: u64,
    /// Approximate Neurons consumed for the current UTC day.
    pub used_approx: u64,
    /// Approximate Neurons remaining (`max(0, daily_limit - used_approx)`).
    pub remaining_approx: u64,
    /// Always `true` because GraphQL Analytics lags upstream by minutes.
    pub approx: bool,
    /// UTC ISO-8601 timestamp when this figure was cached.
    pub cached_at: String,
}

/// Fixed-window rate limit metadata advertised by `/v1/demo/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitInfo {
    /// Rate limit window duration in seconds.
    pub window_seconds: u32,
    /// Maximum unauthenticated demo requests per window.
    pub max_requests: u32,
}

/// Published Gemini Decisions free-tier rate limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeminiRateLimits {
    /// Maximum requests per minute.
    pub rpm: u64,
    /// Maximum input tokens per minute.
    pub tpm: u64,
    /// Maximum requests per day.
    pub rpd: u64,
}

/// Approximate daily Gemini Decisions gateway usage for the current UTC day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeminiUsageToday {
    /// Daily request limit configured for the hosted free tier.
    pub daily_limit: u64,
    /// Approximate requests dispatched through AI Gateway today.
    pub requests_used_approx: u64,
    /// Approximate requests remaining (`max(0, daily_limit - requests_used_approx)`).
    pub requests_remaining_approx: u64,
    /// Approximate cumulative input tokens across gateway requests today.
    pub input_tokens_approx: u64,
    /// Always `true` because GraphQL Analytics lags upstream by minutes.
    pub approx: bool,
    /// Attribution scope (`"gateway"`).
    pub scope: String,
    /// UTC ISO-8601 timestamp when this figure was cached.
    pub cached_at: String,
}

/// Hosted Gemini Free Tier status and limits advertised by `/v1/demo/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeminiStatus {
    /// Whether the Worker has a server-managed `GEMINI_API_KEY` configured.
    pub enabled: bool,
    /// Provider identifier (`"gemini_decisions"`).
    pub provider: String,
    /// Default Gemini Decisions model identifier.
    pub model: String,
    /// Billing/service tier (`"free"`).
    pub tier: String,
    /// Configured free-tier rate limits.
    pub limits: GeminiRateLimits,
    /// Cached daily AI Gateway usage, or `null` when unavailable or direct-routed.
    pub usage_today: Option<GeminiUsageToday>,
}

/// Response payload for `GET /v1/demo/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoStatusResponse {
    /// Deployment mode (`"hosted_demo"`).
    pub mode: &'static str,
    /// Default Decisions API provider (`"cloudflare_clef"`).
    pub default_provider: &'static str,
    /// Default Workers AI model (`"@cf/cloudflare/clef-2"`).
    pub default_model: String,
    /// Cached model catalog metadata.
    pub model_info: ModelInfo,
    /// Cached daily Neurons usage, or `null` if unavailable.
    pub neurons_quota: Option<NeuronsQuota>,
    /// Server demo rate limit contract.
    pub rate_limit: RateLimitInfo,
    /// Hosted Gemini Free Tier configuration and optional usage analytics.
    pub gemini_status: GeminiStatus,
}

fn env_u64(env: &Env, name: &str, default: u64) -> u64 {
    env_string(env, name)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(default)
}

/// Builds the `GET /v1/demo/status` payload using tiered Worker Cache API lookups.
pub async fn build_demo_status(env: &Env) -> DemoStatusResponse {
    let now_ms = Date::now().as_millis();
    let now_iso = format_utc_iso8601(now_ms);
    let today_utc = format_utc_date(now_ms);
    let default_model =
        env_string(env, "DEFAULT_MODEL").unwrap_or_else(|| "@cf/cloudflare/clef-2".to_owned());

    let account_id = env_string(env, "CF_ACCOUNT_ID");
    let analytics_token = env_string(env, "CF_ANALYTICS_TOKEN");
    let api_token = analytics_token
        .clone()
        .or_else(|| env_string(env, "CF_API_TOKEN"));
    let gateway_id =
        env_string(env, "AI_GATEWAY_ID").unwrap_or_else(|| "decision-guardrail-gw".to_owned());

    let gemini_enabled = env_string(env, "GEMINI_API_KEY").is_some();
    let gemini_model =
        env_string(env, "GEMINI_MODEL").unwrap_or_else(|| "gemini-decision-2".to_owned());
    let rpm = env_u64(env, "GEMINI_FREE_RPM", 200);
    let tpm = env_u64(env, "GEMINI_FREE_TPM", 50_000);
    let rpd = env_u64(env, "GEMINI_FREE_RPD", 10_000);

    let cache = Cache::default();
    let model_info = fetch_cached_model_info(
        &cache,
        account_id.as_deref(),
        api_token.as_deref(),
        &default_model,
        &now_iso,
    )
    .await;

    let neurons_quota = fetch_cached_neurons_quota(
        &cache,
        account_id.as_deref(),
        analytics_token.as_deref(),
        &today_utc,
        &now_iso,
    )
    .await;

    let gateway_configured = env_string(env, "CF_AIG_TOKEN").is_some()
        || env_string(env, "AI_GATEWAY_BASE_URL").is_some();
    let gemini_usage_today = fetch_cached_gemini_usage(
        &cache,
        gemini_enabled,
        gateway_configured,
        account_id.as_deref(),
        analytics_token.as_deref(),
        &gateway_id,
        &gemini_model,
        rpd,
        &today_utc,
        &now_iso,
    )
    .await;

    DemoStatusResponse {
        mode: "hosted_demo",
        default_provider: "cloudflare_clef",
        default_model,
        model_info,
        neurons_quota,
        rate_limit: RateLimitInfo {
            window_seconds: 60,
            max_requests: 20,
        },
        gemini_status: GeminiStatus {
            enabled: gemini_enabled,
            provider: "gemini_decisions".to_owned(),
            model: gemini_model,
            tier: "free".to_owned(),
            limits: GeminiRateLimits { rpm, tpm, rpd },
            usage_today: gemini_usage_today,
        },
    }
}

async fn fetch_cached_model_info(
    cache: &Cache,
    account_id: Option<&str>,
    api_token: Option<&str>,
    default_model: &str,
    now_iso: &str,
) -> ModelInfo {
    if let Ok(Some(mut cached_resp)) = cache.get(MODEL_CACHE_KEY, true).await {
        if let Ok(info) = cached_resp.json::<ModelInfo>().await {
            return info;
        }
    }

    if let (Some(acc), Some(tok)) = (account_id, api_token) {
        if let Some(info) = query_model_search(acc, tok, default_model, now_iso).await {
            let _ = put_json_cache(cache, MODEL_CACHE_KEY, &info, MODEL_CACHE_TTL_SECS).await;
            return info;
        }
    }

    ModelInfo {
        name: default_model.to_owned(),
        description: "Cloudflare Workers AI Clef calibrated Noul decision classifier.".to_owned(),
        cached_at: now_iso.to_owned(),
    }
}

async fn fetch_cached_neurons_quota(
    cache: &Cache,
    account_id: Option<&str>,
    analytics_token: Option<&str>,
    today_utc: &str,
    now_iso: &str,
) -> Option<NeuronsQuota> {
    let (acc, tok) = (account_id?, analytics_token?);
    let cache_key = format!("https://cache.internal/v1/demo/neurons-quota/{today_utc}");

    if let Ok(Some(mut cached_resp)) = cache.get(&cache_key, true).await {
        if let Ok(quota) = cached_resp.json::<NeuronsQuota>().await {
            return Some(quota);
        }
    }

    let quota = query_daily_neurons(acc, tok, today_utc, now_iso).await?;
    let _ = put_json_cache(cache, &cache_key, &quota, NEURONS_CACHE_TTL_SECS).await;
    Some(quota)
}

#[allow(clippy::too_many_arguments)]
async fn fetch_cached_gemini_usage(
    cache: &Cache,
    enabled: bool,
    gateway_configured: bool,
    account_id: Option<&str>,
    analytics_token: Option<&str>,
    gateway_id: &str,
    gemini_model: &str,
    daily_limit: u64,
    today_utc: &str,
    now_iso: &str,
) -> Option<GeminiUsageToday> {
    if !enabled
        || !gateway_configured
        || resolve_ai_gateway_url(
            ProviderKind::GeminiDecisions,
            gemini_model,
            None,
            Some("https://gateway.ai.cloudflare.com/v1/check/gw"),
        )
        .is_none()
    {
        return None;
    }

    let (acc, tok) = (account_id?, analytics_token?);
    let cache_key = format!("https://cache.internal/v1/demo/gemini-usage/{today_utc}");

    if let Ok(Some(mut cached_resp)) = cache.get(&cache_key, true).await {
        if let Ok(usage) = cached_resp.json::<GeminiUsageToday>().await {
            return Some(usage);
        }
    }

    let usage =
        query_gemini_gateway_usage(acc, tok, gateway_id, daily_limit, today_utc, now_iso).await?;
    let _ = put_json_cache(cache, &cache_key, &usage, GEMINI_USAGE_CACHE_TTL_SECS).await;
    Some(usage)
}

async fn query_model_search(
    account_id: &str,
    api_token: &str,
    default_model: &str,
    now_iso: &str,
) -> Option<ModelInfo> {
    let url = format!(
        "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/models/search?q=clef"
    );
    let headers = Headers::new();
    headers
        .set("Authorization", &format!("Bearer {api_token}"))
        .ok()?;
    headers.set("Accept", "application/json").ok()?;

    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);
    let req = Request::new_with_init(&url, &init).ok()?;
    let mut resp = Fetch::Request(req).send().await.ok()?;
    if !(200..300).contains(&resp.status_code()) {
        return None;
    }

    let body = resp.text().await.ok()?;
    parse_model_search_response(&body, default_model, now_iso)
}

async fn post_cloudflare_graphql(analytics_token: &str, payload: &Value) -> Option<String> {
    let headers = Headers::new();
    headers
        .set("Authorization", &format!("Bearer {analytics_token}"))
        .ok()?;
    headers.set("Content-Type", "application/json").ok()?;

    let body_str = serde_json::to_string(payload).ok()?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(worker::wasm_bindgen::JsValue::from_str(&body_str)));

    let req = Request::new_with_init("https://api.cloudflare.com/client/v4/graphql", &init).ok()?;
    let mut resp = Fetch::Request(req).send().await.ok()?;
    if !(200..300).contains(&resp.status_code()) {
        return None;
    }

    resp.text().await.ok()
}

async fn query_daily_neurons(
    account_id: &str,
    analytics_token: &str,
    today_utc: &str,
    now_iso: &str,
) -> Option<NeuronsQuota> {
    let payload = serde_json::json!({
        "query": "query WorkersAIUsageByDate($accountTag: String!, $targetDate: Date!) { viewer { accounts(filter: { accountTag: $accountTag }) { aiInferenceAdaptiveGroups(limit: 100, filter: { date: $targetDate }) { sum { totalNeurons } } } } }",
        "variables": {
            "accountTag": account_id,
            "targetDate": today_utc
        }
    });

    let body = post_cloudflare_graphql(analytics_token, &payload).await?;
    parse_neurons_graphql_response(&body, now_iso)
}

async fn query_gemini_gateway_usage(
    account_id: &str,
    analytics_token: &str,
    gateway_id: &str,
    daily_limit: u64,
    today_utc: &str,
    now_iso: &str,
) -> Option<GeminiUsageToday> {
    let payload = serde_json::json!({
        "query": "query AIGatewayGeminiUsageByDate($accountTag: String!, $targetDate: Date!, $gateway: String!) { viewer { accounts(filter: { accountTag: $accountTag }) { aiGatewayRequestsAdaptiveGroups(limit: 100, filter: { date: $targetDate, gateway: $gateway, provider: \"google-ai-studio\" }) { count sum { tokensIn } } } } }",
        "variables": {
            "accountTag": account_id,
            "targetDate": today_utc,
            "gateway": gateway_id
        }
    });

    let body = post_cloudflare_graphql(analytics_token, &payload).await?;
    parse_gemini_gateway_graphql_response(&body, daily_limit, now_iso)
}

async fn put_json_cache<T: Serialize>(
    cache: &Cache,
    key_url: &str,
    value: &T,
    max_age_secs: u32,
) -> worker::Result<()> {
    let mut resp = Response::from_json(value)?;
    resp.headers_mut()
        .set("Cache-Control", &format!("public, max-age={max_age_secs}"))?;
    cache.put(key_url, resp).await
}

/// Parses Cloudflare `/ai/models/search?q=clef` JSON into [`ModelInfo`].
pub fn parse_model_search_response(
    raw_json: &str,
    default_model: &str,
    cached_at: &str,
) -> Option<ModelInfo> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    if root.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let models = root.get("result")?.as_array()?;
    let chosen = models
        .iter()
        .find(|m| {
            m.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n == default_model || n.ends_with("/clef-2"))
        })
        .or_else(|| models.first())?;

    let name = chosen
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(default_model)
        .to_owned();
    let description = chosen
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Cloudflare Workers AI Clef calibrated Noul decision classifier.")
        .to_owned();

    Some(ModelInfo {
        name,
        description,
        cached_at: cached_at.to_owned(),
    })
}

/// Parses Cloudflare GraphQL `aiInferenceAdaptiveGroups` response into [`NeuronsQuota`].
///
/// Returns `None` when `errors` are present or `aiInferenceAdaptiveGroups` is empty (`[]`)
/// so the UI handles GraphQL analytics lag gracefully.
pub fn parse_neurons_graphql_response(raw_json: &str, cached_at: &str) -> Option<NeuronsQuota> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    if root
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
    {
        return None;
    }

    let groups = root
        .get("data")?
        .get("viewer")?
        .get("accounts")?
        .as_array()?
        .first()?
        .get("aiInferenceAdaptiveGroups")?
        .as_array()?;

    if groups.is_empty() {
        return None;
    }

    let mut total_neurons: u64 = 0;
    for group in groups {
        if let Some(n) = group
            .get("sum")
            .and_then(|s| s.get("totalNeurons"))
            .and_then(Value::as_f64)
        {
            if n.is_finite() && n >= 0.0 {
                total_neurons = total_neurons.saturating_add(n.round() as u64);
            }
        }
    }

    Some(NeuronsQuota {
        daily_limit: FREE_DAILY_NEURONS_LIMIT,
        used_approx: total_neurons,
        remaining_approx: FREE_DAILY_NEURONS_LIMIT.saturating_sub(total_neurons),
        approx: true,
        cached_at: cached_at.to_owned(),
    })
}

fn json_nonneg_u64(val: Option<&Value>) -> Option<u64> {
    let v = val?;
    if let Some(u) = v.as_u64() {
        return Some(u);
    }
    v.as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f.round() as u64)
}

/// Parses Cloudflare GraphQL `aiGatewayRequestsAdaptiveGroups` response into [`GeminiUsageToday`].
///
/// Returns `None` when `errors` are present or `aiGatewayRequestsAdaptiveGroups` is empty (`[]`).
pub fn parse_gemini_gateway_graphql_response(
    raw_json: &str,
    daily_limit: u64,
    cached_at: &str,
) -> Option<GeminiUsageToday> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    if root
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
    {
        return None;
    }

    let groups = root
        .get("data")?
        .get("viewer")?
        .get("accounts")?
        .as_array()?
        .first()?
        .get("aiGatewayRequestsAdaptiveGroups")?
        .as_array()?;

    if groups.is_empty() {
        return None;
    }

    let mut used: u64 = 0;
    let mut input_tokens: u64 = 0;
    for group in groups {
        if let Some(count) = json_nonneg_u64(group.get("count")) {
            used = used.saturating_add(count);
        }
        if let Some(tokens) = json_nonneg_u64(group.get("sum").and_then(|s| s.get("tokensIn"))) {
            input_tokens = input_tokens.saturating_add(tokens);
        }
    }

    Some(GeminiUsageToday {
        daily_limit,
        requests_used_approx: used,
        requests_remaining_approx: daily_limit.saturating_sub(used),
        input_tokens_approx: input_tokens,
        approx: true,
        scope: "gateway".to_owned(),
        cached_at: cached_at.to_owned(),
    })
}

/// Formats Unix epoch milliseconds as UTC `YYYY-MM-DD`.
pub fn format_utc_date(epoch_ms: u64) -> String {
    let (year, month, day, _, _, _) = split_utc_components(epoch_ms);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Formats Unix epoch milliseconds as UTC ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_utc_iso8601(epoch_ms: u64) -> String {
    let (year, month, day, hour, minute, second) = split_utc_components(epoch_ms);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn split_utc_components(epoch_ms: u64) -> (i64, u32, u32, u32, u32, u32) {
    let total_secs = epoch_ms / 1000;
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = (total_secs % 86_400) as u32;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil-from-days algorithm relative to 1970-01-01.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    (year, m as u32, d as u32, hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_utc_date_and_iso_timestamps_accurately() {
        // 2026-12-17T18:30:05Z = 1_797_532_205 seconds
        let ms = 1_797_532_205_000;
        assert_eq!(format_utc_date(ms), "2026-12-17");
        assert_eq!(format_utc_iso8601(ms), "2026-12-17T18:30:05Z");
        assert_eq!(format_utc_iso8601(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn parses_model_search_and_prefers_clef_2() {
        let json = r#"{
            "success": true,
            "result": [
                { "name": "@cf/cloudflare/clef-flash", "description": "Fast variant" },
                { "name": "@cf/cloudflare/clef-2", "description": "Calibrated Clef-2 classifier" }
            ]
        }"#;
        let info =
            parse_model_search_response(json, "@cf/cloudflare/clef-2", "2026-12-17T18:00:00Z")
                .expect("model info");
        assert_eq!(info.name, "@cf/cloudflare/clef-2");
        assert_eq!(info.description, "Calibrated Clef-2 classifier");
    }

    #[test]
    fn parses_neurons_graphql_and_handles_empty_groups_gracefully() {
        let empty = r#"{
            "data": {
                "viewer": {
                    "accounts": [{ "aiInferenceAdaptiveGroups": [] }]
                }
            }
        }"#;
        assert_eq!(
            parse_neurons_graphql_response(empty, "2026-12-17T18:00:00Z"),
            None
        );

        let populated = r#"{
            "data": {
                "viewer": {
                    "accounts": [{
                        "aiInferenceAdaptiveGroups": [
                            { "sum": { "totalNeurons": 310.4 } },
                            { "sum": { "totalNeurons": 110.2 } }
                        ]
                    }]
                }
            }
        }"#;
        let quota = parse_neurons_graphql_response(populated, "2026-12-17T18:00:00Z")
            .expect("neurons quota");
        assert_eq!(quota.daily_limit, 10_000);
        assert_eq!(quota.used_approx, 420);
        assert_eq!(quota.remaining_approx, 9_580);
        assert!(quota.approx);
    }

    #[test]
    fn parses_gemini_gateway_graphql_and_handles_empty_errors_and_saturation() {
        let empty = r#"{
            "data": {
                "viewer": {
                    "accounts": [{ "aiGatewayRequestsAdaptiveGroups": [] }]
                }
            }
        }"#;
        assert_eq!(
            parse_gemini_gateway_graphql_response(empty, 10_000, "2026-12-17T18:00:00Z"),
            None
        );

        let with_errors = r#"{
            "errors": [{ "message": "upstream analytics timeout" }],
            "data": null
        }"#;
        assert_eq!(
            parse_gemini_gateway_graphql_response(with_errors, 10_000, "2026-12-17T18:00:00Z"),
            None
        );

        let populated = r#"{
            "data": {
                "viewer": {
                    "accounts": [{
                        "aiGatewayRequestsAdaptiveGroups": [
                            { "count": 42, "sum": { "tokensIn": 12000 } },
                            { "count": 8, "sum": { "tokensIn": 3450.6 } }
                        ]
                    }]
                }
            }
        }"#;
        let usage =
            parse_gemini_gateway_graphql_response(populated, 10_000, "2026-12-17T18:00:00Z")
                .expect("gemini gateway usage");
        assert_eq!(usage.daily_limit, 10_000);
        assert_eq!(usage.requests_used_approx, 50);
        assert_eq!(usage.requests_remaining_approx, 9_950);
        assert_eq!(usage.input_tokens_approx, 15_451);
        assert!(usage.approx);
        assert_eq!(usage.scope, "gateway");
        assert_eq!(usage.cached_at, "2026-12-17T18:00:00Z");

        let saturated =
            parse_gemini_gateway_graphql_response(populated, 40, "2026-12-17T18:00:00Z")
                .expect("saturated usage");
        assert_eq!(saturated.requests_used_approx, 50);
        assert_eq!(saturated.requests_remaining_approx, 0);
    }
}
