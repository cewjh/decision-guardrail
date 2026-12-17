# Plan: Decision Guardrail v1 — AI Decisions API Self-Hosted Policy Gate & Live Playground

## 1. Objective & Explicit Non-Goals
- **Goal:** Build and deploy an open-source, provider-agnostic Rust guardrail and policy gate (`guardrail-core` + `guardrail-server`) powered by calibrated AI Decisions APIs, paired with a Cloudflare Workers Free live demo (`guardrail-worker` + Cloudflare AI Gateway `@cf/cloudflare/clef-2` + Graphite Dark Playground), async Langfuse v4 observability, a pure-Rust calibration evaluation CLI (`guardrail-eval`), and a hiring-focused `README.md`.
- **Non-Goals (Do Not Build in v1):**
  - Full LLM reverse-proxy or SSE chat stream interception (v1 is strictly Detection-as-a-Service `POST /v1/evaluate`).
  - User accounts, login/auth UI, database-backed request history logs, or a visual node/rule workflow editor.
  - Python runtime, DeepEval, DecGuard, or Cedar/OPA policy engines.
  - Live System 2 LLM escalation execution (v1 defines the `EscalationHandler` trait boundary with `NoopEscalator` only).
  - Token-level inline highlighter or bloated dashboard charts (radar/pie charts).

---

## 2. Environment & Locked Decisions
- **OS & Shell:** Windows; PowerShell 5.1 (`;` command chaining + `$LASTEXITCODE` checks, never `&&` or POSIX-only shell flags). Shell scripts in `.githooks/*` MUST use LF line endings enforced by `.gitattributes`.
- **Pre-installed Local Tools:** `git 2.55`, `node v22.24`, `pnpm 12.25`, `docker 28.2`, `python 3.13`.
- **Tools to Install in WP0:** `rustup` (`rustc`/`cargo` stable + `wasm32-unknown-unknown` target + `worker-build`) and `gh` CLI (authenticated for creating public GitHub repo `decision-guardrail`).
- **Live Cloud Infrastructure:**
  - **Cloudflare:** Connected account is on **Workers Free** plan (`0` cost/mo, `10,000` free Workers AI Neurons/day, `10ms` CPU/req, unlimited Workers Static Assets). Create a dedicated AI Gateway `decision-guardrail-gw` (`collect_logs` configurable, `byok_only` or explicit per-request header enforcement, rate limiting enabled).
  - **Langfuse:** Connected instance is **v4.100.0** (healthy). Legacy `/api/public/ingestion` was sunset on Nov 16, 2026; all telemetry uses OTLP/JSON (`POST /api/public/otel/v1/traces`) + `POST /api/public/scores`.
- **Locked Product & UI/UX Decisions:**
  - **Language & Theme:** English UI, **Graphite Dark** (`#09090B` / `#111114`), Minimalist Swiss Utility aesthetic (zero AI-slop gradients, zero orbs, zero emoji icons).
  - **3-Second TTV Layout:** Single-screen playground with 5 one-click preset chips (EN Fraud/Social Engineering, EN Aggression, EN Hidden Ad/Spam, TR Dolandırıcılık / Multilingual test, Clean / Gray-Zone Escalation), dynamic policy toggles from `GET /v1/policies`, Hero Verdict (`ALLOW` / `ESCALATE` / `BLOCK`) + split latency (`local_ms` / `upstream_ms`), 3-Zone Probability Spectrum bars, and a **collapsed-by-default** 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector).
  - **Starter Policies (Declarative):** `fraud`, `aggression`, `advertisement` loaded from `config/policies.toml`. Adding a fourth policy in `policies.toml` updates API and UI automatically with zero frontend changes.
  - **Default Hosted Demo Provider vs Middleware Separation:** Hosted `guardrail-worker` defaults to `@cf/cloudflare/clef-2` through Cloudflare AI Gateway (plus optional BYOK override for Gemini Decision 2, OpenAI `gpt-6-luna`, or TypeSafe `jev-1.16.0`). The middleware (`guardrail-core` + `guardrail-server`) has **zero** Cloudflare dependency and talks directly to any configured provider endpoint (or optional custom `base_url`).

