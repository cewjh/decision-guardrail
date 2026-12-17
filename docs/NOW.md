# NOW — Current Workspace State

- **Last updated:** 2026-12-17
- **Current milestone:** Phase 2 complete — `repo-harness` bootstrapped and zero-history active plan authored; awaiting user approval to start Phase 3 development.

## Next, in Order
1. Obtain user approval to execute [`docs/plans/active/v1-decision-guardrail.md`](./plans/active/v1-decision-guardrail.md) (WP0 toolchain install -> WP1..WP3 implementation & Blind Reviews).
2. Execute WP4 (Consolidated fix pass, Cloudflare Workers Free + AI Gateway deploy, Playwright live E2E + screenshots, live Langfuse v4 golden eval).
3. Execute WP5 (Hiring-focused `README.md`, `docs/THREAT_MODEL.md`, `docs/BENCHMARKS.md`, ADRs, Final Release Audit, GitHub push, archive plan).

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV single-screen Playground, collapsed 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector), 3 starter policies (`fraud`, `aggression`, `advertisement`) driven dynamically by `config/policies.toml`.
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` standalone Docker/Axum, `guardrail-worker` Cloudflare Workers Free `$0/mo` with default `@cf/cloudflare/clef-2`, `guardrail-eval` pure Rust calibration CLI).
- **Providers & Safety:** 3 wire adapters (`SystemOne`, `GeminiDecisions`, `OpenAiDecisions`), fail-closed `Refusal`/error mapping, defense-in-depth BYOK handling, tiered caching (`GET /v1/demo/status` 2–5m Neurons / 1–6h model metadata).
- **Observability & Evals:** Langfuse v4.100.0 via `OTLP/JSON` (`x-langfuse-ingestion-version: 4`) + batch `/api/public/scores`; split-disciplined EN+TR evals (`dev_calibration.jsonl` vs `holdout_golden.jsonl`).

## Open Questions
- Awaiting explicit user confirmation to begin Phase 3 (`rustup`/`gh` installation and WP1 implementation).

## Standing Context (Read Only When Needed)
- Active Plan: [`docs/plans/active/v1-decision-guardrail.md`](./plans/active/v1-decision-guardrail.md)
- Architecture: [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md)
- Invariants: [`docs/INVARIANTS.md`](./INVARIANTS.md)
