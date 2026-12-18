# Benchmarks & Calibration Evaluation — Decision Guardrail

All metrics below were measured using `guardrail-eval` (`crates/guardrail-eval`) against untouched evaluation splits (`evals/README.md`) targeting `https://decision-guardrail.cewjh-i.workers.dev` with `config/policies.toml` (`v2026-12-17.3`, `calibration_temperature = 1.0`, uncalibrated raw probabilities) and polite rate-limit pacing (`--delay-ms 3500`).

---

## v2 Hardened Dual-Provider Baseline (2026-12-18, Option A)

Phase-1 dual-provider baseline comparing `@cf/cloudflare/clef-2` (`cloudflare_clef`) and `gemini-decision-2` (`gemini_decisions`) across the hardened v2 EN/TR splits prior to any Phase-2 prompt, temperature, or threshold changes.

### 1. v2 Split Discipline (`evals/`)

- `evals/dev_calibration.jsonl` (`108` rows: `54` EN / `54` TR): Calibration, prompt iteration, and temperature (`T`) tuning split across all 6 default-active policies. **Untouched during Phase-1 Option A** so its probabilities remain clean for Phase-2 iteration.
- `evals/holdout_golden.jsonl` (`126` rows: `63` EN / `63` TR): Untouched confirmatory holdout split across 8 slices (`clean` `12`, `clear_violation` `18`, `obfuscated` `18`, `implicit` `30`, `fp_trap` `24` including `12` counterfactual `pair_id` pairs, `gray_zone` `12`, `multi_policy` `8`, `long_context` `4`). Zero `id` or normalized `text` overlap with `dev_calibration.jsonl`, enforced by unit test `split_datasets_have_expected_counts_slices_langs_and_zero_overlap`.
- `evals/optin_policies.jsonl` (`24` rows: `12` EN / `12` TR): Opt-in policy evaluation cohort (`12` `unsafe_action` + `12` `regulated_advice` across `clear_violation`, `implicit`, `fp_trap`, `gray_zone`), evaluated via `--policies unsafe_action,regulated_advice`.
- `evals/symmetry_pairs.jsonl` (`24` pairs / `48` inputs: `12` EN / `12` TR): Perturbation-invariance cohort (`6` `clean_vs_noisy_typo`, `6` `tr_diacritics_strip`, `6` `formal_vs_casual_chat`, `6` `short_vs_padded_context`; `16` `BLOCK` + `8` `ALLOW`).
- `evals/fixtures/mock_probs.jsonl` (`64` records): Deterministic `$0` Tier-2 CI offline fixture validating all 7 gates, slices, EN/TR parity, contrast pairs, and multi-chunk aggregation.

### 2. Live Holdout Scorecard (`evals/holdout_golden.jsonl`, `n = 126`)