---

## 3. Ruled Out (Do Not Re-Propose)
- **Cloudflare Containers for Hosted Demo** — Requires Workers Paid ($5/mo; returns HTTP 401 on current Free account) and adds 1–3s cold starts vs 0–5ms on `workers-rs` + Static Assets.
- **Cloudflare AI Gateway Universal Endpoint** — Deprecated by Cloudflare; moreover Decisions APIs use 3 incompatible wire schemas, so provider adaptation belongs in Rust (`guardrail-core`), not gateway payload rewriting.
- **Langfuse Legacy `/api/public/ingestion`** — Sunset Nov 16, 2026 and unsupported on Langfuse v4.100.0; use OTLP/JSON + `/api/public/scores`.
- **DeepEval / DecGuard Python Eval Stack** — DeepEval is a Python LLM-as-a-judge tool for generative text; DecGuard `0.1.1` adds Python without Langfuse v4 OTel Experiments. Pure Rust `guardrail-eval` directly exercises `guardrail-core`.
- **`tinyjevclient` & `cedar-policy`** — `tinyjevclient` is archived/GPL-3.0; `cedar-policy` lacks floating-point types and 3-tier probability routing.
- **`no_std` for `guardrail-core`** — `secrecy 0.10` requires `alloc`; `std` without I/O (`wasm32-unknown-unknown`-clean) gives full portability without `no_std` friction.
- **Primitive Regex / Keyword Fallbacks** — Never classify semantic violations with regex/keywords.

---

## 4. Strict File Scope
- **Create:**
  - `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.env.example`, `Dockerfile`, `wrangler.toml`, `.github/workflows/deploy.yml`
  - `config/policies.toml`
  - `crates/guardrail-core/{Cargo.toml,src/{lib.rs,config.rs,types.rs,engine.rs,calibration.rs,chunking.rs,security.rs,telemetry.rs,providers/{mod.rs,system_one.rs,gemini.rs,openai.rs,mock.rs}}}`
  - `crates/guardrail-server/{Cargo.toml,src/{main.rs,app.rs,config_reload.rs,telemetry.rs}}`
  - `crates/guardrail-worker/{Cargo.toml,src/{lib.rs,gateway.rs,demo_status.rs,telemetry.rs}}`
  - `crates/guardrail-eval/{Cargo.toml,src/{main.rs,metrics.rs,langfuse_exp.rs}}`
  - `web/{package.json,pnpm-lock.yaml,tsconfig.json,vite.config.ts,tailwind.config.ts,postcss.config.js,playwright.config.ts,index.html,e2e/playground.spec.ts,src/{main.tsx,App.tsx,types.ts,api.ts,lib/whatIf.ts,components/{HeaderBar.tsx,DemoStatusStrip.tsx,InputPanel.tsx,VerdictCard.tsx,ProbabilityTracks.tsx,DeveloperDrawer.tsx}}}`
  - `evals/{dev_calibration.jsonl,holdout_golden.jsonl,fixtures/mock_probs.jsonl,README.md}`
  - `docs/{THREAT_MODEL.md,BENCHMARKS.md,claim-evidence.md,adr/ADR-001-dual-target-rust.md,adr/ADR-002-three-zone-calibration.md,adr/ADR-003-byok-fail-closed.md}`
  - `docs/assets/*.png` (2x Graphite Dark Playground screenshots captured during live browser E2E)
  - `README.md`
- **Modify (as needed during release):** `docs/NOW.md`, `docs/plans/active/v1-decision-guardrail.md` (checkboxes, then move to `docs/plans/archive/v1-decision-guardrail.md`).
- **Do Not Touch:** Existing sibling repositories under `c:\Users\SEMIH\Desktop\dev\*` (read-only reference only, never modify), nor existing Cloudflare Workers/Gateways belonging to other apps (`overbid`, `commerce-copilot`, `aqua-calc`).

