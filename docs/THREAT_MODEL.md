# Threat Model — Decision Guardrail

## 1. Protected Assets, Storage Boundaries & Trust Model

1. **Server-Side Provider Credentials (`DECISION_API_KEY`, `LANGFUSE_SECRET_KEY`, `CF_ANALYTICS_TOKEN`):** Configured via environment variables or Cloudflare Worker secrets; never exposed in HTTP responses, client JS bundles, or public git history.
2. **Caller BYOK Credentials (`X-Decision-Api-Key`):** Transient per-request header supplied by playground visitors or API integrators; lives strictly in request memory (`ApiKey(SecretString)` / `Zeroizing<String>`).
3. **Policy Integrity & Verdict Determinism:** Ensuring upstream errors, partial refusals, or malformed responses never silently degrade into `ALLOW`.

### Secret Storage & Sync Matrix

| Layer | Keys Stored | Sync / Hygiene Rule |
| --- | --- | --- |
| **Local dev (`.env`, `.dev.vars`)** | `DECISION_API_KEY`, `LANGFUSE_*`, `CF_ACCOUNT_ID`, `CF_ANALYTICS_TOKEN` | Gitignored (`.gitignore`); only `.env.example` contains blank placeholders. |
| **GitHub Actions Secrets (CI/CD)** | `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `CF_ANALYTICS_TOKEN`, `LANGFUSE_*` (optional `DECISION_API_KEY`) | Used by `deploy.yml` (`deploy-cloudflare`) and manual `live-evals`; never printed in workflow logs. |
| **Cloudflare Worker Secrets (Live Edge)** | `CF_ACCOUNT_ID`, `CF_ANALYTICS_TOKEN`, `LANGFUSE_HOST`, `LANGFUSE_SECRET_KEY` | `CF_ANALYTICS_TOKEN` is synced from GitHub Secrets on `main` CD via `wrangler secret put`. |
| **Caller BYOK (`X-Decision-Api-Key`)** | Caller-supplied `Gemini`, `OpenAI`, or `System One` API key | Never persisted to disk, KV, Worker cache, AI Gateway logs, or Langfuse telemetry. |

## 2. In-Scope Threats & Enforced Mitigations

| Threat | Mitigation & Code Reference | Verification |
| --- | --- | --- |
| **Server Credential Exfiltration via `base_url` SSRF** | Unauthenticated callers without `X-Decision-Api-Key` are rejected (`400 Bad Request`) if `base_url` is supplied (`crates/guardrail-server/src/app.rs`, `crates/guardrail-worker/src/lib.rs`). | `base_url_override_without_byok_returns_400_and_never_contacts_url` |
| **Hosted Worker SSRF to Internal/Metadata Hosts** | `validate_worker_base_url` enforces `https://` only, rejects embedded userinfo, `localhost`/`.local`/`.internal`, and all loopback/private/link-local/CGNAT/ULA/IPv4-mapped IP literals (`crates/guardrail-worker/src/gateway.rs`). | `validates_hosted_worker_base_url_and_blocks_ssrf_targets` (32 targets) |
| **BYOK Key Leakage in Logs, Errors, Gateway Cache, or UI** | `SetSensitiveRequestHeadersLayer` runs outermost before `TraceLayer`; `PreparedHttpRequest` redacts auth headers in `Debug`; `err.without_url()` + `scrub_secret` strip keys/query tokens; AI Gateway requests set `cf-aig-collect-log-payload: false` and `cf-aig-skip-cache: true`; Playground API Inspector emits `<YOUR_API_KEY>`. | `prepared_http_request_debug_redacts_sensitive_headers`, `upstream_error_fails_closed_and_never_echoes_byok_key`, `web/e2e/playground.spec.ts` |
| **Silent Fail-Open on Upstream Refusal or Timeout** | OpenAI per-predicate `type: "refusal"` maps to `PolicyStatus::Refused` (`on_refusal`); missing/NaN/out-of-range scores, timeouts, and 5xx map to `PolicyStatus::Error` (`on_error`), where `FailureAction` excludes `Allow` (`crates/guardrail-core/src/config.rs`, `engine.rs`). | `refusal_variant_never_coerces_to_zero`, `non_finite_or_out_of_range_scores_fail_closed_to_error`, `provider_failure_is_fail_closed` |
| **Abuse of Hosted Free-Tier Demo Quota** | `DEMO_RATE_LIMITER` enforces 20 req/60s per client IP for default demo traffic (`crates/guardrail-worker/src/lib.rs`) alongside AI Gateway sliding-window limits. | Live Worker binding (`wrangler.toml`) |
| **Invalid Hot-Reload Breaking Active Policy Engine** | `PolicyStore` validates TOML (`#[serde(deny_unknown_fields)]`, `escalate_min < block_min`, `temperature > 0.0`) before atomically swapping `ArcSwap`, preserving last-known-good state on failure (`crates/guardrail-server/src/config_reload.rs`). | `disk_reload_rejects_invalid_and_preserves_last_known_good` |

## 3. Explicitly Out-of-Scope Threats (v1)

- **White-Box Adversarial Evasion Against Upstream Models:** Calibrated single-pass Decisions models can be fooled by novel adversarial paraphrases or adaptive attacks targeting model weights; mitigate with domain-specific calibration and optional `EscalationHandler` routing to heavier reviewers.
- **Per-PoP Demo Rate-Limit Bypass Across Global Edge Regions:** Cloudflare's Free-plan `RateLimiter` binding enforces approximate per-PoP limits; strict global cross-PoP accounting requires Durable Objects (Workers Paid plan).
- **Network-Level DDoS or Volumetric Abuse on Self-Hosted Binary:** `guardrail-server` expects a reverse proxy or WAF (Cloudflare, Envoy, Nginx) for TLS termination and IP rate limiting in self-hosted deployments.
