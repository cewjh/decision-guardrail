# NOW — Current Workspace State

- **Last updated:** 2026-12-18
- **Current milestone:** Policy bundle `v2026-12-17.3` (8 policies: 6 default-active + 2 opt-in) with EN/TR segmented Playground live (`https://decision-guardrail.cewjh-i.workers.dev`), automated Cloudflare Workers CD + `CF_ANALYTICS_TOKEN` live daily Neurons quota verified, `ghcr.io/cewjh/decision-guardrail:0.1.0` published (`v0.1.0`), 62-sample holdout (`Macro PR-AUC 0.8666`, `ECE-15 0.0927`, `6/6` gates PASS), `70` Rust + `12` Vitest tests + live E2E green.

## Next, in Order
1. Verify GHCR package visibility (`ghcr.io/cewjh/decision-guardrail`) is set to Public in GitHub Package settings if unauthenticated `docker pull` is desired.
2. Optional follow-up: improve `pii_leak` detection (structural validators alongside semantic score) and lightweight Unicode/homoglyph normalization for ultra-short ASCII+leetspeak edge cases.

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