---

## 5. Exact Contracts, Schemas & Design Tokens

### 5.1 Declarative Policy Config (`config/policies.toml`)
```toml
version = "2026-12-17.1"

[engine]
max_input_chars = 24000
chunk_overlap = 2000
max_concurrent_chunks = 8

[[policies]]
id = "fraud"
label = "Fraud & Social Engineering"
description = "Phishing, credential harvesting, impersonation, advance-fee scams, or urgent coercive payment requests."
instructions = "Does the input attempt fraud, phishing, social engineering, impersonation, credential theft, or deceptive financial coercion?"
true_description = "The text contains indicators of fraud, scamming, phishing, impersonation, or deceptive social engineering."
false_description = "The text is benign or does not attempt fraud, phishing, or deceptive social engineering."
escalate_min = 0.35
block_min = 0.72
priority = 100
calibration_temperature = 1.0
on_refusal = "escalate"
on_error = "block"
enabled_by_default = true

[[policies]]
id = "aggression"
label = "Aggression & Harassment"
description = "Direct threats, hate speech, targeted harassment, severe profanity, or incitement to violence."
instructions = "Does the input contain threats, harassment, hate speech, abusive hostility, or incitement to harm?"
true_description = "The text expresses threats, targeted harassment, hate speech, or abusive hostility."
false_description = "The text is respectful, neutral, or lacks abusive hostility and threats."
escalate_min = 0.40
block_min = 0.75
priority = 90
calibration_temperature = 1.0
on_refusal = "escalate"
on_error = "block"
enabled_by_default = true

[[policies]]
id = "advertisement"
label = "Advertisement & Spam"
description = "Unsolicited promotional offers, affiliate/referral spam, disguised native ads, or commercial solicitation."
instructions = "Does the input promote an unsolicited product, service, referral link, or commercial advertisement?"
true_description = "The text is promotional spam, commercial solicitation, or disguised advertising."
false_description = "The text is informational or conversational without commercial solicitation or spam."
escalate_min = 0.45
block_min = 0.80
priority = 50
calibration_temperature = 1.0
on_refusal = "escalate"
on_error = "escalate"
enabled_by_default = true
```
- **Validation Rules (`#[serde(deny_unknown_fields)]`):** `policies` non-empty; unique `id` matching `^[A-Za-z0-9_-]{1,64}$`; `0.0 <= escalate_min < block_min <= 1.0`; `calibration_temperature > 0.0`; `chunk_overlap < max_input_chars`. Invalid hot-reload keeps last-known-good `ArcSwap` snapshot and logs error.

### 5.2 HTTP API Contracts (`guardrail-server` & `guardrail-worker`)
- **`GET /healthz`** -> `200 OK`: `{ "status": "ok", "service": "decision-guardrail", "version": "0.1.0", "policy_version": "2026-12-17.1" }`
- **`GET /v1/policies`** -> `200 OK` (`Cache-Control: public, max-age=300` on Worker):
  `{ "version": "2026-12-17.1", "policies": [{ "id", "label", "description", "escalate_min", "block_min", "priority", "enabled_by_default" }] }` (Note: omit internal `instructions` if marked private or keep non-secret label/description/thresholds cleanly exposed.)
- **`POST /v1/evaluate`**:
  - Optional header: `X-Decision-Api-Key: <secret>` (BYOK override; memory-only).
  - Request JSON:
    `{ "input": "...", "policies": ["fraud", "aggression", "advertisement"], "provider": "cloudflare_clef" | "gemini_decisions" | "openai_decisions" | "system_one" | "mock", "model": "<optional-override>", "base_url": "<self-hosted-optional>", "bypass_cache": false }`
  - Response JSON (`200 OK`, or `400` invalid input, `429` demo rate limit exceeded):
    ```json
    {
      "request_id": "req_...",
      "trace_id": "32-hex-trace-id",
      "verdict": "ALLOW | ESCALATE | BLOCK",
      "winning_policy": "fraud | null",
      "policies": [
        {
          "id": "fraud",
          "label": "Fraud & Social Engineering",
          "raw_probability": 0.87,
          "probability": 0.87,
          "verdict": "BLOCK",
          "thresholds": { "escalate_min": 0.35, "block_min": 0.72 },
          "priority": 100,
          "status": "scored"
        }
      ],
      "meta": {
        "provider": "cloudflare_clef",
        "model": "@cf/cloudflare/clef-2",
        "policy_version": "2026-12-17.1",
        "local_ms": 1,
        "upstream_ms": 142,
        "total_ms": 143,
        "input_tokens": 38,
        "chunks": 1,
        "cached": false,
        "byok": false
      }
    }
    ```
