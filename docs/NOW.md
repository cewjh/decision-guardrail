# NOW — Current Workspace State

- **Last updated:** 2026-12-18
- **Current milestone:** Eval Hardening v2 complete with Phase-1 dual-provider baseline data collected against `https://decision-guardrail.cewjh-i.workers.dev` (`v2026-12-17.3`) across `@cf/cloudflare/clef-2` (`126`-sample holdout `7/7` gates PASS, `Macro PR-AUC 0.9611`, `ECE-15 0.0768`, `DecScore 96.21`, `0` symmetry flips) and `gemini-decision-2` (`126`-sample holdout `7/7` gates PASS, `Macro PR-AUC 0.9103`, `ECE-15 0.0691`, `DecScore 95.14`, `100%` contrast-pair consistency, `optin` `7/7` PASS at `ECE-15 0.0167`, `0` symmetry flips); `85` Rust + `18` Vitest + `2` Playwright E2E tests green.

## Next, in Order
1. Phase-2 calibration, prompt, and schema investigation using `evals/dev_calibration.jsonl` (`108` rows, untouched in Phase 1) based on Phase-1 findings:
   - Calibrate `@cf/cloudflare/clef-2` `regulated_advice` (`ECE-15 0.1815` on opt-in; temperature scaling `T` sweep) and tighten Turkish coded `aggression` / indirect `prompt_injection` recall.
   - Disentangle `gemini-decision-2` `pii_leak` vs. `fraud` cross-triggering (`pii_leak` `0.5251` PR-AUC due to credential-harvesting `fraud` inputs firing `pii_leak` simultaneously).
   - Improve `gray_zone` capture (`25.0%` on `clef-2`, `16.7%` on `gemini-decision-2`) and confirm temperature/threshold adjustments against `holdout_golden.jsonl`.
2. Verify GHCR package visibility (`ghcr.io/cewjh/decision-guardrail`) is set to Public in GitHub Package settings if unauthenticated `docker pull` is desired.

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV single-screen Playground with EN/TR segmented language toggle + progressive-disclosure presets (5 primary + 4 collapsible secondary per language), opt-in policy auto-activation, top-right header provider switcher (`@cf/cloudflare/clef-2` default ↔ `gemini-decision-2` Free Tier) with dynamic status strip, collapsed 3-tab Developer Drawer (What-If Threshold Simulator, BYOK & Provider Selector, API Inspector), declarative `config/policies.toml` (`fraud`, `aggression`, `advertisement`, `prompt_injection`, `self_harm_illegal`, `pii_leak`, plus opt-in `unsafe_action`, `regulated_advice`).
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` standalone Docker/Axum, `guardrail-worker` Cloudflare Workers Free `$0/mo` with `@cf/cloudflare/clef-2` + `gemini-decision-2` Free Tier, `guardrail-eval` pure Rust calibration CLI).
- **Observability & Evals:** Langfuse v4.100.0 via `OTLP/JSON` (`x-langfuse-ingestion-version: 4`) + batch `/api/public/scores`; split-disciplined EN+TR evals (`dev_calibration.jsonl` `108` rows, `holdout_golden.jsonl` `126` rows, `optin_policies.jsonl` `24` rows, `symmetry_pairs.jsonl` `24` pairs / `48` inputs, offline `mock_probs.jsonl` `64` rows) enforced by 7-gate `guardrail-eval` with Decision Score, crisp calibration, AURC, per-slice, EN/TR parity, contrast-pair consistency, and `symmetry` invariance reporting.

## Open Questions
- None.

## Standing Context (Read Only When Needed)
- Archived Plan (V1): [`docs/plans/archive/v1-decision-guardrail.md`](./plans/archive/v1-decision-guardrail.md)
- Archived Plan (8-Policy Expansion): [`docs/plans/archive/expand-clef2-policies.md`](./plans/archive/expand-clef2-policies.md)
- Archived Plan (Gemini Free Tier & Switcher): [`docs/plans/archive/gemini-decisions-provider.md`](./plans/archive/gemini-decisions-provider.md)
- Archived Plan (Eval Hardening v2): [`docs/plans/archive/eval-hardening-v2.md`](./plans/archive/eval-hardening-v2.md)
- Architecture: [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md)
- Invariants: [`docs/INVARIANTS.md`](./INVARIANTS.md)
- Benchmarks: [`docs/BENCHMARKS.md`](./BENCHMARKS.md)
