# ADR-001: Dual-Target `wasm32`-Clean Rust Workspace

- **Status:** Accepted (2026-12-17)

## Context
The project must function both as a standalone, self-hosted HTTP sidecar (`Docker` / `tokio` / `axum`) without cloud lock-in and as a hosted zero-cold-start public playground on a Cloudflare Workers Free account (where Cloudflare Containers are unavailable and `tokio`/`std::fs`/OpenSSL cannot run).

## Decision
Isolate all policy parsing, calibration math, chunk aggregation, conflict precedence, BYOK sanitization, Langfuse OTLP payload construction, and wire-protocol adapters (`SystemOne` / `CloudflareClef`, `GeminiDecisions`, `OpenaiDecisions`, `Mock`) inside a zero-I/O `guardrail-core` crate that compiles cleanly to `wasm32-unknown-unknown`. Keep `guardrail-server` (native `tokio`/`axum`/`ArcSwap`) and `guardrail-worker` (`workers-rs` + Static Assets) as thin transport shells.

## Alternatives Considered
- **Cloudflare Containers (`axum` Docker image):** Rejected for hosted demo because Containers require Workers Paid ($5/mo) and incur 1–3s cold starts vs 6 ms startup on Workers Free.
- **Separate TypeScript/Worker implementation:** Rejected because duplicating policy, calibration, and wire logic across Rust and TypeScript causes semantic drift.

## Consequences
- Every commit verifies `cargo check -p guardrail-core -p guardrail-worker --target wasm32-unknown-unknown`.
- `guardrail-core` accepts injected timestamps rather than calling `std::time::Instant`.
