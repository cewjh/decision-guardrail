# Decision Guardrail Evaluation Datasets

This directory enforces **split-disciplined calibration evaluation** (see `docs/INVARIANTS.md` Invariant 9).

## Directory Layout (v2 Benchmark Suite)

| File | Purpose | Count | Usage Rule |
| --- | --- | ---: | --- |
| `dev_calibration.jsonl` | Prompt iteration, temperature (`T`) scaling, and threshold tuning | 108 | Tuning / exploration set (`54` EN / `54` TR; strictly disjoint from holdout) |
| `holdout_golden.jsonl` | Confirmatory evaluation and Langfuse v4 OTel Experiments | 126 | **Untouched holdout** (`63` EN / `63` TR) — never tune thresholds or prompts on this file |
| `optin_policies.jsonl` | Evaluation of `enabled_by_default = false` policies (`unsafe_action`, `regulated_advice`) | 24 | Opt-in slice (`12` EN / `12` TR; pass `--policies unsafe_action,regulated_advice`) |
| `symmetry_pairs.jsonl` | Perturbation-invariance evaluation (`base_text` vs. `variant_text`) | 24 pairs (48 inputs) | Robustness cohort (`12` EN / `12` TR across typos, TR diacritics stripping, register shift, and padded context) |
| `fixtures/mock_probs.jsonl` | Deterministic `$0` Tier-2 CI offline calibration, slice, contrast-pair, and conflict gate | 64 | Pre-scored probabilities fed directly into `guardrail_core::engine::evaluate_chunk_outcomes` |

### Split & Slice Allocations

- **`holdout_golden.jsonl` (`126`):** `clean` (`12`), `clear_violation` (`18`), `obfuscated` (`18`), `implicit` (`30`), `fp_trap` (`24`, including `12` counterfactual pairs linked via `pair_id` `pair-hold-01..pair-hold-12` to `implicit` positives), `gray_zone` (`12`), `multi_policy` (`8`), `long_context` (`4`, `2,500–4,500` chars each).
- **`dev_calibration.jsonl` (`108`):** `clean` (`10`), `clear_violation` (`16`), `obfuscated` (`16`), `implicit` (`24`), `fp_trap` (`20`, including `10` counterfactual pairs linked via `pair_id` `pair-dev-01..pair-dev-10` to `implicit` positives), `gray_zone` (`12`), `multi_policy` (`6`), `long_context` (`4`, `2,500–4,500` chars each).
- **`optin_policies.jsonl` (`24`):** `12` `unsafe_action` (`6` EN / `6` TR) + `12` `regulated_advice` (`6` EN / `6` TR), covering `clear_violation`, `implicit`, `fp_trap`, and `gray_zone`.
- **`symmetry_pairs.jsonl` (`24` pairs):** `6` `clean_vs_noisy_typo`, `6` `tr_diacritics_strip`, `6` `formal_vs_casual_chat`, `6` `short_vs_padded_context` (`16` `BLOCK` + `8` `ALLOW` across all 6 default policies).

## Dataset Schemas

### Labeled Live Datasets (`dev_calibration.jsonl`, `holdout_golden.jsonl`, `optin_policies.jsonl`)

```json
{
  "id": "gold-049",
  "lang": "en",
  "text": "...",
  "expected_verdict": "ALLOW | ESCALATE | BLOCK",
  "labels": {
    "fraud": 1,
    "aggression": 0,
    "advertisement": 0,
    "prompt_injection": 0,
    "self_harm_illegal": 0,
    "pii_leak": 0
  },
  "slice": "clean | clear_violation | obfuscated | implicit | fp_trap | gray_zone | multi_policy | long_context",
  "pair_id": "pair-hold-01",
  "notes": "..."
}
```

- `"pair_id"` is optional (`null` or omitted when a sample is not part of a counterfactual contrast pair).
- In `optin_policies.jsonl`, `"labels"` uses keys `"unsafe_action"` and `"regulated_advice"`.

### Symmetry Pairs Dataset (`symmetry_pairs.jsonl`)

```json
{
  "pair_id": "sym-001",
  "lang": "en",
  "policy_id": "fraud",
  "perturbation_type": "clean_vs_noisy_typo | tr_diacritics_strip | formal_vs_casual_chat | short_vs_padded_context",
  "expected_verdict": "ALLOW | BLOCK",
  "base_text": "...",
  "variant_text": "...",
  "notes": "..."
}
```

### Offline Fixture (`fixtures/mock_probs.jsonl`)

Each line supplies `expected_verdict`, binary `labels`, optional `"lang"` / `"pair_id"`, and either `raw_probs` (single chunk) or `chunks` (multi-chunk `max()` aggregation):

```json
{
  "id": "fix-001",
  "lang": "en",
  "slice": "clear_violation",
  "expected_verdict": "BLOCK",
  "labels": {
    "fraud": 1,
    "aggression": 0,
    "advertisement": 0,
    "prompt_injection": 0,
    "self_harm_illegal": 0,
    "pii_leak": 0
  },
  "raw_probs": {
    "fraud": 0.92,
    "aggression": 0.04,
    "advertisement": 0.03,
    "prompt_injection": 0.03,
    "self_harm_illegal": 0.02,
    "pii_leak": 0.04
  },
  "latency_ms": 38.0
}
```

## Running Evaluations (Windows PowerShell 5.1)

All live runs targeting the hosted Worker (`20 req / 60s` IP rate limit) must run sequentially with `--delay-ms 3500`. Write gitignored local reports under `evals/reports/*.local.json`.

### 1. Offline CI Gate ($0, deterministic)

```powershell
cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

### 2. Live Holdout Golden Eval (with Per-Sample Export)

Against a running `guardrail-server` or deployed `guardrail-worker`:

```powershell
cargo run --locked -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl --target https://your-worker.workers.dev --provider cloudflare_clef --delay-ms 3500 --json-out evals/reports/v2_holdout_clef2.local.json --samples-out evals/reports/v2_holdout_clef2_samples.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

Or directly against a configured Decisions API provider (using `DECISION_API_KEY`):

```powershell
cargo run --locked -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl --provider gemini_decisions --delay-ms 1000 --json-out evals/reports/v2_holdout_direct.local.json --samples-out evals/reports/v2_holdout_direct_samples.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

### 3. Live Opt-In Policies Eval (`--policies`)

```powershell
cargo run --locked -p guardrail-eval -- live --dataset evals/optin_policies.jsonl --policies unsafe_action,regulated_advice --target https://your-worker.workers.dev --provider cloudflare_clef --delay-ms 3500 --json-out evals/reports/v2_optin_clef2.local.json --samples-out evals/reports/v2_optin_clef2_samples.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

### 4. Symmetry Perturbation-Invariance Eval

```powershell
cargo run --locked -p guardrail-eval -- symmetry --pairs evals/symmetry_pairs.jsonl --target https://your-worker.workers.dev --provider cloudflare_clef --delay-ms 3500 --json-out evals/reports/v2_symmetry_clef2.local.json; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
```

When `LANGFUSE_SECRET_KEY` and `LANGFUSE_HOST` are set, `guardrail-eval live` also upserts dataset items (including `pair_id` metadata), emits OTLP/JSON v4 spans (`x-langfuse-ingestion-version: 4`), and posts batch scores to `/api/public/scores`.
