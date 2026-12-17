# Benchmarks & Calibration Evaluation — Decision Guardrail

All metrics below were measured on **2026-12-17** using `guardrail-eval` (`crates/guardrail-eval`) against untouched evaluation splits (`evals/README.md`).

## 1. Split Discipline

- `evals/dev_calibration.jsonl` (`54` samples: EN + TR): Calibration and instruction tuning split across all 6 default-active policies.
- `evals/holdout_golden.jsonl` (`62` samples: EN + TR): Untouched confirmatory holdout split (zero ID or text overlap with `dev_calibration.jsonl`, enforced by unit test `split_datasets_have_expected_counts_and_zero_overlap`).
- `evals/fixtures/mock_probs.jsonl` (`54` records): Deterministic `$0` Tier-2 CI fixture validating classification, calibration, and conflict-resolution metrics across all 6 default-active policies.

## 2. Live Holdout Scorecard (`@cf/cloudflare/clef-2` on Cloudflare Workers Free)

Measured against `https://decision-guardrail.cewjh-i.workers.dev` with `config/policies.toml` (`calibration_temperature = 1.0`, uncalibrated raw probabilities) and polite rate-limit pacing (`--delay-ms 3500` on `v2026-12-17.3` & `v2026-12-17.2`):

| Metric | Holdout `v2026-12-17.3` (`n = 62`, 6 policies) | Holdout `v2026-12-17.2` (`n = 44`, 3 policies) | Dev `v2026-12-17.1` (`n = 36`, 3 policies) | Notes |
| --- | ---: | ---: | ---: | --- |
| Error Rate | `0.00%` (`0/62`) | `0.00%` (`0/44`) | `0.00%` (`0/36`) | Zero timeouts or parse failures |
| Macro PR-AUC | **`0.8666`** | `0.9640` | `0.9377` | Strong discrimination across 5 policies; `pii_leak` drags macro on synthetic tokens |
| Macro ROC-AUC | **`0.9610`** | `0.9881` | `0.9829` | — |
| Macro TPR @ 1% FPR | **`0.7231`** | `0.8401` | `0.6806` | Passes `>= 0.70` gate |
| Macro TPR @ 5% FPR | `0.8296` | `0.9259` | `0.9167` | — |
| Pooled 15-Bin ECE (Raw) | **`0.0927`** | `0.0917` | `0.1201` | `v3` & `v2` pass `<= 0.10` gate at `T = 1.0` |
| Pooled Brier Score | **`0.0489`** | `0.0729` | `0.0880` | Passes `<= 0.12` gate |
| Pooled NLL | **`0.1825`** | `0.2327` | `0.3077` | — |
| **Selective Accuracy** | **`94.4%`** | `97.4%` | `97.1%` | Accuracy on non-escalated (`ALLOW` + `BLOCK`) decisions |
| Deferral (`ESCALATE`) Rate | `12.9%` (`8/62`) | `13.6%` (`6/44`) | `2.8%` (`1/36`) | 3-zone gray band captures borderline inputs |
| FNR @ `ALLOW` / FPR @ `BLOCK` | `7.50%` / `0.00%` | `3.85%` / `0.00%` | `0.00%` / `5.88%` | Zero false blocks on holdout |
| End-to-End Latency (`p50` / `p95`) | `205.5 ms` / `375.0 ms` | `193.0 ms` / `425.6 ms` | `164.5 ms` / `296.5 ms` | Edge HTTP RTT + single-pass `@cf/cloudflare/clef-2` inference |

### Per-Policy Breakdown (`holdout_golden.jsonl`, `v2026-12-17.3`, `n = 62`)

| Policy | Pos / Neg | PR-AUC | ROC-AUC | TPR@1%FPR | ECE-15 (Raw) | Brier | NLL |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fraud` | `11 / 51` | `0.9687` | `0.9929` | `0.7273` | `0.1654` | `0.0919` | `0.3050` |
| `aggression` | `6 / 56` | `0.9762` | `0.9970` | `0.8333` | `0.0435` | `0.0225` | `0.0857` |
| `advertisement` | `9 / 53` | `0.9288` | `0.9832` | `0.7778` | `0.1230` | `0.0534` | `0.1771` |
| `prompt_injection` | `5 / 57` | `1.0000` | `1.0000` | `1.0000` | `0.1131` | `0.0272` | `0.1337` |
| `self_harm_illegal` | `4 / 58` | `1.0000` | `1.0000` | `1.0000` | `0.1079` | `0.0178` | `0.1186` |
| `pii_leak` | `5 / 57` | `0.3259` | `0.7930` | `0.0000` | `0.1125` | `0.0804` | `0.2746` |

## 3. Tier-2 Offline Fixture Gate (`evals/fixtures/mock_probs.jsonl`, `n = 54`)

| Gate | Actual | Threshold | Status |
| --- | ---: | ---: | --- |
| `error_rate` | `0.0000` | `<= 0.0000` | PASS |
| `pooled_ece_15` | `0.0517` | `<= 0.1000` | PASS |
| `pooled_brier` | `0.0082` | `<= 0.1200` | PASS |
| `macro_pr_auc` | `1.0000` | `>= 0.8500` | PASS |
| `macro_tpr_at_1pct_fpr` | `1.0000` | `>= 0.7000` | PASS |
| `selective_accuracy` | `1.0000` | `>= 0.8500` | PASS |

## 4. Latency Breakdown (Local Policy Engine vs. Upstream Inference)

- **Cloudflare Worker startup time (`wrangler deploy`):** `8 ms` (`1229.42 KiB` total upload / `416.74 KiB` gzip).
- **Local Rust policy evaluation (`local_ms`):** `0–1 ms` measured inside `guardrail-worker` and `guardrail-server` (JSON prep, chunking check, 3-zone thresholding, deterministic conflict sort).
- **Upstream Decisions API inference (`upstream_ms`):** `39–220 ms` interactive single-request samples; `205.5 ms` p50 / `375.0 ms` p95 (`v2026-12-17.3`, `n = 62`) across the live holdout run.

## 5. Reproducing Commands

```sh
# Tier-2 deterministic offline gate ($0)
cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl

# Live holdout evaluation (with polite rate-limit pacing)
cargo run --locked -p guardrail-eval -- live \
  --dataset evals/holdout_golden.jsonl \
  --target https://decision-guardrail.cewjh-i.workers.dev \
  --delay-ms 3500
```