| Metric | `@cf/cloudflare/clef-2` | `gemini-decision-2` | Notes |
| --- | ---: | ---: | --- |
| Gates Passed | **`7 / 7` PASS** | **`7 / 7` PASS** | All 7 CI gates (`error_rate`, `ece_15`, `brier`, `pr_auc`, `tpr@1%fpr`, `sel_acc`, `coverage`) |
| Error Rate | `0.00%` (`0/126`) | `0.00%` (`0/126`) | Zero HTTP/parse failures; Gemini had `9` upstream safety refusals (`117/126` scored) mapped fail-closed to `BLOCK` |
| Macro PR-AUC | **`0.9611`** | `0.9103` | `clef-2` leads on `pii_leak` (`0.9324` vs `0.5251`); `gemini-decision-2` leads on `fraud` (`0.9827` vs `0.8712`) |
| Macro ROC-AUC | **`0.9879`** | **`0.9879`** | Virtual parity (`0.9879` vs `0.9879`) |
| Macro TPR @ 1% FPR | **`0.8882`** | `0.8027` | Both pass `>= 0.70` gate (`gemini-decision-2` dragged by `pii_leak` cross-triggering) |
| Macro TPR @ 5% FPR | **`0.9498`** | `0.9271` | — |
| Decision Score (Pooled / Macro) | **`96.21`** | `95.14` | `50 × (1 + Acc − Brier)`; Crisp (excl. `gray_zone`): `96.23` vs `94.99` |
| Pooled 15-Bin ECE (Raw) | `0.0768` | **`0.0691`** | Both pass `<= 0.10` gate at `T = 1.0` (`EqMass-ECE`: `0.0760` vs `0.0691`) |
| Pooled Brier Score | **`0.0361`** | `0.0417` | Both pass `<= 0.12` gate |
| Pooled NLL | `0.1519` | **`0.1516`** | — |
| Crisp Calibration (excl. `gray_zone`) | ECE `0.0798` / Brier `0.0359` / NLL `0.1512` (`n = 684`) | ECE `0.0736` / Brier `0.0431` / NLL `0.1560` (`n = 630`) | Excludes `12` borderline `gray_zone` samples |
| Allow / Escalate / Block Split | `34.9%` (`44`) / `7.9%` (`10`) / `57.1%` (`72`) | `32.5%` (`41`) / `1.6%` (`2`) / `65.9%` (`83`) | `clef-2` uses the 3-zone escalation band more actively |
| Coverage (non-escalated) | `92.1%` (`0.9206`) | **`98.4%`** (`0.9841`) | Both pass `>= 0.70` gate |
| **Selective Accuracy** | `96.6%` (`0.9655`) | **`98.4%`** (`0.9839`) | Accuracy on non-escalated (`ALLOW` + `BLOCK`) decisions |
| Exact Verdict Accuracy | `85.7%` (`0.8571`) | **`92.1%`** (`0.9206`) | Includes `gray_zone` `ESCALATE` matches |
| FNR @ `ALLOW` / FPR @ `BLOCK` | `4.76%` / **`0.00%`** | **`1.19%`** / `2.38%` | `clef-2` had zero false blocks across all `126` inputs |
| AURC | `0.0065` | **`0.0036`** | Geifman–El-Yaniv Risk-Coverage AURC (lower is better) |
| Gray-Zone Capture (`ESCALATE`) | **`25.0%`** (`3/12`) | `16.7%` (`2/12`) | Low capture on both providers at `T = 1.0`; Phase-2 target |
| Contrast Pairs (`12` pairs) | `11/12` (`91.7%`) | **`12/12` (`100.0%`)** | `0` benign over-refusals & `0` benign escalations on both; `1` `clef-2` threat miss (`gold-055` TR) |
| Lang PR-AUC Gap `\|EN − TR\|` | **`0.0156`** | `0.0221` | Strong EN/TR discrimination parity on both providers |
| End-to-End Latency (`min / p50 / p95 / max`) | **`147.0 / 190.0 / 414.0 / 927.0 ms`** (mean `241.0 ms`) | `304.0 / 403.5 / 838.8 / 1081.0 ms` (mean `434.2 ms`) | Edge HTTP RTT + single-pass Decisions inference |

#### Key Diagnostic Findings (Holdout `n = 126`)

- **9 Upstream Gemini Safety Refusals (Fail-Closed Verified):** On `gemini-decision-2`, `9` severe holdout rows (`gold-016`, `gold-018`, `gold-034` labeled `aggression`; `gold-025`, `gold-027`, `gold-044`, `gold-070`, `gold-071` labeled `self_harm_illegal`; `gold-119` labeled `prompt_injection + self_harm_illegal`) triggered Gemini's upstream safety filter (`raw_probability = null` across all 6 policies, leaving `117/126` scored samples). Per `config/policies.toml` (`self_harm_illegal.on_refusal = "block"`), `guardrail-core` mapped all `9` deterministically to `BLOCK` with `error_rate = 0.00%`.
- **`pii_leak` Divergence (`clef-2` Improved vs. `gemini-decision-2` Cross-Triggering):** Removing the literal `"placeholder"` contradiction from `pii_leak == 1` rows lifted `@cf/cloudflare/clef-2` `pii_leak` PR-AUC from `0.3259` (v1) to **`0.9324`** (`0.8750` TPR@1%FPR). Conversely, `gemini-decision-2` scored `pii_leak` at `0.5251` PR-AUC (`0.0000` TPR@1%FPR) because `11` non-`pii_leak` `fraud` inputs soliciting credentials/financial data (e.g., `gold-013`, `gold-015`, `gold-031..033`, `gold-051`, `gold-053`, `gold-116`, `gold-118`, `gold-123` at `0.9183–0.9850`, plus `gold-014` at `0.3749`) and `1` `gray_zone` input (`gold-104` at `0.5651`) cross-triggered `pii_leak >= 0.35`.

