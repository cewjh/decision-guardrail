---
name: git-workflow
description: Branching, Conventional Commits, pre-commit hygiene checks, and plan progress tracking.
---

# Git Workflow

1. Keep commits atomic and independently verifiable using Conventional Commits:
   - `feat(scope): ...`, `fix(scope): ...`, `chore(scope): ...`, `docs(scope): ...`, `test(scope): ...`, `refactor(scope): ...`.
2. Before every commit:
   - Inspect `git status` and `git diff --cached` for secrets, Cloudflare Account IDs/UUIDs, local `file://` links, `.gitignore` violations, or unrelated edits.
   - Run Tier-1 verification (`cargo fmt --all -- --check`, `cargo test --workspace`, `pnpm --dir web typecheck`).
   - Never pass `--no-verify`.
3. After each commit, check off `[x]` on the corresponding item in `docs/plans/active/<slug>.md`.
