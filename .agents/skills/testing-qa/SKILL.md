---
name: testing-qa
description: 3-tier verification and calibration eval workflow for decision-guardrail (Rust + Wasm + Vite/React + Langfuse v4).
---

# Testing & QA (`decision-guardrail`)

## Tier 1 — Deterministic (`pre-commit` / local, `$0`, seconds)
Run after every code edit before committing:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` (covers 3-zone thresholds, fail-closed `Refusal`/error handling, deterministic conflict resolution, chunk `max()` aggregation, BYOK redaction/scrubbing, and mock wire contracts)
- `cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`
- `pnpm --dir web typecheck`

## Tier 2 — Integration, Offline Calibration & Build (`PR CI`, `$0`)
- Offline metric verification against cached probability fixtures:
  `cargo run -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl`
- Web production bundle: `pnpm --dir web build`
- Hygiene gate: verify zero local `file://` paths, zero plaintext secrets/Cloudflare IDs, zero banned README hype words.

## Tier 3 — Live E2E & Golden Calibration Evals (Manual / Nightly)
1. Confirm Tier 1 & Tier 2 pass first.
2. **Live Playground E2E:** Use `browser` subagent against deployed `workers.dev` URL; verify `0` HTTP `>=400`, `0` console errors, all 5 preset chips, collapsed Developer Drawer (What-If slider, BYOK toggle, API Inspector), and Demo Status Strip.
3. **Live Holdout Eval -> Langfuse v4:**
   `cargo run -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl`
   Computes PR-AUC, TPR@1%FPR, 15-bin ECE, Brier, NLL, deferral coverage, p50/p95 latency, and emits OTel Experiment traces + Scores to Langfuse v4. Never relax passing thresholds or tune thresholds on `holdout_golden.jsonl`.

## Regression Rule
Every escaped bug, false-positive trap, or wire-schema edge case must become a permanent unit test or golden dataset entry.
