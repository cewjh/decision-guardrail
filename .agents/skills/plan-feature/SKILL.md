---
name: plan-feature
description: Plan any non-trivial feature, module, or refactor using the mandatory two-stage alignment protocol.
---

# Plan Feature

1. **Investigate First (Zero Assumptions):**
   - Handle `1-2` quick targeted file reads directly.
   - Delegate broad multi-file, external API, or documentation exploration to a `read-only` research subagent so Orchestrator context stays clean.
2. **Summary Plan (Chat Alignment):**
   - Present diagnosis, **WHY** each choice was made, explicit non-goals, and concrete options to the user. Wait for explicit approval before writing full code.
3. **Zero-History Active Plan (`docs/plans/active/<slug>.md`):**
   - Write a completely self-contained plan (Objective, Non-Goals, Environment & Locked Decisions, Ruled Out, Strict File Scope, Exact Contracts/Schemas, Atomic `[ ]` Commits with Proof Commands, Pitfalls, Orchestration Checkpoints).
   - Never use backward chat references ("as discussed", "previously agreed").
4. **Execute & Archive:**
   - Execute via `.agents/skills/orchestrate-work/SKILL.md`.
   - When all commits and verifications pass, move the plan to `docs/plans/archive/<slug>.md` and update `docs/NOW.md`.
