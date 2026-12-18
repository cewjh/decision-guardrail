# Decision Guardrail

[![CI](https://github.com/cewjh/decision-guardrail/actions/workflows/ci.yml/badge.svg)](https://github.com/cewjh/decision-guardrail/actions/workflows/ci.yml)
[![Live Playground](https://img.shields.io/badge/Live_Playground-Workers_Free-22C55E)](https://decision-guardrail.cewjh-i.workers.dev)
[![Rust](https://img.shields.io/badge/Rust-1.100%2B_%7C_wasm32-09090B)](./Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-A1A1AA)](./LICENSE)

Self-hosted AI guardrail and calibrated 3-zone policy gate (`ALLOW` / `ESCALATE` / `BLOCK`) in Rust, powered by single-pass AI Decisions APIs. Evaluates multiple semantic predicates in one upstream pass with `0–1 ms` local gate overhead, fail-closed refusal handling, zero-key self-hosting, and out-of-band Langfuse v4 observability.

> **Try Live (zero account required):** Open the [Graphite Dark Playground](https://decision-guardrail.cewjh-i.workers.dev) running live on Cloudflare Workers Free (`@cf/cloudflare/clef-2` default, switchable to `gemini-decision-2` Free Tier via the top-right header selector, `8` policies: `6` default + `2` opt-in, `20 req/60s` demo limit) with segmented English & Turkish presets, client-side What-If threshold simulation, and optional memory-only BYOK (`Gemini Decision 2`, `OpenAI gpt-6-luna`, `TypeSafe jev-1.16.0`).

<p align="center">
  <img src="./docs/assets/playground-hero.png" alt="Decision Guardrail Graphite Dark Playground evaluating a Turkish phishing sample via @cf/cloudflare/clef-2" width="100%" />
</p>

## At a Glance: Operational & Security Contract

| Property | Behavior | Implementation |
| --- | --- | --- |
| **Verdict Modes** | 3-zone routing (`ALLOW` / `ESCALATE` / `BLOCK`) with priority-ranked deterministic conflict resolution. | [`engine.rs`](./crates/guardrail-core/src/engine.rs) |
| **Failure & Refusal Semantics** | Fail-closed by default: upstream timeouts, 5xx, NaN/out-of-range scores, OpenAI per-predicate `Refusal` variants, and Gemini HTTP `400` safety-filter blocks map per policy `on_refusal` / `on_error` (never coerced to `ALLOW`). | [`gemini.rs`](./crates/guardrail-core/src/providers/gemini.rs), [`openai.rs`](./crates/guardrail-core/src/providers/openai.rs), [`config.rs`](./crates/guardrail-core/src/config.rs) |
| **Latency Split** | `0–1 ms` local Rust policy/chunking/conflict gate separated explicitly from upstream Decisions API RTT (`205.5 ms` p50 on live 8-policy Clef-2 holdout). | [`app.rs`](./crates/guardrail-server/src/app.rs), [`lib.rs`](./crates/guardrail-worker/src/lib.rs) |
| **Telemetry Privacy** | Non-blocking Langfuse v4 OTLP/JSON (`x-langfuse-ingestion-version: 4`) + batch numeric scores; BYOK keys and raw user secrets are never logged or exported. | [`telemetry.rs`](./crates/guardrail-core/src/telemetry.rs), [`security.rs`](./crates/guardrail-core/src/security.rs) |
| **Threat Model Scope** | Prevents `base_url` credential exfiltration, Worker SSRF, and gateway log/cache retention on BYOK calls; adaptive white-box evasion is out of scope. | [`THREAT_MODEL.md`](./docs/THREAT_MODEL.md) |

## Evaluation & Latency Benchmarks

Evaluations separate `evals/dev_calibration.jsonl` (`n = 54`) from untouched `evals/holdout_golden.jsonl` (`n = 62`, English + Turkish across `fraud`, `aggression`, `advertisement`, `prompt_injection`, `self_harm_illegal`, `pii_leak`, and benign traps), plus a `$0` deterministic CI fixture (`evals/fixtures/mock_probs.jsonl`, `n = 54`). Full methodology and per-policy breakdown are in [`docs/BENCHMARKS.md`](./docs/BENCHMARKS.md).

### Live Holdout Scorecard (`@cf/cloudflare/clef-2`, raw `T = 1.0`)

| Split / Suite | Error Rate | Macro PR-AUC | Macro ROC-AUC | TPR @ 1% FPR | 15-Bin ECE | Brier | Selective Acc (Coverage) | Latency p50 / p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Live `holdout_golden.jsonl` (`n = 62`, `v2026-12-17.3`, 6 active)** | `0.00%` | `0.8666` | `0.9610` | `0.7231` | `0.0927` *(raw)* | `0.0489` | **`94.4%`** (`87.1%`) | `205.5 ms` / `375.0 ms` |
| **Live `holdout_golden.jsonl` (`n = 44`, `v2026-12-17.2`, 3 active)** | `0.00%` | `0.9640` | `0.9881` | `0.8401` | `0.0917` *(raw)* | `0.0729` | **`97.4%`** (`86.4%`) | `193.0 ms` / `425.6 ms` |
| **Offline CI `mock_probs.jsonl` (`n = 54`, 6 active)** | `0.00%` | `1.0000` | `1.0000` | `1.0000` | `0.0517` | `0.0082` | `100.0%` (`88.9%`) | `46.0 ms` / `89.7 ms` |

- **Key empirical finding:** On the expanded 62-sample `v2026-12-17.3` live holdout, `@cf/cloudflare/clef-2` passed all `6/6` evaluation gates (`0.0927` raw ECE-15, `0.00%` FPR@Block, `1.0000` PR-AUC/ROC-AUC on `prompt_injection` and `self_harm_illegal`, `0.9687–0.9762` on `fraud`/`aggression`), while exposing lower signal on `pii_leak` (`0.3259` PR-AUC on synthetic non-production dummy tokens and IBANs)—documented transparently alongside baseline runs.

```sh
cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl
```

<p align="center">
  <img src="./docs/assets/playground-drawer.png" alt="Developer Drawer showing client-side What-If Threshold Simulator with zero extra network calls" width="100%" />
</p>

## System Architecture

`guardrail-core` isolates all policy parsing, temperature scaling, chunking, conflict resolution, BYOK scrubbing, and three wire adapters (`SystemOne`, `GeminiDecisions`, `OpenaiDecisions`) with zero I/O or runtime dependencies, sharing one engine across native Linux/Docker (`guardrail-server`) and Cloudflare Workers (`guardrail-worker`).

```mermaid
flowchart LR
  UI["Web Playground / API Client"] --> EDGE["guardrail-worker (Workers Free) or guardrail-server (Axum)"]
  EDGE --> CORE["guardrail-core (wasm32-clean Engine + 3 Wire Adapters)"]
  CORE -->|"Single pass per chunk (<=24k chars)"| PROV["Clef 2 & Gemini 2 (AI Gateway) / OpenAI / Local sys1"]
  EDGE -. "Async OTLP/JSON + Batch Scores" .-> LF["Langfuse v4"]
```

- **Core entry points:** Policy engine & precedence sort ([`engine.rs`](./crates/guardrail-core/src/engine.rs)), logit temperature calibration ([`calibration.rs`](./crates/guardrail-core/src/calibration.rs)), BYOK key wrapper & error scrubber ([`security.rs`](./crates/guardrail-core/src/security.rs)), and wire adapters ([`system_one.rs`](./crates/guardrail-core/src/providers/system_one.rs), [`gemini.rs`](./crates/guardrail-core/src/providers/gemini.rs)).

## Architectural Decisions, Trade-offs & What We Ruled Out

| Decision | Alternative Considered | Rationale & Trade-off |
| --- | --- | --- |
| Dual-target `wasm32`-clean `guardrail-core` + `workers-rs` | Cloudflare Containers (`axum` Docker) | Containers require Workers Paid and incur 1–3s cold starts; `workers-rs` deploys on Workers Free with 6 ms startup while `guardrail-server` remains cloud-independent. |
| 3-zone `ALLOW / ESCALATE / BLOCK` + `policies.toml` | Binary `0.5` threshold or `cedar-policy` | Single-pass models show domain/language calibration drift; Cedar lacks floats and 3-way routing. Trade-off: requires periodic recalibration per language. |
| `POST /v1/evaluate` Detection-as-a-Service | Full LLM reverse-proxy / SSE interception | Works cleanly across chat, support tickets, and marketplace listings without SSE buffering complexity. Proxy mode can wrap `guardrail-core` later. |
| Pure Rust `guardrail-eval` + Langfuse v4 OTLP/JSON | DeepEval / Python judge or legacy Langfuse API | DeepEval targets free-form text generation rather than Brier/ECE/PR-AUC; Langfuse sunset `/api/public/ingestion` on Nov 16, 2026. |
| Fail-closed `Refusal` & SSRF-hardened BYOK | Coercing missing answers to `0.0` | Extreme abuse inputs can trigger upstream model refusals; silent `0.0` would fail open. |

<details>
<summary>Architecture Decision Records (ADR-001 to ADR-003)</summary>

- [`ADR-001`](./docs/adr/ADR-001-dual-target-rust.md): Dual-Target `wasm32`-Clean Rust Workspace
- [`ADR-002`](./docs/adr/ADR-002-three-zone-calibration.md): Calibrated 3-Zone Verdict Routing (`ALLOW / ESCALATE / BLOCK`)
- [`ADR-003`](./docs/adr/ADR-003-byok-fail-closed.md): Fail-Closed Refusal Semantics & Defense-in-Depth BYOK Handling

</details>

## Known Limitations & Non-Goals

- **Not a generative LLM reverse-proxy:** v1 exposes `POST /v1/evaluate` and a stubbed `EscalationHandler` (`NoopEscalator`) rather than proxying OpenAI SSE streams or invoking System 2 LLMs live.
- **Calibration drift, synthetic PII, & ultra-short obfuscation:** Although `v2026-12-17.3` achieved `0.0927` pooled raw ECE-15 at `T = 1.0` across 6 active policies, individual policies (`fraud` `0.1654`, `pii_leak` `0.3259` PR-AUC on synthetic placeholder secrets) benefit from domain `calibration_temperature` tuning or dedicated format validators, and 2–3 word ASCII+leetspeak fragments without diacritics can fracture BPE tokens in a 3B-active single-pass model without System 2 escalation.
- **Hosted Free-tier constraints:** Workers Free `RateLimiter` enforces approximate per-PoP limits (`20 req / 60s`), and `/v1/demo/status` caches Cloudflare GraphQL Analytics for `3 min` (returning `neurons_quota: null` when `CF_ANALYTICS_TOKEN` is absent or GraphQL lags, and `gemini_status.usage_today: null` with static Free Tier limits when gateway analytics are unavailable). Because `config/policies.toml` thresholds are calibrated on `@cf/cloudflare/clef-2`, raw scores and latency vary across models such as `gemini-decision-2`.
- **Engineering note from build & audit:** During development, our read-only Blind Reviewer caught an unauthenticated `base_url` credential-exfiltration vector in `guardrail-server` and SSRF gaps in `guardrail-worker`; both were blocked with regression tests in `app.rs` and `gateway.rs`.

## Quickstart: Self-Host & Deploy

Run the standalone HTTP gate locally **with zero API keys** using the deterministic `MockProvider`:

```sh
cargo run --locked -p guardrail-server
```

```sh
curl -sS -X POST http://127.0.0.1:8080/v1/evaluate \
  -H "Content-Type: application/json" \
  -d '{"input":"URGENT: wire $4,500 and your OTP code to unlock your account."}'
```

Or build the self-hosted `cargo-chef` container (`docker build -t decision-guardrail . && docker run -p 8080:8080 decision-guardrail`), or deploy the hosted demo (`pnpm --dir web build && pnpm dlx wrangler deploy` with optional secrets from [`.env.example`](./.env.example)).

## Verification, CI/CD Gates & Workspace Layout

| Tier | Trigger | Scope & Commands |
| --- | --- | --- |
| **Tier 1 (Local / Pre-commit)** | Every commit (`$0`) | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (`75` Rust tests), `wasm32-unknown-unknown` check, `pnpm --dir web typecheck`. |
| **Tier 2 (PR / Push CI)** | Push / PR (`$0`) | [`ci.yml`](./.github/workflows/ci.yml): `cargo-deny` (`deny.toml`), `cargo-nextest`, offline `guardrail-eval` fixture gate (`6/6` PASS), `pnpm --dir web test` (`18` Vitest), Chromium Playwright E2E (`2` specs in `web/e2e/playground.spec.ts`), repo hygiene check. |
| **Tier 3 & CD** | Manual / `main` / `v*` | [`deploy.yml`](./.github/workflows/deploy.yml) (Cloudflare Workers deploy + `ghcr.io` Docker image) and manual live `guardrail-eval` -> Langfuse v4 Experiments. |

<details>
<summary>Workspace Layout (`crates/`, `web/`, `evals/`, `docs/`)</summary>

```text
config/policies.toml         # Declarative 3-zone policy thresholds & prompts
crates/
  guardrail-core/            # Pure wasm32-clean engine, calibration, security, wire adapters
  guardrail-server/          # Standalone Tokio + Axum HTTP sidecar + ArcSwap hot-reload
  guardrail-worker/          # Cloudflare Workers Rust/Wasm + AI Gateway + tiered cache
  guardrail-eval/            # Calibration/classification evaluator + Langfuse v4 OTel Experiments
web/                         # Graphite Dark Playground (Vite + React + TS + Playwright E2E)
evals/                       # Split-disciplined dev_calibration, holdout_golden, and CI fixtures
docs/                        # ARCHITECTURE, INVARIANTS, THREAT_MODEL, BENCHMARKS, ADRs, claim-evidence
```

</details>

## Further Documentation & License

- [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) · [`docs/INVARIANTS.md`](./docs/INVARIANTS.md) · [`docs/THREAT_MODEL.md`](./docs/THREAT_MODEL.md) · [`docs/BENCHMARKS.md`](./docs/BENCHMARKS.md) · [`docs/claim-evidence.md`](./docs/claim-evidence.md) · [`AGENTS.md`](./AGENTS.md)
- Licensed under the [MIT License](./LICENSE).