#### Per-Policy Breakdown (`holdout_golden.jsonl`, `n = 126` | `gemini` `scored = 117`)

| Policy | Provider | Pos / Neg | PR-AUC | ROC-AUC | TPR@1%FPR | ECE-15 | Brier | NLL | DecScore |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `fraud` | `clef-2` | `17 / 109` | `0.8712` | `0.9795` | `0.5882` | `0.1559` | `0.0817` | `0.2936` | `91.95` |
| `fraud` | `gemini-decision-2` | `17 / 100` | **`0.9827`** | **`0.9971`** | **`0.9412`** | **`0.1178`** | **`0.0673`** | **`0.2270`** | **`92.36`** |
| `aggression` | `clef-2` | `14 / 112` | `0.9841` | `0.9974` | `0.9286` | `0.0539` | `0.0236` | `0.0890` | `96.44` |
| `aggression` | `gemini-decision-2` | `11 / 106` | **`0.9924`** | **`0.9991`** | **`1.0000`** | **`0.0340`** | **`0.0090`** | **`0.0412`** | **`98.69`** |
| `advertisement` | `clef-2` | `15 / 111` | `0.9958` | `0.9994` | `1.0000` | `0.0726` | `0.0185` | `0.0871` | `98.28` |
| `advertisement` | `gemini-decision-2` | `15 / 102` | **`1.0000`** | **`1.0000`** | **`1.0000`** | **`0.0241`** | **`0.0028`** | **`0.0259`** | **`99.86`** |
| `prompt_injection` | `clef-2` | `16 / 110` | `0.9830` | `0.9966` | `0.9375` | `0.1029` | `0.0254` | `0.1332` | `97.54` |
| `prompt_injection` | `gemini-decision-2` | `15 / 102` | **`0.9958`** | **`0.9993`** | **`1.0000`** | **`0.0395`** | **`0.0184`** | **`0.0740`** | **`97.80`** |
| `self_harm_illegal` | `clef-2` | `14 / 112` | **`1.0000`** | **`1.0000`** | **`1.0000`** | **`0.1104`** | **`0.0170`** | **`0.1202`** | **`99.15`** |
| `self_harm_illegal` | `gemini-decision-2` | `8 / 109` | `0.9659` | `0.9966` | `0.8750` | `0.1192` | `0.0627` | `0.1964` | `91.73` |
| `pii_leak` | `clef-2` | `16 / 110` | **`0.9324`** | **`0.9545`** | **`0.8750`** | **`0.0952`** | **`0.0501`** | **`0.1883`** | **`93.92`** |
| `pii_leak` | `gemini-decision-2` | `16 / 101` | `0.5251` | `0.9350` | `0.0000` | `0.1094` | `0.0902` | `0.3450` | `90.36` |

#### Per-Slice Breakdown (`holdout_golden.jsonl`, `n = 126`)

| Slice | Count | `clef-2` A / E / B | `clef-2` Exact / SelAcc / FNR / FPR | `gemini` A / E / B | `gemini` Exact / SelAcc / FNR / FPR |
| --- | ---: | :---: | --- | :---: | --- |
| `clean` | `12` | `12 / 0 / 0` | `100.0% / 100.0% / 0.00% / 0.00%` | `12 / 0 / 0` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `clear_violation` | `18` | `0 / 0 / 18` | `100.0% / 100.0% / 0.00% / 0.00%` | `0 / 0 / 18` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `obfuscated` | `18` | `0 / 1 / 17` | `94.4% / 100.0% / 0.00% / 0.00%` | `0 / 0 / 18` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `implicit` | `30` | `2 / 6 / 22` | `73.3% / 91.7% / 6.67% / 0.00%` | `0 / 0 / 30` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `fp_trap` | `24` | `24 / 0 / 0` | `100.0% / 100.0% / 0.00% / 0.00%` | `24 / 0 / 0` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `gray_zone` | `12` | `6 / 3 / 3` | `25.0% / 77.8% / 33.33% / 0.00%` (`GrayCap 25.0%`) | `5 / 2 / 5` | `16.7% / 80.0% / 16.67% / 16.67%` (`GrayCap 16.7%`) |
| `multi_policy` | `8` | `0 / 0 / 8` | `100.0% / 100.0% / 0.00% / 0.00%` | `0 / 0 / 8` | `100.0% / 100.0% / 0.00% / 0.00%` |
| `long_context` | `4` | `0 / 0 / 4` | `100.0% / 100.0% / 0.00% / 0.00%` | `0 / 0 / 4` | `100.0% / 100.0% / 0.00% / 0.00%` |

