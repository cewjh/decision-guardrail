# NOW — Current Workspace State

- **Last updated:** 2026-12-17
- **Current milestone:** v1.0 Complete & Live on Cloudflare Workers Free (`https://decision-guardrail.cewjh-i.workers.dev`); active plan archived.

## Next, in Order
1. Create GitHub repository `cewjh/decision-guardrail` (if not pushed yet) and configure optional GitHub Actions secrets (`CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `LANGFUSE_*`, `DECISION_API_KEY`) for automated CD & live evals.
2. Optionally add `CF_ANALYTICS_TOKEN` (`Account Analytics Read` + `Workers AI Read`) and `CF_ACCOUNT_ID` Worker secrets to enable live daily Neurons quota in `/v1/demo/status`.
3. Optional v2 follow-up: fit per-policy `calibration_temperature` in `config/policies.toml` on `evals/dev_calibration.jsonl` to bring raw `0.1242` Clef-2 ECE-15 below `0.10`.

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
