# NOW — Current Workspace State

- **Last updated:** 2026-12-18
- **Current milestone:** Phase-1 Eval Hardening v2 complete and pushed (`b27cde6`, `c39a2b2`, `f3cd552`). Baseline collected against `https://decision-guardrail.cewjh-i.workers.dev` (`v2026-12-17.3`) across `@cf/cloudflare/clef-2` (`126`-sample holdout `7/7` PASS, `Macro PR-AUC 0.9611`, `ECE-15 0.0768`, `DecScore 96.21`, `0/24` symmetry flips) and `gemini-decision-2` (`126`-sample holdout `7/7` PASS with `9` fail-closed safety refusals, `Macro PR-AUC 0.9103`, `ECE-15 0.0691`, `100%` contrast pairs, `optin` `7/7` PASS at `ECE-15 0.0167`, `0/24` symmetry flips). Phase-2 engineering plan locked at [`docs/plans/active/phase2-calibration-and-criteria.md`](./plans/active/phase2-calibration-and-criteria.md).

## Next, in Order
1. Wait for fresh daily free-tier token/Neuron quota window if needed, then execute [`docs/plans/active/phase2-calibration-and-criteria.md`](./plans/active/phase2-calibration-and-criteria.md) (WP-1..WP-5 via subagent orchestration):
   - Add backward-compatible per-provider Regularized Platt calibration `(T, b)` + Gemini HTTP `400`/`200` refusal hardening to `guardrail-core`, and `fit-calibration` (5-fold CV-gated) + dual-layer refusal metrics to `guardrail-eval`.
   - Update `config/policies.toml` (`v2026-12-18.1`) with negative boundary exclusions (`pii_leak` vs. `fraud` vs. `self_harm_illegal`), implicit hostility/sarcasm cues (`aggression`), and embedded/forged-verdict cues (`prompt_injection`).
   - Run `dev_calibration.jsonl` (`108`) + `optin_policies.jsonl` (`24`) against local `guardrail-server`, lock CV-gated `v2026-12-18.2` calibration, confirm once on `holdout_golden.jsonl` (`126`) + `symmetry_pairs.jsonl` (`24` pairs), deploy atomically, and verify live Playground E2E.
2. Verify GHCR package visibility (`ghcr.io/cewjh/decision-guardrail`) is set to Public in GitHub Package settings if unauthenticated `docker pull` is desired.

## Locked Decisions
- **Product & UI:** English UI, Graphite Dark (`#09090B` / `#111114`), 3-second TTV Playground with EN/TR segmented presets, opt-in auto-activation, top-right header provider switcher (`@cf/cloudflare/clef-2` default ↔ `gemini-decision-2` Free Tier), collapsed 3-tab Developer Drawer, declarative `config/policies.toml`.
- **Architecture:** Dual-target Rust workspace (`guardrail-core` `wasm32`-clean, `guardrail-server` Docker/Axum, `guardrail-worker` Cloudflare Workers Free, `guardrail-eval` calibration CLI).
- **Phase-2 Calibration & Eval Rules:** `gemini-decision-2` runs predicates in isolation (zero cross-question attention) → keep criteria self-contained with negative exclusions; use CV-gated L2-regularized Platt scaling per provider (avoid pure `T` infeasibility floor and Gemini over-calibration); never cache Gemini refusals and report decoupled end-to-end vs. in-band refusal metrics.

## Open Questions
- None.

## Standing Context (Read Only When Needed)
- Active Plan (Phase 2): [`docs/plans/active/phase2-calibration-and-criteria.md`](./plans/active/phase2-calibration-and-criteria.md)
- Archived Plans: [`v1`](./plans/archive/v1-decision-guardrail.md), [`8-policy`](./plans/archive/expand-clef2-policies.md), [`gemini`](./plans/archive/gemini-decisions-provider.md), [`eval-v2`](./plans/archive/eval-hardening-v2.md)
- Reference: [`ARCHITECTURE.md`](./ARCHITECTURE.md), [`INVARIANTS.md`](./INVARIANTS.md), [`BENCHMARKS.md`](./BENCHMARKS.md)
