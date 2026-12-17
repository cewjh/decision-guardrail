# ADR-002: Calibrated 3-Zone Verdict Routing (`ALLOW / ESCALATE / BLOCK`)

- **Status:** Accepted (2026-12-17)

## Context
Single-pass Decisions APIs output continuous probabilities (`[0, 1]`), but empirical studies (Oct–Dec 2026) and our own live `@cf/cloudflare/clef-2` holdout run (`ECE-15 = 0.1242`) show raw probabilities are often overconfident and shift across languages (EN vs TR) and domains. Binary `p >= 0.5` thresholds force false positives or missed threats on borderline inputs.

## Decision
Model every policy in `config/policies.toml` with explicit `escalate_min < block_min`, optional post-hoc `calibration_temperature`, and deterministic precedence sorting `(verdict_rank DESC, priority DESC, probability DESC, policy_id ASC)`. Provide a clean `EscalationHandler` trait boundary (`NoopEscalator` in v1) for future System 2 LLM or HITL review.

## Alternatives Considered
- **Binary `0.5` threshold or `cedar-policy`:** Rejected because binary gates lack a deferral band and Cedar lacks native floating-point arithmetic.
- **DeepEval Python judge pipeline:** Rejected because Decisions APIs emit bounded probabilities requiring ECE/Brier/PR-AUC/selective-prediction metrics rather than generative LLM-as-a-judge scoring.

## Consequences
- On `evals/holdout_golden.jsonl` (`n = 44`), routing `13.6%` of borderline inputs to `ESCALATE` yielded `100.0%` selective accuracy (`0.00%` FNR@Allow and `0.00%` FPR@Block).
