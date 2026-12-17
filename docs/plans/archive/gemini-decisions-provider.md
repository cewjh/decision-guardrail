# Add Gemini Decisions API (Free Tier), Live Gateway Usage Status & Header Provider Switcher

## Objective
Enable Google's Gemini Decisions API (`gemini-decision-2` on Free Tier) as a first-class hosted demo provider alongside the default Cloudflare Workers AI Clef-2 (`@cf/cloudflare/clef-2`), fix Gemini wire-adapter token and safety-refusal handling in `guardrail-core` and `guardrail-server`, surface live Gemini usage and Free Tier quota metadata in `GET /v1/demo/status` (via Cloudflare AI Gateway GraphQL `aiGatewayRequestsAdaptiveGroups` with graceful static fallback), and turn the top-right Playground model badge into a Graphite Dark provider switcher synchronized with the Developer Drawer and API Inspector.

## Non-Goals
- Do not change the default provider away from `cloudflare_clef` (`@cf/cloudflare/clef-2`).
- Do not add multimodal (image/audio/video/PDF) upload flows to the Playground UI or API in this milestone.
- Do not re-tune `config/policies.toml` thresholds or relax any calibration/CI evaluation gate thresholds.
- Do not add new Cargo or npm dependencies.
- Do not commit any plaintext API keys, Cloudflare Account IDs, UUIDs, or tokens to git.

## Environment & Locked Decisions
- **Gemini Decisions API Contract (`ai.google.dev/gemini-api/docs/decisions`, verified live 2026-12-18):**
  - Endpoint: `POST https://generativelanguage.googleapis.com/v1beta/decisions`
  - Auth header: `x-goog-api-key: <GEMINI_API_KEY>`
  - Canonical model ID: `gemini-decision-2` (full `[0, 1]` calibrated `noul` probability range; `0` output tokens).
  - Request question shape (`noul`): `{ "type": "noul", "instructions": "...", "criteria": { "true_description": "...", "false_description": "..." } }`.
  - Response token usage shape: `usage.total_input_tokens` (and `usage.total_tokens`, `usage.total_output_tokens: 0`).
  - Input safety filter block response: HTTP `400` with JSON `error.code` in `["safety", "prohibited_content", "blocklist", "image_safety", "content_blocked"]`.
- **Gemini Decision 2 Free Tier Limits (`ai.google.dev/gemini-api/docs/rate-limits`):**
  - `200 RPM` (requests/min), `50,000 TPM` (input tokens/min), `10,000 RPD` (requests/day, resets midnight Pacific Time).
  - Because Google does not expose `x-ratelimit-*` headers or an API-key quota endpoint, Free Tier limits are stored as configurable defaults in `wrangler.toml` `[vars]` (`GEMINI_FREE_RPD`, `GEMINI_FREE_RPM`, `GEMINI_FREE_TPM`, `GEMINI_MODEL`), mirroring `FREE_DAILY_NEURONS_LIMIT = 10_000`.
- **Live Usage Telemetry & Routing Strategy (Phase 0 Probe Outcome):**
  - Server-managed (non-BYOK) Gemini demo calls use Worker secret `GEMINI_API_KEY` and remain protected by IP-scoped `DEMO_RATE_LIMITER` (`20 req / 60s`).
  - Phase 0 confirmed `CF_AIG_TOKEN` is absent in env/secrets and `decision-guardrail-gw` enforces `authentication: true`, so `ProviderKind::GeminiDecisions` routes directly to `https://generativelanguage.googleapis.com/v1beta/decisions` (`resolve_ai_gateway_url` returns `None` for `GeminiDecisions`).
  - `GET /v1/demo/status` implements the `aiGatewayRequestsAdaptiveGroups` GraphQL client/parser (`gateway: "decision-guardrail-gw"`, `provider: "google-ai-studio"`, cached 180s in Worker Cache API) and cleanly returns `gemini_status.usage_today: null` while direct routing is active, so the UI displays Free Tier limits (`Free: 10K RPD · 200 RPM · 50K TPM`).
