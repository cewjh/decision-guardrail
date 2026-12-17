---
name: orchestrate-work
description: Orchestrate planned tasks, multi-stage workflows, and audits using isolated subagents and a mandatory read-only Blind Reviewer.
---

# Orchestrate Work

## Core Decision Principles
1. **Noise Isolation (Context Hygiene):** Delegate broad codebase/web exploration, heavy code/asset production, verbose build/test logs, and live browser QA to isolated subagents so intermediate noise is discarded on exit.
2. **Producer != Reviewer (Zero Bias):** Every non-trivial Work Package (WP) **and every remediation fix pass** (even 1-2 files triggered by a review finding) MUST be audited by an independent `read-only` Blind Reviewer (`EnableWriteTools: false`). On `VERDICT: BLOCKED (FAIL)`, loop **`Fix (Implementer subagent) -> Re-Review (Blind Reviewer)`** until `VERDICT: PASS`.
3. **Coordination & Cost Balance:** Keep planning, architectural judgment, task decomposition, synthesis, release execution, and user alignment in the **Orchestrator**. Execute standalone tiny `1-2` file fixes directly without subagent overhead.

## Execution Lifecycle
1. **Research Briefing:** For open questions, treat named options as starting points, demand dated sources, challenge assumptions, and require an "Unexpected Findings" section. For locked decisions, scope research narrowly.
2. **Dev (Work Packages):** Parallelize independent WPs with strictly disjoint file ownership; sequence dependent WPs. Include exact paths, contracts, and proof commands in every subagent brief (subagents start with zero chat history).
3. **Blind Review & Fix Loop:** Run a `read-only` Blind Reviewer after each WP (`VERDICT: PASS` or `BLOCKED (FAIL)` with `BLOCKER / MAJOR / MINOR`). Route blockers to a Fix Implementer subagent, then re-verify with Blind Reviewer until `PASS`.
4. **Final Release Audit & Atomic Live Ship:** Pass full Tier-1/Tier-2 deterministic gates and a read-only Final Release Audit (`PASS`), deploy Cloudflare Worker + Static Assets + AI Gateway atomically, and verify live via `browser` subagent (`0` HTTP `>=400`, `0` console errors) and live `guardrail-eval` -> Langfuse v4 Experiment.
