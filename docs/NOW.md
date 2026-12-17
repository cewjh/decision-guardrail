# NOW — Current Workspace State

- **Last updated:** 2026-12-17
- **Current milestone:** Policy v2026-12-17.2 live on Cloudflare Workers Free (`https://decision-guardrail.cewjh-i.workers.dev`) & GitHub (`cewjh/decision-guardrail`); holdout eval Macro PR-AUC `0.9640`, ECE-15 `0.0917` (6/6 gates PASS).

## Next, in Order
1. Add optional `CLOUDFLARE_API_TOKEN` GitHub secret to enable automated Cloudflare CD in `.github/workflows/deploy.yml` (currently `CLOUDFLARE_ACCOUNT_ID` and `LANGFUSE_*` are set).
2. Optionally add `CF_ANALYTICS_TOKEN` (`Account Analytics Read` + `Workers AI Read`) Worker secret to display live daily Neurons quota in `/v1/demo/status`.
3. Optional follow-up: lightweight Unicode/homoglyph normalization pre-pass or larger model routing for ultra-short ASCII+leetspeak edge cases (`"anani s1k1m"`).

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV single-screen Playground, collapsed 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector), declarative `config/policies.toml` (`fraud`, `aggression`, `advertisement`).
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` standalone Docker/Axum, `guardrail-worker` Cloudflare Workers Free `$0/mo` with `@cf/cloudflare/clef-2`, `guardrail-eval` pure Rust calibration CLI).
- **Observability & Evals:** Langfuse v4.100.0 via `OTLP/JSON` (`x-langfuse-ingestion-version: 4`) + batch `/api/public/scores`; split-disciplined EN+TR evals (`dev_calibration.jsonl` vs `holdout_golden.jsonl`).

## Open Questions
- None.

## Standing Context (Read Only When Needed)
- Archived Plan: [`docs/plans/archive/v1-decision-guardrail.md`](./plans/archive/v1-decision-guardrail.md)
- Architecture: [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md)
- Invariants: [`docs/INVARIANTS.md`](./INVARIANTS.md)
- Benchmarks: [`docs/BENCHMARKS.md`](./BENCHMARKS.md)
