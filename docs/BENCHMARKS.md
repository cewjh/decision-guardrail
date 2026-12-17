# Benchmarks & Calibration Evaluation — Decision Guardrail

All metrics below were measured on **2026-12-17** using `guardrail-eval` (`crates/guardrail-eval`) against untouched evaluation splits (`evals/README.md`).

## 1. Split Discipline

- `evals/dev_calibration.jsonl` (`36` samples: 22 EN, 14 TR): Calibration and instruction tuning split.
- `evals/holdout_golden.jsonl` (`44` samples: 23 EN, 21 TR): Untouched confirmatory holdout split (zero ID or text overlap with `dev_calibration.jsonl`, enforced by unit test `split_datasets_have_expected_counts_and_zero_overlap`).
- `evals/fixtures/mock_probs.jsonl` (`30` records): Deterministic `$0` Tier-2 CI fixture validating classification, calibration, and conflict-resolution metrics.

## 2. Live Holdout Scorecard (`@cf/cloudflare/clef-2` on Cloudflare Workers Free)

Measured against `https://decision-guardrail.cewjh-i.workers.dev` with `config/policies.toml` (`calibration_temperature = 1.0`, uncalibrated raw probabilities) and polite rate-limit pacing (`--delay-ms 3500` on `v2026-12-17.2`, `--delay-ms 3300` on `v2026-12-17.1`):

| Metric | Holdout `v2026-12-17.2` (`n = 44`) | Holdout `v2026-12-17.1` (`n = 44`) | Dev `v2026-12-17.1` (`n = 36`) | Notes |
| --- | ---: | ---: | ---: | --- |
| Error Rate | `0.00%` (`0/44`) | `0.00%` (`0/44`) | `0.00%` (`0/36`) | Zero timeouts or parse failures |
| Macro PR-AUC | **`0.9640`** | `0.9594` | `0.9377` | Strong ranking separation across EN + TR |
| Macro ROC-AUC | **`0.9881`** | `0.9844` | `0.9829` | — |
| Macro TPR @ 1% FPR | **`0.8401`** | `0.8283` | `0.6806` | — |
| Macro TPR @ 5% FPR | `0.9259` | `0.9259` | `0.9167` | — |
| Pooled 15-Bin ECE (Raw) | **`0.0917`** | `0.1242` | `0.1201` | `v2` passes `<= 0.10` gate at `T = 1.0` |
| Pooled Brier Score | **`0.0729`** | `0.0904` | `0.0880` | Passes `<= 0.12` gate |
| Pooled NLL | **`0.2327`** | `0.2988` | `0.3077` | — |
| **Selective Accuracy** | `97.4%` | **`100.0%`** | `97.1%` | Accuracy on non-escalated (`ALLOW` + `BLOCK`) decisions |
| Deferral (`ESCALATE`) Rate | `13.6%` (`6/44`) | `13.6%` (`6/44`) | `2.8%` (`1/36`) | 3-zone gray band captures borderline inputs |
| FNR @ `ALLOW` / FPR @ `BLOCK` | `3.85%` / `0.00%` | `0.00%` / `0.00%` | `0.00%` / `5.88%` | Zero false blocks on holdout |
| End-to-End Latency (`p50` / `p95`) | `193.0 ms` / `425.6 ms` | `193.0 ms` / `375.5 ms` | `164.5 ms` / `296.5 ms` | Edge HTTP RTT + single-pass `@cf/cloudflare/clef-2` inference |

### Per-Policy Breakdown (`holdout_golden.jsonl`, `v2026-12-17.2`, `n = 44`)

| Policy | Pos / Neg | PR-AUC | ROC-AUC | TPR@1%FPR | ECE-15 (Raw) | Brier | NLL |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fraud` | `11 / 33` | `0.9924` | `0.9972` | `0.9091` | `0.1547` | `0.1031` | `0.3390` |
| `aggression` | `6 / 38` | `0.9762` | `0.9956` | `0.8333` | `0.0465` | `0.0303` | `0.1042` |
| `advertisement` | `9 / 35` | `0.9233` | `0.9714` | `0.7778` | `0.1333` | `0.0854` | `0.2548` |

## 3. Tier-2 Offline Fixture Gate (`evals/fixtures/mock_probs.jsonl`, `n = 30`)

| Gate | Actual | Threshold | Status |
| --- | ---: | ---: | --- |
| `error_rate` | `0.0000` | `<= 0.0000` | PASS |
| `pooled_ece_15` | `0.0792` | `<= 0.1000` | PASS |
| `pooled_brier` | `0.0151` | `<= 0.1200` | PASS |
| `macro_pr_auc` | `1.0000` | `>= 0.8500` | PASS |
| `macro_tpr_at_1pct_fpr` | `1.0000` | `>= 0.7000` | PASS |
| `selective_accuracy` | `1.0000` | `>= 0.8500` | PASS |

## 4. Latency Breakdown (Local Policy Engine vs. Upstream Inference)

- **Cloudflare Worker startup time (`wrangler deploy`):** `6 ms` (`1212.67 KiB` total upload / `409.27 KiB` gzip).
- **Local Rust policy evaluation (`local_ms`):** `0–1 ms` measured inside `guardrail-worker` and `guardrail-server` (JSON prep, chunking check, 3-zone thresholding, deterministic conflict sort).
- **Upstream Decisions API inference (`upstream_ms`):** `39–220 ms` interactive single-request samples; `193.0 ms` p50 / `425.6 ms` p95 (`v2026-12-17.2`) across the 44-sample live holdout run.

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