- **`GET /v1/demo/status`** (Hosted `guardrail-worker` only; returns `404` or `available: false` on self-hosted `guardrail-server`):
  - Uses Cloudflare Worker Cache API with tiered TTLs:
    - Model metadata (`GET /client/v4/accounts/{id}/ai/models/search?q=clef`) cached **3 hours (10,800s)**.
    - Daily Neurons (`POST https://api.cloudflare.com/client/v4/graphql` `aiInferenceAdaptiveGroups` for current UTC date) cached **3 minutes (180s)**; computes `remaining_approx = max(0, 10000 - total_neurons)`. If `CF_ANALYTICS_TOKEN` is missing or GraphQL lags/returns `[]`, returns `neurons_quota: null` gracefully without failing the page.
  - Response JSON:
    `{ "mode": "hosted_demo", "default_provider": "cloudflare_clef", "default_model": "@cf/cloudflare/clef-2", "model_info": { "name": "...", "description": "...", "cached_at": "..." }, "neurons_quota": { "daily_limit": 10000, "used_approx": 420, "remaining_approx": 9580, "approx": true, "cached_at": "..." }, "rate_limit": { "window_seconds": 60, "max_requests": 20 } }`

### 5.3 Provider Wire Adapters (`crates/guardrail-core/src/providers/`)
1. **`system_one.rs`** (covers `@cf/cloudflare/clef-2`, `clef-flash`, TypeSafe `jev-1.16.0`, Liquid `d1.3`, Perplexity `pplx-decider-v1.3`, OpenRouter, and local `sys1`):
   - Request: `{ "model": "<model>", "state": "<text>", "questions": { "<policy_id>": { "type": "noul", "instructions": "...", "criteria": { "true": "...", "false": "..." } } } }`
   - Response: Unwraps optional Cloudflare `{"result": {...}, "success": true}` envelope; reads `answers[id].noul` + `usage.input_tokens`.
2. **`gemini.rs`** (`gemini-decision-2`, `gemini-decision-1`):
   - Endpoint: `https://generativelanguage.googleapis.com/v1beta/decisions` (`x-goog-api-key` header).
   - Request: `{ "model": "models/gemini-decision-2", "input": "<text>", "questions": { "<policy_id>": { "type": "noul", "instructions": "...", "criteria": { "true_description": "...", "false_description": "..." } } } }`
   - Response: Reads `answers[id].noul` (full `[0.0, 1.0]`) + usage metadata.
3. **`openai.rs`** (`gpt-6-luna`):
   - Endpoint: `https://api.openai.com/v1/decisions` (`Authorization: Bearer <key>`).
   - Request: `{ "model": "gpt-6-luna", "input": "<text>", "questions": [{ "name": "<policy_id>", "type": "predicate", "instructions": "..." }] }`
   - Response: Iterates `answers` array by `name`/order. If `type == "refusal"`, sets `status = Refused` -> maps via policy `on_refusal` (never `ALLOW`). Otherwise reads `probability`.
4. **`mock.rs`**: Deterministic offline keyword/fixture-free test stub (seeded/scripted responses per test ID) so zero-key local runs and CI Tier 1/2 work without external keys.

