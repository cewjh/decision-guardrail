# Expand Clef-2 Policies, Multilingual Segmented Presets, Evals & Tests

## Objective
Expand the declarative policy bundle in `config/policies.toml` from 3 to 8 policies aligned with `@cf/cloudflare/clef-2` strengths (`prompt_injection`, `self_harm_illegal`, `pii_leak` enabled by default; `unsafe_action`, `regulated_advice` opt-in), update the offline mock provider and Rust test suite, expand offline calibration fixtures and EN/TR evaluation datasets, and upgrade the Playground preset bar to a compact EN/TR segmented control with progressive disclosure and opt-in auto-activation.

## Non-Goals
- Do not modify `guardrail-core` real provider wire protocols (`gemini.rs`, `openai.rs`, `system_one.rs`, `gateway.rs`) or add regex/keyword classifiers to live inference paths.
- Do not relax any calibration or CI evaluation gate thresholds (`max_ece`, `max_brier`, `min_pr_auc`, `min_tpr_at_1pct_fpr`, `min_selective_accuracy`, `max_error_rate`).
- Do not install new npm/Cargo dependencies.
- Do not deploy to Cloudflare Workers or alter `wrangler.toml`.

## Environment & Locked Decisions
- **Policy Bundle (`v2026-12-17.3`):** Keep `[engine]` and existing 3 policies (`fraud`, `aggression`, `advertisement`) at indices 0, 1, 2; append 5 policies (`prompt_injection`, `self_harm_illegal`, `pii_leak`, `unsafe_action`, `regulated_advice`) for 8 total (6 `enabled_by_default = true`, 2 `enabled_by_default = false`).
- **UI/UX Contract (`web/AGENTS.md`):** Graphite Dark palette (`#09090B` / `#111114` / `#18181B` / `#27272A`), `IBM Plex Sans` + `JetBrains Mono`, Phosphor `weight="regular"` SVG icons, zero flags/emojis, zero gradients/shadows, collapsed Developer Drawer by default, English UI chrome with native-script segmented language toggle (`English` / `Türkçe`) for presets, and 5 primary + 4 collapsible secondary presets per language.
- **Public Hygiene (`docs/INVARIANTS.md`):** All PII/secret test strings must use clearly synthetic placeholders (e.g., `api_key=demo_key_placeholder_9981`), never strings matching real vendor key prefixes/lengths.

## Ruled Out
- Adding a live hallucination/RAGTruth policy (low benchmark margin relative to Clef-2 strengths).
- Rendering all 18 EN+TR presets simultaneously in a flat grid or using country flags in the language switcher.
- Firing `/v1/evaluate` automatically when switching the preset language tab.

## Strict File Scope
- **WP-1 (`rust-dev`):**
  - `config/policies.toml`
  - `crates/guardrail-core/src/config.rs`
  - `crates/guardrail-core/src/providers/mock.rs`
  - `crates/guardrail-core/src/providers/openai.rs`
  - `crates/guardrail-server/src/app.rs`
  - `crates/guardrail-server/src/config_reload.rs`
  - `crates/guardrail-worker/src/lib.rs`
- **WP-2 (`eval-dev`):**
  - `evals/fixtures/mock_probs.jsonl`
  - `evals/dev_calibration.jsonl`
  - `evals/holdout_golden.jsonl`
  - `evals/README.md`
- **WP-3 (`web-dev`):**
  - `web/src/types.ts`
  - `web/src/lib/presets.ts`
  - `web/src/App.tsx`
  - `web/src/components/InputPanel.tsx`
  - `web/src/lib/whatIf.test.ts`
  - `web/e2e/playground.spec.ts`
  - `web/AGENTS.md`
- **WP-4 (`rust-test-sync`):**
  - `crates/guardrail-core/src/engine.rs`
  - `crates/guardrail-core/src/telemetry.rs`
  - `crates/guardrail-server/src/telemetry.rs`
  - `crates/guardrail-eval/src/main.rs`
  - `crates/guardrail-eval/src/langfuse_exp.rs`

## Atomic Commit Checklist & Proof Commands
- [x] **Commit 1 — `feat(policies): expand clef-2 bundle to 8 policies with mock profiles and tests`**
  - Files: WP-1 file scope + `crates/guardrail-core/src/engine.rs`, `crates/guardrail-core/src/telemetry.rs`, `crates/guardrail-server/src/telemetry.rs`
  - Proof: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`
- [x] **Commit 2 — `test(evals): expand offline fixtures and EN/TR datasets for new policies`**
  - Files: WP-2 file scope + `crates/guardrail-eval/src/main.rs`, `crates/guardrail-eval/src/langfuse_exp.rs`
  - Proof: `cargo run -p guardrail-eval -- offline --fixtures evals/fixtures/mock_probs.jsonl` (6/6 gates PASS)
- [x] **Commit 3 — `feat(web): add EN/TR segmented collapsible presets and opt-in policy auto-enable`**
  - Files: WP-3 file scope
  - Proof: `pnpm --dir web typecheck && pnpm --dir web test && pnpm --dir web build` and Playwright E2E `pnpm --dir web test:e2e` against local `guardrail-server` (`PROVIDER=mock`)
- [x] **Commit 4 — `docs(plans): archive expand-clef2-policies plan and update NOW.md`**
  - Files: `docs/plans/archive/expand-clef2-policies.md`, `docs/NOW.md`
  - Proof: Final read-only Release Audit `PASS` + clean `git status` + `git push origin main`

## Pitfalls
- **UTF-8 Turkish Lowercasing in Mock Provider:** Use `input.to_lowercase()` rather than `to_ascii_lowercase()` so `İ`, `Ş`, `Ğ`, `Ü`, `Ö`, `Ç` normalize cleanly for Turkish mock triggers.
- **Cross-Triggering in Mock Presets:** Ensure `tr-fraud` omits `"tc kimlik"` / `"iban"` and `en-fraud` omits `api_key=` / `iban` so each preset triggers its target policy cleanly.
- **Secret Scanning False Positives:** Never place `sk_live_<24+>` or `ghp_<36+>` formatted strings in presets, evals, or tests; use `api_key=demo_key_placeholder_9981` and dummy IBAN/test card patterns.
- **Opt-In State Race in React:** Pass merged `nextPolicyIds` directly into `buildPayload` and `runEvaluation` when clicking an opt-in preset instead of waiting for `setSelectedPolicyIds` state flush.
- **Dynamic Track Assertions in Playwright:** Iterate `evalJson.policies` (active policies for that request) instead of assuming all 8 policies are evaluated when opt-in policies are unchecked.

## Orchestration Checkpoints
- **After WP-1, WP-2, WP-3:** Run independent read-only `blind-reviewer` (`Producer != Reviewer`) per WP; if `BLOCKED (FAIL)`, run Fix Implementer + Blind Re-Review until `PASS`.
- **Before Commit/Push:** Run full Tier-1, Tier-2, and local Playwright E2E verification, then read-only Final Release Audit (`PASS`).
