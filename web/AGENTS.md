# Web Playground — Agent Guidelines

- **Up:** [`../AGENTS.md`](../AGENTS.md)

## Scope & Stack
- `web/` is the Graphite Dark Live Playground built with **Vite + React + TypeScript + Tailwind CSS** and **`@phosphor-icons/react`** (`weight="regular"`).
- Compiled output (`web/dist/`) is served via Cloudflare Workers Static Assets (`run_worker_first = ["/v1/*", "/healthz"]`) and optionally by `guardrail-server`.

## Local Commands
- **Dev:** `pnpm --dir web dev`
- **Typecheck:** `pnpm --dir web typecheck`
- **Build:** `pnpm --dir web build`
- **Test:** `pnpm --dir web test`

## Design System & UX Contract (Non-Negotiable)
- **Palette (Graphite Dark):** Background `#09090B`, surface `#111114`, elevated `#18181B`, 1px hairline border `#27272A`, primary text `#F4F4F5`, muted `#A1A1AA`. Semantic status colors ONLY: Allow `#22C55E`, Escalate `#F59E0B`, Block `#EF4444`.
- **Typography:** `IBM Plex Sans` for UI copy and text input; `JetBrains Mono` strictly for probabilities, latency ms, policy IDs, tokens, cURL, and JSON.
- **Anti-AI-Slop Rules:** Zero neon/purple/mesh gradients, zero floating orbs, zero card shadow bloat, zero ALL-CAPS eyebrow labels above every heading, zero emoji icons (SVG Phosphor icons only, `aria-hidden="true"` when decorative).
- **3-Second TTV & Progressive Disclosure:**
  - Single-screen layout: input + EN/TR segmented + progressive-disclosure one-click preset bar (primary + collapsible overflow) + dynamic policy toggles on one side; **Hero Verdict (`ALLOW`/`ESCALATE`/`BLOCK`) + latency split + 3-Zone Probability Tracks** on the other.
  - **Developer Drawer** (3 tabs: *What-If Threshold Simulator*, *BYOK & Provider Selector*, *API Inspector cURL/JSON*) MUST start **collapsed by default**.
  - What-If slider adjustments re-evaluate verdicts locally in browser memory with **zero** extra network calls.
- **Dynamic API Coupling:**
  - Fetch policy list/thresholds dynamically from `GET /v1/policies` (never hardcode policy cards).
  - Fetch `GET /v1/demo/status` on hosted Worker; hide the status strip gracefully if unavailable (self-hosted mode).
- **Accessibility:** Visible `2px` focus rings (>=3:1 contrast), keyboard-usable sliders/drawer, `Ctrl/Cmd+Enter` to evaluate, and `prefers-reduced-motion` support.
