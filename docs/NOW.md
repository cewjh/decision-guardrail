# NOW — Current Workspace State

- **Last updated:** 2026-12-17
- **Current milestone:** Policy bundle `v2026-12-17.3` (8 policies: 6 default-active + 2 opt-in) with EN/TR segmented collapsible Playground presets deployed live (`https://decision-guardrail.cewjh-i.workers.dev`), verified with live Playwright E2E (`1 passed`), 62-sample live holdout eval (`Macro PR-AUC 0.8666`, `ECE-15 0.0927`, `6/6` gates PASS), `70` Rust tests, and `12` Vitest tests.

## Next, in Order
1. Add optional `CLOUDFLARE_API_TOKEN` GitHub secret to enable automated Cloudflare CD in `.github/workflows/deploy.yml` (currently `CLOUDFLARE_ACCOUNT_ID` and `LANGFUSE_*` are set).
2. Optionally add `CF_ANALYTICS_TOKEN` (`Account Analytics Read` + `Workers AI Read`) Worker secret to display live daily Neurons quota in `/v1/demo/status`.
3. Optional follow-up: improve `pii_leak` detection (dedicated structural validators alongside semantic score) and lightweight Unicode/homoglyph normalization for ultra-short ASCII+leetspeak edge cases.

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV single-screen Playground with EN/TR segmented language toggle + progressive-disclosure presets (5 primary + 4 collapsible secondary per language) and opt-in policy auto-activation, collapsed 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector), declarative `config/policies.toml` (`fraud`, `aggression`, `advertisement`, `prompt_injection`, `self_harm_illegal`, `pii_leak`, plus opt-in `unsafe_action`, `regulated_advice`).
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` standalone Docker/Axum, `guardrail-worker` Cloudflare Workers Free `$0/mo` with `@cf/cloudflare/clef-2`, `guardrail-eval` pure Rust calibration CLI).
- **Observability & Evals:** Langfuse v4.100.0 via `OTLP/JSON` (`x-langfuse-ingestion-version: 4`) + batch `/api/public/scores`; split-disciplined EN+TR evals (`dev_calibration.jsonl` 54 rows vs `holdout_golden.jsonl` 62 rows; offline `mock_probs.jsonl` 54 rows).

## Open Questions
- None.

## Standing Context (Read Only When Needed)
- Archived Plan (V1): [`docs/plans/archive/v1-decision-guardrail.md`](./plans/archive/v1-decision-guardrail.md)
- Archived Plan (8-Policy Expansion): [`docs/plans/archive/expand-clef2-policies.md`](./plans/archive/expand-clef2-policies.md)
- Architecture: [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md)
- Invariants: [`docs/INVARIANTS.md`](./INVARIANTS.md)
- Benchmarks: [`docs/BENCHMARKS.md`](./BENCHMARKS.md)