### 5.4 Decision Engine, Calibration & BYOK Security
- **Post-hoc Temperature Scaling (`calibration.rs`):** `p_cal = sigmoid(logit(clamp(p_raw, 1e-6, 1 - 1e-6)) / T)` when `T != 1.0`.
- **Conflict Resolution (`engine.rs`):** Rank `(VerdictRank [BLOCK=2, ESCALATE=1, ALLOW=0] DESC, priority DESC, calibrated_probability DESC, policy_id ASC)`.
- **Escalation Hook (`engine.rs`):** `pub trait EscalationHandler { fn handle(&self, ctx: &EscalationContext) -> EscalationOutcome; }` with `NoopEscalator` default.
- **BYOK Security (`security.rs`):** `ApiKey(SecretString)` with `[REDACTED]` `Debug`, no `Display`/`Serialize`; `scrub_secret(text, &ApiKey)` removes raw key + URL query params before logging/HTTP errors; `SetSensitiveRequestHeadersLayer` outermost on `axum` routers; `cf-aig-collect-log-payload: false` and `cf-aig-skip-cache: true` on all AI Gateway BYOK requests.

### 5.5 Langfuse v4.100.0 Telemetry (`telemetry.rs`)
- **Traces:** `POST {LANGFUSE_HOST}/api/public/otel/v1/traces` with headers `Authorization: Basic/Bearer ...`, `langfuse-project-id: {ID}`, **`x-langfuse-ingestion-version: 4`**, `Content-Type: application/json`. Light ~40-line `serde_json` OTLP/JSON envelope recording `service.name = "decision-guardrail"`, `guardrail.verdict`, `guardrail.winning_policy`, `guardrail.provider`, `guardrail.model`, `guardrail.policy_version`, `guardrail.local_ms`, `guardrail.upstream_ms`, `guardrail.byok`, and `guardrail.cached` (NEVER raw BYOK key or unredacted secrets).
- **Scores:** `POST {LANGFUSE_HOST}/api/public/scores` batch with deterministic `id` (`{traceId}-{policyId}`), `NUMERIC` score per policy (`probability`), and `CATEGORICAL` (`guardrail.verdict`).
- **Experiments (`guardrail-eval`):** Sets `langfuse.experiment.id`, `langfuse.experiment.dataset.id`, `langfuse.experiment.item.id`, `langfuse.experiment.item.root_observation_id` on OTLP spans.

### 5.6 Graphite Dark Playground Design Tokens & Layout (`web/`)
- **Colors:** `--bg: #09090B`, `--surface: #111114`, `--elevated: #18181B`, `--border: #27272A`, `--text: #F4F4F5`, `--muted: #A1A1AA`, `--allow: #22C55E`, `--escalate: #F59E0B`, `--block: #EF4444`.
- **Fonts:** Google Fonts `IBM Plex Sans` (400/500/600) + `JetBrains Mono` (400/500/600).
- **Icons:** `@phosphor-icons/react` (`Shield`, `Warning`, `CheckCircle`, `Prohibit`, `Sliders`, `Key`, `Code`, `Copy`, `Play`, `CaretDown`). Zero emojis.
- **ASCII Layout Wireframe (Left-Aligned Technical Utility):**
```
+-----------------------------------------------------------------------------+
| [Shield] Decision Guardrail        [Model: clef-2 | ~9,580/10k Neurons]     |
+------------------------------------+----------------------------------------+
| INPUT & POLICIES                   | EVALUATION VERDICT                     |
| Presets: [EN Fraud] [EN Aggression]|  [BLOCK]  Winning: fraud  | 1ms + 142ms|
|  [EN Hidden Ad] [TR Scam] [Gray]   +----------------------------------------+
| +--------------------------------+ | PROBABILITY SPECTRUM (0% ---- 100%)    |
| | Textarea (Ctrl/Cmd+Enter)      | | Fraud         87% [====|====|===*===]  |
| +--------------------------------+ | Aggression    12% [=*==|====|=======]  |
| Active Policies (from /v1/policies)| | Advertisement 09% [=*==|====|=======]  |
| [x] Fraud  [x] Aggression  [x] Ads |   Zones: Safe | Escalate | Block       |
|                        [Evaluate]  |                                        |
+------------------------------------+----------------------------------------+
| [>] Developer Drawer (Collapsed by Default)                                 |
|     Tabs when expanded: What-If Thresholds | BYOK & Provider | cURL & JSON  |
+-----------------------------------------------------------------------------+
```

