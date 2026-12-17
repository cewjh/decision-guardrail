# Claim–Evidence Map

Every technical and quantitative claim in `README.md` maps directly to a verifiable file, test, or observed output in this repository.

| Claim | Source / Proof |
| --- | --- |
| Live playground at `https://decision-guardrail.cewjh-i.workers.dev` with zero-account access | Deployed via `wrangler.toml`; Playwright E2E (`web/e2e/playground.spec.ts`) + live browser inspection (`0` console/HTTP errors). |
| `guardrail-core` compiles to `wasm32-unknown-unknown` with zero I/O or OpenSSL | `crates/guardrail-core/Cargo.toml`, `cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`. |
| `6 ms` Worker startup, `1212.67 KiB` upload (`409.27 KiB` gzip) | Observed `wrangler deploy` output; `wrangler.toml`. |
| Local Rust gate overhead `0–1 ms`; live `@cf/cloudflare/clef-2` holdout `p50 193.0 ms` / `p95 425.6 ms` | Observed `/v1/evaluate` responses and `guardrail-eval` live run (`docs/BENCHMARKS.md`). |
| Live 44-sample EN+TR `holdout_golden.jsonl` (`v2026-12-17.2`): `0.9640` Macro PR-AUC, `0.9881` ROC-AUC, `0.8401` TPR@1%FPR, `97.4%` selective accuracy (`86.4%` coverage, `3.85%` FNR@Allow, `0.00%` FPR@Block), `0.0917` raw 15-bin ECE, `0.0729` Brier (`6/6` gates PASS) | `cargo run --locked -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl` (`docs/BENCHMARKS.md`). |
| Offline Tier-2 fixture gate (`6/6` PASS): `1.0000` PR-AUC, `0.0792` ECE-15, `0.0151` Brier | `cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl`. |
| Fail-closed `Refusal` and error mapping (never coerces to `ALLOW`) | `crates/guardrail-core/src/providers/openai.rs`, `crates/guardrail-core/src/engine.rs`, tests `refusal_variant_never_coerces_to_zero`, `provider_failure_is_fail_closed`. |
| Defense-in-depth BYOK handling & SSRF prevention | `crates/guardrail-core/src/security.rs`, `crates/guardrail-server/src/app.rs`, `crates/guardrail-worker/src/gateway.rs`, `docs/THREAT_MODEL.md`. |
| Async Langfuse v4.100.0 OTLP/JSON (`x-langfuse-ingestion-version: 4`) + batch Scores + Experiments | `crates/guardrail-core/src/telemetry.rs`, `crates/guardrail-worker/src/telemetry.rs`, `crates/guardrail-eval/src/langfuse_exp.rs`. |
| Workspace unit/integration tests (`70/70` Rust, `9/9` Vitest, Playwright E2E) | `cargo test --workspace -- --list` / `cargo test --workspace`, `pnpm --dir web test`, `pnpm --dir web test:e2e`. |