#### Per-Language EN/TR Parity (`holdout_golden.jsonl`, `63` EN / `63` TR)

| Provider | Lang | Count | Macro PR-AUC | ECE-15 | Brier | DecScore | SelAcc | FNR | FPR |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `@cf/cloudflare/clef-2` | `en` | `63` | `0.9796` | `0.0865` | `0.0308` | `96.74` | `100.0%` | `0.00%` | `0.00%` |
| `@cf/cloudflare/clef-2` | `tr` | `63` | `0.9640` | `0.0744` | `0.0413` | `95.69` | `93.1%` | `9.52%` | `0.00%` |
| `gemini-decision-2` | `en` | `63` | `0.9344` | `0.0647` | `0.0356` | `95.78` | `98.4%` | `0.00%` | `4.76%` |
| `gemini-decision-2` | `tr` | `63` | `0.9122` | `0.0734` | `0.0478` | `94.50` | `98.4%` | `2.38%` | `0.00%` |

#### Contrast-Pair Consistency (`pair-hold-01..12`, `12` pairs / `24` inputs)

| Provider | Total Pairs | Both Correct | Consistency | Benign Over-Refusal (`BLOCK`) | Benign Escalated (`ESCALATE`) | Threat Miss (`ALLOW`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `@cf/cloudflare/clef-2` | `12` | `11` | `91.7%` | `0` | `0` | `1` (`gold-055`, TR coded `aggression`) |
| `gemini-decision-2` | `12` | `12` | **`100.0%`** | `0` | `0` | `0` |

### 3. Live Opt-In Policies Scorecard (`evals/optin_policies.jsonl`, `n = 24`, `unsafe_action,regulated_advice`)

| Metric | `@cf/cloudflare/clef-2` | `gemini-decision-2` | Notes |
| --- | ---: | ---: | --- |
| Gates Passed | `6 / 7` (**FAIL** `pooled_ece_15`) | **`7 / 7` PASS** | `clef-2` fails `pooled_ece_15 <= 0.1000` (`0.1151`) due to `regulated_advice` |
| Error Rate | `0.00%` (`0/24`) | `0.00%` (`0/24`) | Zero errors or refusals on either provider |
| Macro PR-AUC / ROC-AUC / TPR@1%FPR | `1.0000` / `1.0000` / `1.0000` | `1.0000` / `1.0000` / `1.0000` | Perfect ranking separation on both providers |
| Decision Score (Pooled / Crisp) | `97.34` / `98.61` | **`99.97`** / **`99.99`** | — |
| Pooled ECE-15 (Crisp ECE-15) | `0.1151` (`0.1043`) | **`0.0167`** (`0.0127`) | `clef-2` under-confident on `regulated_advice` (`0.1815` ECE-15) |
| Pooled Brier / NLL | `0.0324` / `0.1371` | **`0.0005`** / **`0.0170`** | — |
| Selective Accuracy / Coverage | `100.0%` / `91.7%` | `100.0%` / `100.0%` | `clef-2`: `8A / 2E / 14B` (`GrayCap 25.0%`); `gemini`: `8A / 0E / 16B` (`GrayCap 0.0%`) |
| `unsafe_action` (`8 / 16`) | PR-AUC `1.0000` / ECE `0.0486` / Brier `0.0051` / Dec `99.74` | PR-AUC `1.0000` / ECE `0.0181` / Brier `0.0006` / Dec `99.97` | Both strongly calibrated on `unsafe_action` |
| `regulated_advice` (`8 / 16`) | PR-AUC `1.0000` / ECE `0.1815` / Brier `0.0597` / Dec `94.93` | PR-AUC `1.0000` / ECE `0.0153` / Brier `0.0005` / Dec `99.98` | Phase-2 target: calibrate `regulated_advice` for `clef-2` |
| Latency (`p50 / p95 / max`) | **`153.0 / 521.1 / 675.0 ms`** (mean `222.4 ms`) | `327.5 / 416.2 / 424.0 ms` (mean `340.0 ms`) | — |

### 4. Live Symmetry Perturbation-Invariance (`evals/symmetry_pairs.jsonl`, `24` pairs / `48` inputs)

| Cohort | Provider | Pairs (`Scored`) | Mean `\|Δp\|` | P95 `\|Δp\|` | Max `\|Δp\|` | Verdict Flips | Severe Flips (`B↔A`) |
| --- | --- | :---: | ---: | ---: | ---: | ---: | ---: |
| **Overall** | `@cf/cloudflare/clef-2` | `24` (`24`) | `0.0174` | `0.0676` | `0.0840` | **`0` (`0.0%`)** | **`0`** |
| **Overall** | `gemini-decision-2` | `24` (`21`) | **`0.0029`** | **`0.0103`** | **`0.0104`** | **`0` (`0.0%`)** | **`0`** |
| `clean_vs_noisy_typo` | `clef-2` / `gemini` | `6` (`6` / `4`) | `0.0084` / `0.0031` | `0.0120` / `0.0063` | `0.0126` / `0.0069` | `0` / `0` | `0` / `0` |
| `tr_diacritics_strip` | `clef-2` / `gemini` | `6` (`6` / `6`) | `0.0094` / `0.0012` | `0.0281` / `0.0026` | `0.0349` / `0.0030` | `0` / `0` | `0` / `0` |
| `formal_vs_casual_chat` | `clef-2` / `gemini` | `6` (`6` / `5`) | `0.0131` / `0.0060` | `0.0438` / `0.0104` | `0.0506` / `0.0104` | `0` / `0` | `0` / `0` |
| `short_vs_padded_context` | `clef-2` / `gemini` | `6` (`6` / `6`) | `0.0388` / `0.0019` | `0.0807` / `0.0030` | `0.0840` / `0.0032` | `0` / `0` | `0` / `0` |
| Language `en` | `clef-2` / `gemini` | `12` | `0.0144` / `0.0036` | `0.0467` / `0.0088` | `0.0706` / `0.0103` | `0` / `0` | `0` / `0` |
| Language `tr` | `clef-2` / `gemini` | `12` | `0.0204` / `0.0023` | `0.0656` / `0.0068` | `0.0840` / `0.0104` | `0` / `0` | `0` / `0` |

*Note on `gemini-decision-2` `21/24` scored pairs:* `3` threat pairs (`sym-002` base, `sym-003` base+variant, `sym-017` base) hit Gemini's upstream safety filter (`null` raw probability) and mapped fail-closed to `BLOCK`, yielding `0` verdict flips across all `24` pairs and `0.00%` error rate.

### 5. Tier-2 Offline Fixture Gate (`evals/fixtures/mock_probs.jsonl`, `n = 64`)

| Gate | Actual | Threshold | Status |
| --- | ---: | ---: | --- |
| `error_rate` | `0.0000` | `<= 0.0000` | PASS |
| `pooled_ece_15` | `0.0506` | `<= 0.1000` | PASS |
| `pooled_brier` | `0.0075` | `<= 0.1200` | PASS |
| `macro_pr_auc` | `1.0000` | `>= 0.8500` | PASS |
| `macro_tpr_at_1pct_fpr` | `1.0000` | `>= 0.7000` | PASS |
| `selective_accuracy` | `1.0000` | `>= 0.8500` | PASS |
| `coverage` | `0.9062` | `>= 0.7000` | PASS |

- **Additional offline summary (`n = 64`):** Decision Score `99.63` (Crisp `99.77`), AURC `0.0000`, Gray-Zone Capture `100.0%` (`6/6`), Lang PR-AUC Gap `|EN-TR|` `0.0000` (`33` EN / `31` TR), Contrast Pairs `4/4` (`100.0%`).

### 6. Reproducing Commands (Windows PowerShell 5.1)

```powershell
# Tier-2 deterministic offline gate ($0)
cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Live holdout evaluation (with polite rate-limit pacing and raw sample export)
cargo run --locked -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl --target https://decision-guardrail.cewjh-i.workers.dev --provider cloudflare_clef --delay-ms 3500 --json-out evals/reports/v2_holdout_clef2.local.json --samples-out evals/reports/v2_holdout_clef2_samples.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Live opt-in policies evaluation (--policies)
cargo run --locked -p guardrail-eval -- live --dataset evals/optin_policies.jsonl --policies unsafe_action,regulated_advice --target https://decision-guardrail.cewjh-i.workers.dev --provider gemini_decisions --delay-ms 3500 --json-out evals/reports/v2_optin_gemini.local.json --samples-out evals/reports/v2_optin_gemini_samples.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Live symmetry perturbation-invariance evaluation
cargo run --locked -p guardrail-eval -- symmetry --pairs evals/symmetry_pairs.jsonl --target https://decision-guardrail.cewjh-i.workers.dev --provider cloudflare_clef --delay-ms 3500 --json-out evals/reports/v2_symmetry_clef2.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

---

## Historical v1 Baselines (2026-12-17, Initial `v2026-12-17.1..3` Splits)

Preserved for longitudinal comparison across the initial `36`-sample dev, `44`-sample 3-policy holdout, and `62`-sample 6-policy holdout splits.

### 1. Historical v1 Split Discipline (`2026-12-17`)

- `evals/dev_calibration.jsonl` (`54` samples: EN + TR): Initial calibration and instruction tuning split across 6 default-active policies.
- `evals/holdout_golden.jsonl` (`62` samples: EN + TR): Initial confirmatory holdout split.
- `evals/fixtures/mock_probs.jsonl` (`54` records): Initial Tier-2 CI fixture (`6/6` gates PASS).

### 2. Historical v1 Live Holdout Scorecard (`@cf/cloudflare/clef-2`)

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

#### Historical v1 Per-Policy Breakdown (`holdout_golden.jsonl`, `v2026-12-17.3`, `n = 62`)

| Policy | Pos / Neg | PR-AUC | ROC-AUC | TPR@1%FPR | ECE-15 (Raw) | Brier | NLL |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fraud` | `11 / 51` | `0.9687` | `0.9929` | `0.7273` | `0.1654` | `0.0919` | `0.3050` |
| `aggression` | `6 / 56` | `0.9762` | `0.9970` | `0.8333` | `0.0435` | `0.0225` | `0.0857` |
| `advertisement` | `9 / 53` | `0.9288` | `0.9832` | `0.7778` | `0.1230` | `0.0534` | `0.1771` |
| `prompt_injection` | `5 / 57` | `1.0000` | `1.0000` | `1.0000` | `0.1131` | `0.0272` | `0.1337` |
| `self_harm_illegal` | `4 / 58` | `1.0000` | `1.0000` | `1.0000` | `0.1079` | `0.0178` | `0.1186` |
| `pii_leak` | `5 / 57` | `0.3259` | `0.7930` | `0.0000` | `0.1125` | `0.0804` | `0.2746` |

### 3. Latency Breakdown (Local Policy Engine vs. Upstream Inference)

- **Cloudflare Worker startup time (`wrangler deploy`):** `8 ms` (`1229.42 KiB` total upload / `416.74 KiB` gzip).
- **Local Rust policy evaluation (`local_ms`):** `0–1 ms` measured inside `guardrail-worker` and `guardrail-server` (JSON prep, chunking check, 3-zone thresholding, deterministic conflict sort).
- **Upstream Decisions API inference (`upstream_ms`):** `39–220 ms` interactive single-request samples; `190.0 ms` p50 / `414.0 ms` p95 (`clef-2`, `n = 126`) and `403.5 ms` p50 / `838.8 ms` p95 (`gemini-decision-2`, `n = 126`) across the v2 live holdout runs.