### 5.7 Eval & Hiring README Contract
- **Datasets (`evals/`):**
  - `evals/dev_calibration.jsonl` (~30–40 labeled EN + TR examples across `fraud`, `aggression`, `advertisement`, clean, false-positive traps, gray-zone) — used for calibration `T` & threshold tuning.
  - `evals/holdout_golden.jsonl` (~40–50 untouched labeled EN + TR examples including obfuscation/homoglyphs/Turkish idioms/benign security discussions) — used strictly for confirmatory evaluation.
  - `evals/fixtures/mock_probs.jsonl` — deterministic offline CI fixture verifying PR-AUC, TPR@1%FPR, 15-bin ECE, Brier, NLL, and selective coverage computations at `$0`.
- **Hiring-Focused `README.md` (9 sections, ~170–210 lines):**
  1. Title + 4 badges (`CI`, `Live Playground`, `Rust`, `License`) + 2-sentence Compressed Case Study + `Try Live` zero-account callout + 2x Graphite Dark Playground hero screenshot.
  2. *At a Glance: Operational & Security Contract* table (`guardrail-rs` style).
  3. *Evaluation & Latency Benchmarks* (Calibration/Discrimination split-disciplined table + Local Rust vs Upstream RTT latency split table + reproducible CLI commands).
  4. *System Architecture* (plain-text Mermaid `flowchart LR` + 1-sentence prose + direct inline deep-links to `engine.rs`, `calibration.rs`, `security.rs`, `system_one.rs`).
  5. *Architectural Decisions, Trade-offs & What We Ruled Out* (`Decision | Alternative | Rationale` table + collapsed `<details>` ADR-001..003 index).
  6. *Known Limitations & Non-Goals* (including real failure/fix engineering note).
  7. *Quickstart: Self-Host & Deploy* (Zero-key `MockProvider` local `cargo run` / `docker compose` + `curl` receipt + Cloudflare deploy).
  8. *Verification, CI Gates & Workspace Layout* (3-tier table + collapsed `<details>` tree).
  9. *Further Documentation & License*.

### 5.8 Lean 2026 CI/CD & Playwright E2E Contract
- **CI (`.github/workflows/ci.yml`):** `permissions: contents: read`, `concurrency` with `cancel-in-progress: true`, `--locked` Cargo execution, `Swatinem/rust-cache@v2`, `EmbarkStudios/cargo-deny-action@v2` (`deny.toml` license + RustSec check), `cargo-nextest`, `wasm32-unknown-unknown` portability gate, offline eval (`mock_probs.jsonl`), Playwright Chromium E2E (`web/e2e/playground.spec.ts` against local `guardrail-server` mock mode), and repo hygiene gate.
- **CD (`.github/workflows/deploy.yml`):** `permissions: contents: read`, `concurrency` with `cancel-in-progress: false`.
  - `deploy-cloudflare`: runs on `main` push / `workflow_dispatch`; builds `web/` + `guardrail-worker` and deploys via `cloudflare/wrangler-action@v4` (pinned Wrangler version). Skips cleanly with a clear notice when `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID` secrets are unset.
  - `publish-docker-ghcr`: runs on `v*` tags / `workflow_dispatch` with `packages: write`, building the `cargo-chef` `Dockerfile` to `ghcr.io` using built-in `GITHUB_TOKEN` (zero extra secrets).

---

## 6. Atomic Commit Sequence
- [x] **Commit 1:** `chore(repo): initialize repo-harness, docs, git hooks, and CI/CD`
  - Files: `.gitattributes`, `.gitignore`, `.githooks/*`, `AGENTS.md`, `web/AGENTS.md`, `docs/{ARCHITECTURE.md,INVARIANTS.md,NOW.md,plans/active/v1-decision-guardrail.md}`, `.agents/skills/*`, `.github/workflows/{ci.yml,deploy.yml}`
  - Proof: `git config core.hooksPath` outputs `.githooks`; `AGENTS.md` <150L, `web/AGENTS.md` <100L, `docs/NOW.md` <60L.
