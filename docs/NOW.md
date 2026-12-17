# NOW — Current Workspace State

- **Last updated:** 2026-12-18
- **Current milestone:** Dual-provider hosted demo live (`https://decision-guardrail.cewjh-i.workers.dev`) on policy bundle `v2026-12-17.3` (8 policies: 6 default-active + 2 opt-in) with default Cloudflare Workers AI `@cf/cloudflare/clef-2` and switchable Google `gemini-decision-2` Free Tier (`GEMINI_API_KEY` Worker secret, `200 RPM / 50K TPM / 10K RPD`), top-right header provider `<select>` + dynamic status strip, `CF_ANALYTICS_TOKEN` live daily Neurons quota, `ghcr.io/cewjh/decision-guardrail:0.1.0` (`v0.1.0`), 62-sample holdout (`Macro PR-AUC 0.8666`, `ECE-15 0.0927`, `6/6` gates PASS), `75` Rust + `18` Vitest + `2` Playwright E2E tests green.

## Next, in Order
1. Verify GHCR package visibility (`ghcr.io/cewjh/decision-guardrail`) is set to Public in GitHub Package settings if unauthenticated `docker pull` is desired.
2. Optional follow-up: improve `pii_leak` detection (structural validators alongside semantic score) and lightweight Unicode/homoglyph normalization for ultra-short ASCII+leetspeak edge cases.

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV single-screen Playground with EN/TR segmented language toggle + progressive-disclosure presets (5 primary + 4 collapsible secondary per language), opt-in policy auto-activation, top-right header provider switcher (`@cf/cloudflare/clef-2` default ↔ `gemini-decision-2` Free Tier) with dynamic status strip, collapsed 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector), declarative `config/policies.toml` (`fraud`, `aggression`, `advertisement`, `prompt_injection`, `self_harm_illegal`, `pii_leak`, plus opt-in `unsafe_action`, `regulated_advice`).
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` standalone Docker/Axum, `guardrail-worker` Cloudflare Workers Free `$0/mo` with `@cf/cloudflare/clef-2` + `gemini-decision-2` Free Tier, `guardrail-eval` pure Rust calibration CLI).
- **Observability & Evals:** Langfuse v4.100.0 via `OTLP/JSON` (`x-langfuse-ingestion-version: 4`) + batch `/api/public/scores`; split-disciplined EN+TR evals (`dev_calibration.jsonl` 54 rows vs `holdout_golden.jsonl` 62 rows; offline `mock_probs.jsonl` 54 rows).

## Open Questions
- None.

## Standing Context (Read Only When Needed)
- Archived Plan (V1): [`docs/plans/archive/v1-decision-guardrail.md`](./plans/archive/v1-decision-guardrail.md)
- Archived Plan (8-Policy Expansion): [`docs/plans/archive/expand-clef2-policies.md`](./plans/archive/expand-clef2-policies.md)
- Archived Plan (Gemini Free Tier & Switcher): [`docs/plans/archive/gemini-decisions-provider.md`](./plans/archive/gemini-decisions-provider.md)
- Architecture: [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md)
- Invariants: [`docs/INVARIANTS.md`](./INVARIANTS.md)
- Benchmarks: [`docs/BENCHMARKS.md`](./BENCHMARKS.md)
