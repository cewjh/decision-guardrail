# ADR-003: Fail-Closed Refusal Semantics & Defense-in-Depth BYOK Handling

- **Status:** Accepted (2026-12-17)

## Context
OpenAI `/v1/decisions` can return per-predicate `{"type": "refusal", "name": "..."}` while scoring sibling predicates, and hosted playgrounds accepting `X-Decision-Api-Key` plus `base_url` introduce credential-leakage and SSRF risks.

## Decision
1. Represent missing, non-finite, out-of-range, and `refusal` outcomes as `Option<f64>` (`None`) + explicit `PolicyStatus::Refused` / `PolicyStatus::Error` mapped through `FailureAction` (`Escalate` or `Block` — never `Allow`).
2. Wrap caller keys in `ApiKey(SecretString)` + `Zeroizing<String>`, apply `SetSensitiveRequestHeadersLayer` outermost, redact `PreparedHttpRequest` `Debug`, strip URLs/keys from upstream errors, disable AI Gateway payload logging/caching on BYOK (`cf-aig-collect-log-payload: false`, `cf-aig-skip-cache: true`), and reject `base_url` overrides unless `X-Decision-Api-Key` is present (plus strict HTTPS-only public-host SSRF validation in the hosted Worker).

## Alternatives Considered
- **Coercing missing/refused scores to `0.0` or fail-open defaults:** Rejected because extreme abuse/fraud inputs can trigger upstream refusals and silently pass through.

## Consequences
- Caught and eliminated two pre-release security defects during Blind Review (`guardrail-server` `base_url` key exfiltration and hosted Worker SSRF host gaps), both now covered by regression tests.