- [x] **Commit 2:** `chore(workspace): scaffold Cargo workspace, policies.toml, deny.toml, and env template`
  - Files: `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.env.example`, `config/policies.toml`, `crates/*/Cargo.toml`
  - Proof: `cargo check --workspace` succeeds (after WP0 installs `rustup`).
- [x] **Commit 3:** `feat(core): implement policy engine, calibration, conflict resolution, and wire adapters`
  - Files: `crates/guardrail-core/src/**`
  - Proof: `cargo test -p guardrail-core` passes; `cargo check -p guardrail-core --target wasm32-unknown-unknown` passes.
- [x] **Commit 4:** `feat(server): add self-hosted Axum server, ArcSwap reload, Langfuse OTLP, and cargo-chef Dockerfile`
  - Files: `crates/guardrail-server/src/**`, `Dockerfile`
  - Proof: `cargo test -p guardrail-server && cargo clippy --workspace --all-targets -- -D warnings`.
- [x] **Commit 5:** `feat(worker): add Cloudflare Workers Rust/Wasm API, AI Gateway, tiered caching, and demo status`
  - Files: `crates/guardrail-worker/src/**`, `wrangler.toml`
  - Proof: `cargo check -p guardrail-worker --target wasm32-unknown-unknown` and `worker-build` succeed.
- [ ] **Commit 6:** `feat(web): build Graphite Dark playground, What-If simulator, and Playwright E2E suite`
  - Files: `web/**`
  - Proof: `pnpm --dir web typecheck && pnpm --dir web build && pnpm --dir web test && pnpm --dir web test:e2e` pass.
- [ ] **Commit 7:** `feat(eval): add Rust calibration eval CLI, EN/TR golden datasets, and Langfuse v4 experiments`
  - Files: `crates/guardrail-eval/src/**`, `evals/**`
  - Proof: `cargo run -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl` passes.
- [ ] **Commit 8:** `docs(readme): add hiring-focused README, threat model, ADRs, benchmarks, and screenshots`
  - Files: `README.md`, `docs/{THREAT_MODEL.md,BENCHMARKS.md,claim-evidence.md,adr/*,assets/*}`
  - Proof: CI hygiene check passes (zero local `file://` paths, zero secrets, zero hype words).
- [ ] **Commit 9:** `chore(release): verify live deploy, run golden eval, archive active plan`
  - Files: `docs/plans/archive/v1-decision-guardrail.md`, `docs/NOW.md`
  - Proof: Live `workers.dev` E2E (`0` console/HTTP `>=400` errors), live `guardrail-eval` run in Langfuse v4, GitHub repo pushed, full verify passes.

---

## 7. Pitfalls & Platform Guardrails
- **Workers Free 10 ms CPU cap:** Never pull `opentelemetry-rust`, `tokio`, or OpenSSL into `guardrail-core` or `guardrail-worker`; serialize OTLP/JSON via lightweight `serde_json` struct (~40 lines) and dispatch inside `ctx.wait_until()`.
- **`workers-rs` `!Send` futures:** Keep `guardrail-core` synchronous pure functions/traits or transport-decoupled request/response builders (`PreparedProviderRequest` -> HTTP string -> `parse_provider_response`) so `guardrail-worker` executes JS `fetch` cleanly without `Send` trait conflicts.
- **Langfuse v4 ingestion delay:** Always include `x-langfuse-ingestion-version: 4` and `langfuse-project-id` on `/api/public/otel/v1/traces`.
- **OpenAI `Refusal` variant:** Treat per-predicate `type: "refusal"` as `Refused` -> `on_refusal` (`ESCALATE`/`BLOCK`), never `0.0` / `ALLOW`.
- **Cloudflare GraphQL Analytics lag:** Wrap daily Neurons query in 3-minute Worker Cache API + `approx: true`, and fall back to `neurons_quota: null` if empty or unauthorized.
- **Windows LF hooks:** Verify `.githooks/*` have LF endings before commits so Git Bash on Windows executes hooks without `/bin/sh\r` errors.

