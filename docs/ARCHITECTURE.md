# Architecture — Decision Guardrail

## 1. Dual-Target System Topology

`guardrail-core` holds all domain, policy, wire-adapter, calibration, and BYOK sanitization logic with zero I/O or runtime lock-in, enabling both a standalone native self-hosted binary (`guardrail-server`) and a zero-cold-start Cloudflare Workers Free demo deployment (`guardrail-worker` + Static Assets).

```mermaid
flowchart LR
  subgraph SelfHosted["Self-Hosted Path (Docker / Native Binary)"]
    C1[Client App] --> GS["guardrail-server (Axum + Tokio + ArcSwap)"]
    GS --> GC1["guardrail-core (Engine + Adapters)"]
    GC1 --> UP1["Upstream Decisions API (Gemini / OpenAI / System One / local sys1)"]
    GS -. "async OTLP/JSON + Scores" .-> LF1["Langfuse v4"]
  end

  subgraph HostedDemo["Hosted Demo Path (Cloudflare Workers Free)"]
    BR["Browser (Graphite Dark Playground)"] --> CF["guardrail-worker + Static Assets + RateLimiter"]
    CF --> GC2["guardrail-core (wasm32-clean)"]
    GC2 --> AIGW["Cloudflare AI Gateway"]
    AIGW -- "Default Demo" --> CLEF["Workers AI @cf/cloudflare/clef-2"]
    AIGW -- "BYOK (skip-cache, no payload log)" --> UP2["User-Selected Provider"]
    CF -. "wait_until OTLP/JSON + Scores" .-> LF2["Langfuse v4"]
  end
```

## 2. Evaluation Request Lifecycle (`POST /v1/evaluate`)

```mermaid
sequenceDiagram
  participant Client
  participant Edge as Server / Worker
  participant Core as guardrail-core
  participant Provider as Decisions Provider
  participant Langfuse as Langfuse v4 (Async)

  Client->>Edge: POST /v1/evaluate (+ optional X-Decision-Api-Key)
  Edge->>Edge: Rate-limit check & outermost header redaction
  Edge->>Core: Build single-pass batch request (or chunk if >24k chars)
  Core->>Provider: 1 HTTP call for all active predicates
  Provider-->>Core: Calibrated probabilities / Refusal / Usage
  Core->>Core: Post-hoc temperature scaling + 3-zone thresholds + deterministic conflict rank
  Core-->>Edge: EvaluationResult (ALLOW / ESCALATE / BLOCK + per-policy breakdown)
  Edge-->>Client: 200 JSON (verdict, winning_policy, scores, local_ms, upstream_ms)
  Edge--)Langfuse: Out-of-band OTLP/JSON trace + batch Scores (zero BYOK keys)
```

## 3. Crate Dependency Boundaries

```
guardrail-core   (serde, thiserror, secrecy, zeroize — wasm32-clean, zero I/O)
  ├── guardrail-server  (tokio, axum, reqwest, arc-swap, notify, tracing)
  ├── guardrail-worker  (worker, axum[http-only], serde_json)
  └── guardrail-eval    (tokio, reqwest, serde_json — offline + live Langfuse OTel Experiments)
```

- `guardrail-core` never depends on `tokio`, `reqwest`, `worker`, `std::fs`, or OpenSSL.
- `guardrail-server` never depends on Cloudflare bindings or `guardrail-worker`.

## 4. Tiered Caching Strategy & TTL Matrix

Live evaluation stays fresh where low-latency accuracy matters, while heavier or slow-changing metadata endpoints use explicit TTL caching:

| Surface / Endpoint | Cache Strategy | TTL | Rationale & Bypass Rules |
|---|---|---|---|
| `POST /v1/evaluate` (Default Demo) | Live by default; optional AI Gateway exact-match cache (`cf-aig-cache-ttl`) for identical preset queries | `0s` default (`60s–300s` optional on demo) | Bypassed via `bypass_cache: true` in request; **strictly disabled** (`cf-aig-skip-cache: true`) whenever `X-Decision-Api-Key` (BYOK) is present. |
| `GET /v1/policies` | Worker `Cache-Control: public, max-age=300`; Server lock-free `ArcSwap` | `300s` (CDN) / instant (Server) | Policies change only on deploy or `policies.toml` hot-reload. |
| `GET /v1/demo/status` (Model Metadata) | Worker Cache API for `GET /ai/models/search` | `1–6 hours` | Model catalog metadata rarely changes; avoids repeated control-plane API calls. |
| `GET /v1/demo/status` (Daily Neurons) | Worker Cache API for GraphQL `aiInferenceAdaptiveGroups` | `2–5 minutes` | GraphQL Analytics is heavier and lags upstream by minutes; response marks `approx: true` and `cached_at`. Gracefully returns `null` when analytics token is absent (self-hosted). |
| `web/dist/*` (Static Assets) | Hashed JS/CSS `immutable`; `index.html` `no-cache` | `1 year` / `0s` | Instant asset loads on edge with zero stale entrypoints. |

## 5. Langfuse v4.100.0 Observability Contract

- **Traces (`OTLP/JSON`):** `POST /api/public/otel/v1/traces` with `Authorization: Bearer ...`, `langfuse-project-id`, and mandatory **`x-langfuse-ingestion-version: 4`** (omitting this header causes 10–15 min ingestion delays on v4). Emits lightweight ~40-line `serde_json` OTLP payload asynchronously (no heavy `opentelemetry-rust` crate in Wasm).
- **Scores (`Batch REST`):** `POST /api/public/scores` with deterministic idempotency keys (`{traceId}-{policyId}`), `NUMERIC` score per policy (`probability ∈ [0, 1]`), and `CATEGORICAL` verdict (`ALLOW` / `ESCALATE` / `BLOCK`).
- **Experiments (`guardrail-eval`):** Sets OTel attributes (`langfuse.experiment.id`, `langfuse.experiment.dataset.id`, `langfuse.experiment.item.id`, `langfuse.experiment.item.root_observation_id`) to log holdout runs natively on Langfuse v4.
