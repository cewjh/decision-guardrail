//! Cloudflare Workers Decision Guardrail entrypoint (stub until WP2B).

/// Stub health check marker until WP2B replaces this module.
pub fn stub_version() -> (&'static str, usize) {
    (env!("CARGO_PKG_VERSION"), guardrail_core::PROVIDER_COUNT)
}