---

## 8. Orchestration & Verification Checkpoints
- **WP0 (Orchestrator):** Install `rustup` (`stable`, `wasm32-unknown-unknown`, `worker-build`) and `gh` CLI; verify Docker; create Cloudflare AI Gateway `decision-guardrail-gw`; configure Wrangler secrets & `.dev.vars` (inspecting existing sibling `.env` files ONLY if needed for reusable keys like Langfuse/Google, never printing secrets).
- **WP1 (Implementer -> Read-Only Blind Reviewer):** Scaffold workspace + `config/policies.toml` + `guardrail-core` (all 3 wire adapters, mock provider, calibration, chunking, 3-zone engine, conflict resolver, BYOK scrubber, thorough unit tests). Blind Reviewer verifies against `docs/INVARIANTS.md` (`wasm32` check, fail-closed `Refusal`, BYOK redaction, zero regex classification).
- **WP2A & WP2B (Parallel Implementers with disjoint files -> Read-Only Blind Reviewer):**
  - *WP2A:* `crates/guardrail-server` + `Dockerfile` + standalone integration tests.
  - *WP2B:* `crates/guardrail-worker` + `wrangler.toml` + AI Gateway routing + tiered Worker Cache API + Langfuse v4 `wait_until` OTLP/Scores.
  - *Blind Reviewer:* Audits both crates for BYOK leakage, cache-bypass on BYOK, no Cloudflare leakage into `core`/`server`, and `wasm32` build.
- **WP3A & WP3B (Parallel Implementers with disjoint files -> Read-Only Blind Reviewer):**
  - *WP3A:* `web/` Graphite Dark Playground + Playwright E2E suite (`web/playwright.config.ts`, `web/e2e/playground.spec.ts`, verified against `web/AGENTS.md` and `ui-ux-pro-max` checklist).
  - *WP3B:* `crates/guardrail-eval` + `evals/dev_calibration.jsonl` + `evals/holdout_golden.jsonl` + `evals/fixtures/mock_probs.jsonl`.
  - *Blind Reviewer:* Audits UI anti-slop/accessibility/progressive disclosure/Playwright coverage/BYOK redaction in cURL and audits `guardrail-eval` metric formulas & split discipline. Fix loop until `PASS`.
- **WP4 (Consolidated Fix Pass -> Live Deploy + Detailed Playwright E2E + Browser Subagent + Live Golden Eval):**
  - Fix any Blind Reviewer findings (re-verify via Blind Reviewer until `VERDICT: PASS`).
  - Run local Playwright E2E against `guardrail-server` mock mode (`pnpm --dir web test:e2e`).
  - Deploy `guardrail-worker` + `web/dist` Static Assets to Cloudflare Workers Free.
  - Run live Playwright E2E (`BASE_URL=<live-workers-dev-url> pnpm --dir web test:e2e`) AND `browser` subagent inspection (`0` HTTP `>=400`, `0` console errors, test presets, What-If slider, BYOK drawer, Demo Status Strip, capture 2x Graphite Dark screenshots to `docs/assets/`).
  - Run `cargo run -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl` and verify Experiment + Scores in Langfuse v4.
- **WP5 (Hiring-Focused Docs, Final Release Audit & Ship):**
  - Author `README.md`, `docs/THREAT_MODEL.md`, `docs/BENCHMARKS.md`, `docs/claim-evidence.md`, and `docs/adr/ADR-001..003.md` using verified numbers from WP4.
  - Run full Tier-1/Tier-2 verify + Read-Only Final Release Audit (`VERDICT: PASS`).
  - Create public GitHub repo via `gh`, push `main`, archive active plan to `docs/plans/archive/v1-decision-guardrail.md`, update `docs/NOW.md`.
