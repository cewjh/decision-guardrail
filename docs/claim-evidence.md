# Claim–Evidence Map

Every technical and quantitative claim in `README.md` maps directly to a verifiable file, test, or observed output in this repository.

| Claim | Source / Proof |
| --- | --- |
| Live playground at `https://decision-guardrail.cewjh-i.workers.dev` with zero-account access | Deployed via `wrangler.toml`; Playwright E2E (`web/e2e/playground.spec.ts`) + live browser inspection (`0` console/HTTP errors). |
| `guardrail-core` compiles to `wasm32-unknown-unknown` with zero I/O or OpenSSL | `crates/guardrail-core/Cargo.toml`, `cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`. |
| `8 ms` Worker startup, `1229.42 KiB` upload (`416.74 KiB` gzip) | Observed `wrangler deploy` output (`v2026-12-17.3`); `wrangler.toml`. |
| Local Rust gate overhead `0–1 ms`; live `@cf/cloudflare/clef-2` holdout `p50 205.5 ms` / `p95 375.0 ms` | Observed `/v1/evaluate` responses and `guardrail-eval` live run (`docs/BENCHMARKS.md`). |
| Live 62-sample EN+TR `holdout_golden.jsonl` (`v2026-12-17.3`, 6 active policies): `0.8666` Macro PR-AUC, `0.9610` ROC-AUC, `0.7231` TPR@1%FPR, `94.4%` selective accuracy (`87.1%` coverage, `7.50%` FNR@Allow, `0.00%` FPR@Block), `0.0927` raw 15-bin ECE, `0.0489` Brier (`6/6` gates PASS) | `cargo run --locked -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl` (`docs/BENCHMARKS.md`). |
| Offline Tier-2 fixture gate (`n = 54`, `6/6` PASS): `1.0000` PR-AUC, `0.0517` ECE-15, `0.0082` Brier | `cargo run --locked -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl`. |
| Fail-closed `Refusal` and error mapping (never coerces to `ALLOW`) | `crates/guardrail-core/src/providers/openai.rs`, `crates/guardrail-core/src/engine.rs`, tests `refusal_variant_never_coerces_to_zero`, `provider_failure_is_fail_closed`. |
| Defense-in-depth BYOK handling & SSRF prevention | `crates/guardrail-core/src/security.rs`, `crates/guardrail-server/src/app.rs`, `crates/guardrail-worker/src/gateway.rs`, `docs/THREAT_MODEL.md`. |
| Async Langfuse v4.100.0 OTLP/JSON (`x-langfuse-ingestion-version: 4`) + batch Scores + Experiments | `crates/guardrail-core/src/telemetry.rs`, `crates/guardrail-worker/src/telemetry.rs`, `crates/guardrail-eval/src/langfuse_exp.rs`. |
| Workspace unit/integration tests (`70/70` Rust, `12/12` Vitest, live Playwright E2E) | `cargo test --workspace`, `pnpm --dir web test`, `pnpm --dir web test:e2e`. |
