---
name: handoff
description: Persist workspace state at milestone completion or context reset so a fresh session can resume cleanly.
---

# Handoff

Use at milestone completion, context rot, or external blockers:
1. Update `docs/NOW.md` (strictly `< 60` lines and `< 5 KB`): update date, current milestone, ordered next steps, locked decisions, and any open questions in full (zero backward chat references).
2. Update checkboxes and `Ruled Out` entries in `docs/plans/active/<slug>.md`. Move completed plans to `docs/plans/archive/<slug>.md`.
3. Update `docs/ARCHITECTURE.md` or `AGENTS.md` only if lasting boundaries or commands changed.
4. Commit verified work cleanly and provide a concise 2-3 line starter prompt for the next session.