- **Security & BYOK Defense-in-Depth (`docs/INVARIANTS.md` #4, #7, #10):**
  - `X-Decision-Api-Key` always overrides server-managed `GEMINI_API_KEY`, sets `meta.byok = true`, bypasses `DEMO_RATE_LIMITER`, and sends `cf-aig-collect-log-payload: false` and `cf-aig-skip-cache: true` when using AI Gateway.
  - Server-managed `GEMINI_API_KEY` calls set `meta.byok = false`, enforce `DEMO_RATE_LIMITER`, reject custom `base_url` overrides (SSRF guard so server secrets are never forwarded to caller URLs), and scrub `GEMINI_API_KEY` from every upstream error string.
  - Worker secret `GEMINI_API_KEY` is provisioned solely via Cloudflare Worker secrets; never printed, logged, or committed to the repository.
- **UI/UX Contract (`web/AGENTS.md`):**
  - Graphite Dark palette (`#09090B` / `#111114` / `#18181B` / `#27272A`, `#F4F4F5`, `#A1A1AA`), `IBM Plex Sans` + `JetBrains Mono`, Phosphor `weight="regular"` icons, zero emojis, zero gradients, visible `2px` focus rings, zero horizontal overflow at `1440px` and `375px`.
  - Switching the header provider `<select>` synchronizes with Developer Drawer (`BYOK & Provider`) and API Inspector cURL preview, and never auto-fires `POST /v1/evaluate`.

## Ruled Out
- Querying Google Cloud Monitoring API (requires GCP OAuth/Service Account IAM setup incompatible with lightweight AI Studio API-key Free Tier usage).
- Adding a Cloudflare KV or D1 write counter on every evaluation just to count Gemini requests (adds storage bindings and latency).
- Auto-running `/v1/evaluate` when changing the header provider dropdown.

## Strict File Scope
- **WP-1 (`core-dev` — Wire Adapter & Safety Refusal Alignment):**
  - `crates/guardrail-core/src/providers/gemini.rs`
  - `crates/guardrail-core/src/types.rs`
  - `crates/guardrail-core/src/engine.rs`
  - `crates/guardrail-server/src/app.rs`
- **WP-2 (`worker-dev` — Hosted Gemini Free Tier Routing & Live Status Analytics):**
  - `crates/guardrail-worker/src/lib.rs`
  - `crates/guardrail-worker/src/gateway.rs`
  - `crates/guardrail-worker/src/demo_status.rs`
  - `wrangler.toml`
  - `.env.example`
- **WP-3 (`web-dev` — Header Provider Switcher & Dynamic Status Strip):**
  - `web/src/types.ts`
  - `web/src/App.tsx`
  - `web/src/components/HeaderBar.tsx`
  - `web/src/components/DemoStatusStrip.tsx`
  - `web/src/components/DeveloperDrawer.tsx`
  - `web/src/lib/demoStatus.ts`
  - `web/src/lib/demoStatus.test.ts`
  - `web/e2e/playground.spec.ts`
- **WP-4 (`release-ship` — Secrets, Deploy, Live E2E & Archive):**
  - Cloudflare Worker secret (`GEMINI_API_KEY`)
  - `docs/plans/archive/gemini-decisions-provider.md` (moved from `active/`)
  - `docs/NOW.md`

## Exact Contracts & Schemas

### 1. Core Gemini Wire & Safety Refusal Contract (`guardrail-core`)
- `ProviderKind::GeminiDecisions.default_model()` returns `"gemini-decision-2"`.
- `gemini::normalize_model(model: &str) -> &str` strips a leading `"models/"` prefix if supplied so outbound requests send `"model": "gemini-decision-2"` while remaining compatible with callers passing `"models/gemini-decision-2"`. Applied consistently in both `gemini::build_http_request` and `PreparedQuestions::build_request_body`.
- `gemini::parse_http_response` extracts `input_tokens` in order:
  1. `usage.total_input_tokens`
  2. `usage.total_tokens`
  3. `usage.input_tokens`
  4. `usageMetadata.promptTokenCount`
- `gemini::try_parse_safety_refusal(status: u16, raw_json: &str, requested_policies: &[String]) -> Option<ProviderRawOutput>`:
  - Matches `status == 400` and JSON `error.code` (string, case-insensitive) in `["safety", "prohibited_content", "blocklist", "image_safety", "content_blocked"]`.
  - Returns `Some(ProviderRawOutput)` with every policy in `requested_policies` mapped to `PolicyRawOutcome::Refused` and `input_tokens: None`.
  - Called in both `guardrail-worker/src/gateway.rs` (`execute_prepared_http`) and `guardrail-server/src/app.rs` (`send_chunk_request`) before returning a generic non-2xx upstream error.

### 2. Worker Server-Managed Gemini & `/v1/demo/status` Contract (`guardrail-worker`)
- `handle_evaluate` in `crates/guardrail-worker/src/lib.rs`:
  - Reads optional `server_gemini_key = env_string(&ctx.env, "GEMINI_API_KEY").and_then(ApiKey::new)`.
  - Allows `provider == ProviderKind::GeminiDecisions` without `X-Decision-Api-Key` when `server_gemini_key.is_some()`.
  - Keeps `400` rejection when `provider` is `OpenaiDecisions`, `SystemOne`, or (`GeminiDecisions` with neither BYOK nor `GEMINI_API_KEY`).
  - Keeps `400` rejection for `payload.base_url` whenever `!is_byok` (never forwards server `GEMINI_API_KEY` to caller URLs).
  - Passes `effective_key` and explicit `is_byok: bool` into `GatewayParams` so `meta.byok` reflects caller-supplied keys only.
- `resolve_model` in `crates/guardrail-worker/src/lib.rs`:
  - For `ProviderKind::GeminiDecisions`, checks `env_string(env, "GEMINI_MODEL")` before falling back to `provider.default_model()`.
- `GET /v1/demo/status` response extension in `crates/guardrail-worker/src/demo_status.rs` (strictly additive, backward-compatible):
  - Includes `gemini_status` (`enabled`, `provider`, `model`, `tier`, `limits: { rpm, tpm, rpd }`, `usage_today: Option<GeminiUsageToday>`).
  - `parse_gemini_gateway_graphql_response` parses `aiGatewayRequestsAdaptiveGroups` (`count`, `sum.tokensIn`) and saturates remaining count at `daily_limit`.

### 3. Playground Header Switcher & Status Strip Contract (`web/`)
- `HeaderBar` receives `selectedProvider: ProviderKind | ''` and `onProviderChange: (next: ProviderKind | '') => void`, passing them to `DemoStatusStrip`.
- When `demoStatus.gemini_status?.enabled` is `true`, `DemoStatusStrip` renders `<select data-testid="header-provider-select" aria-label="Decisions API provider">` with `@cf/cloudflare/clef-2` (default) and `gemini-decision-2`, plus a transient option when another BYOK provider is chosen in Developer Drawer.
- Right-hand usage segment displays CF Neurons (`cloudflare_clef`), Gemini RPD/Free Tier limits (`gemini_decisions`), or `BYOK` (custom provider), followed by the rate limit (`20 req/60s`).

## Atomic Commit Checklist & Proof Commands
- [x] **Commit 1 (`02b0e18`) — `fix(core): align Gemini Decisions usage parsing, model ID, and safety refusals`**
  - Proof: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown` (`74` Rust tests pass)
- [x] **Commit 2 (`0024ca5`) — `feat(worker): add server-managed Gemini Free Tier provider and status analytics`**
  - Proof: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown` (`75` Rust tests pass)
- [x] **Commit 3 (`a0342b6`) — `feat(web): add top-right provider switcher and dynamic Gemini status strip`**
  - Proof: `pnpm --dir web typecheck && pnpm --dir web test && pnpm --dir web build` (`18` Vitest tests pass) and local Playwright E2E `BASE_URL=http://127.0.0.1:8787 pnpm --dir web test:e2e` (`2` passed)
- [x] **Commit 4 — `docs(plans): archive gemini-decisions-provider plan and update NOW.md`**
  - Proof: Worker secret `GEMINI_API_KEY` provisioned, full Rust + Wasm + offline eval + web verify green, repo hygiene check green, Final Release Audit `PASS`, pushed to `origin main`, deployed via `wrangler deploy`, and verified live via `LIVE_E2E=1` Playwright + `browser` subagent.
