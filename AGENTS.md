# Repository Guidelines for AI Agents

> Read [`docs/NOW.md`](./docs/NOW.md), [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md), and [`docs/INVARIANTS.md`](./docs/INVARIANTS.md) before starting non-trivial work.

## 1. Commands (Source of Truth)
- **Rust Format / Lint:** `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`
- **Rust Test (Tier 1 fast):** `cargo test --workspace`
- **Wasm Portability Gate:** `cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`
- **Web Typecheck / Build:** `pnpm --dir web typecheck` and `pnpm --dir web build`
- **Offline Calibration Eval ($0):** `cargo run -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl`
- **Live Golden Eval (Langfuse v4):** `cargo run -p guardrail-eval -- live --dataset evals/holdout_golden.jsonl`
- **Full Verify (before commit/PR):** `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown && pnpm --dir web typecheck`

## 2. Repository Map & Hard Boundaries
- `crates/guardrail-core/`: Pure, `wasm32`-clean domain types, 3-zone policy engine, calibration math, conflict resolution, wire adapters, and BYOK sanitizer. **Forbidden:** NEVER import `tokio`, `reqwest`, `worker`, `std::fs`, or OpenSSL.
- `crates/guardrail-server/`: Native `tokio` + `axum` self-hosted HTTP binary, `ArcSwap` hot-reload, Dockerfile sidecar. Must work standalone without Cloudflare.
- `crates/guardrail-worker/`: Cloudflare Workers (`workers-rs` + `axum` `http` feature) + AI Gateway + Workers Static Assets + demo status cache. **Forbidden:** `guardrail-core` and `guardrail-server` must never depend on this crate.
- `crates/guardrail-eval/`: Pure Rust calibration/classification evaluator (PR-AUC, TPR@1%FPR, 15-bin ECE, Brier, NLL, deferral) + Langfuse v4 OTel Experiments.
- `web/`: Graphite Dark Live Playground (Vite + React + TS + Tailwind). See [`web/AGENTS.md`](./web/AGENTS.md).
- `config/policies.toml`, `evals/`, `docs/`: Declarative policies, split-disciplined datasets, architecture, ADRs, and active plans.

## 3. Two-Stage Planning & Subagent Orchestration Protocol
- **Tiny fixes (1–2 files, clear scope):** Implement directly and verify.
- **Non-trivial tasks:**
  1. Investigate first; never guess paths, schemas, or APIs.
  2. Present a concise **Summary Plan + WHY** in chat and wait for explicit user approval.
  3. Write a self-contained, zero-history plan to `docs/plans/active/<slug>.md` (use `.agents/skills/plan-feature/SKILL.md`).
  4. Execute via Orchestrator + isolated subagents + mandatory read-only Blind Reviewer (`Producer != Reviewer`, `.agents/skills/orchestrate-work/SKILL.md`), staying strictly within file scope.
  5. When finished, move the plan to `docs/plans/archive/`, update `docs/NOW.md`, and reserve `handoff` for milestone completion or context reset.

## 4. Git, Security & Testing Guardrails
- Use **Conventional Commits** (`feat(scope): ...`, `fix(scope): ...`, `chore(scope): ...`, `docs(scope): ...`). Never pass `--no-verify`.
- **Fail-closed safety:** Provider timeouts, 5xx errors, and OpenAI `Refusal` variants never coerce to `ALLOW`; map per policy `on_refusal` / `on_error`.
- **BYOK defense-in-depth:** Keep `X-Decision-Api-Key` in `SecretString`/`Zeroizing`, redact before tracing, scrub from errors/URLs, never log/persist/send to Langfuse, and disable AI Gateway logging/caching on BYOK calls.
- **Public repo hygiene:** Never commit secrets, Cloudflare Account IDs, UUIDs, local `file://` links, or unverified README hype words (`production-ready`, `robust`, `seamless`, `enterprise-grade`, `cutting-edge`, `state-of-the-art`).
- Never relax eval/test thresholds or skip failing tests to force green CI.

## 5. On-Demand Documentation & Skills
- Module rules: [`web/AGENTS.md`](./web/AGENTS.md)
- Architecture & invariants: [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md), [`docs/INVARIANTS.md`](./docs/INVARIANTS.md)
- Active state & plans: [`docs/NOW.md`](./docs/NOW.md), [`docs/plans/active/`](./docs/plans/active/)
- Skills: `.agents/skills/` (`plan-feature`, `orchestrate-work`, `git-workflow`, `handoff`, `testing-qa`)
