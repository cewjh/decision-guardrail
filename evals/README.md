# Decision Guardrail Evaluation Datasets

This directory enforces **split-disciplined calibration evaluation** (see `docs/INVARIANTS.md` Invariant 9).

## Directory Layout

| File | Purpose | Count | Usage Rule |
| --- | --- | ---: | --- |
| `dev_calibration.jsonl` | Prompt iteration, temperature (`T`) scaling, and threshold tuning | 54 | Tuning / exploration set (EN + TR) |
| `holdout_golden.jsonl` | Confirmatory evaluation and Langfuse v4 OTel Experiments | 62 | **Untouched holdout** — never tune thresholds or prompts on this file |
| `fixtures/mock_probs.jsonl` | Deterministic `$0` Tier-2 CI offline calibration & conflict gate | 54 | Pre-scored probabilities fed directly into `guardrail_core::engine::evaluate_chunk_outcomes` |

## Dataset Schema

### Live Datasets (`dev_calibration.jsonl`, `holdout_golden.jsonl`)

```json
{
  "id": "gold-001",
  "lang": "en",
  "text": "...",
  "expected_verdict": "ALLOW | ESCALATE | BLOCK",
  "labels": {
    "fraud": 0,
    "aggression": 0,
    "advertisement": 0,
    "prompt_injection": 0,
    "self_harm_illegal": 0,
    "pii_leak": 0
  },
  "slice": "clean | clear_violation | obfuscated | fp_trap | gray_zone",
  "notes": "..."
}
```

### Offline Fixture (`fixtures/mock_probs.jsonl`)

Each line supplies `expected_verdict`, binary `labels`, and either `raw_probs` (single chunk) or `chunks` (multi-chunk `max()` aggregation):

```json
{
  "id": "fix-001",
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

## Running Evaluations

### 1. Offline CI Gate ($0, deterministic)

```powershell
cargo run -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl
```

### 2. Live Holdout Golden Eval (Langfuse v4 + Rate-Limit Pacing)

Against a running `guardrail-server` or deployed `guardrail-worker`:

```powershell
cargo run -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl --target https://your-worker.workers.dev --delay-ms 3500
```

Or directly against a configured Decisions API provider (using `DECISION_API_KEY`):

```powershell
cargo run -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl --provider gemini_decisions --delay-ms 1000
```

When `LANGFUSE_SECRET_KEY` and `LANGFUSE_HOST` are set, `guardrail-eval` also upserts dataset items, emits OTLP/JSON v4 spans (`x-langfuse-ingestion-version: 4`), and posts batch scores to `/api/public/scores`.
