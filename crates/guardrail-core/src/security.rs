//! BYOK secret protection and error/URL scrubbing utilities.

use std::fmt;

use secrecy::{ExposeSecret, SecretString};

/// Wrapper around an API key stored in [`SecretString`].
///
/// Intentionally omits `Display` and `Serialize` and always formats as
/// `ApiKey([REDACTED])` in `Debug` output.
#[derive(Clone)]
pub struct ApiKey(SecretString);

impl ApiKey {
    /// Wraps a non-empty, trimmed API key string. Returns `None` if empty/whitespace.
    #[must_use]
    pub fn new(raw: impl AsRef<str>) -> Option<Self> {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(Self(SecretString::from(trimmed.to_owned())))
    }

    /// Exposes the underlying secret value exclusively for attaching to outbound request headers.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([REDACTED])")
    }
}

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "api_key=",
    "apikey=",
    "access_token=",
    "x-goog-api-key=",
    "key=",
    "token=",
    "secret=",
];

/// Removes raw API key material, `Bearer` credentials, and sensitive URL query parameters
/// from log lines or HTTP error messages.
#[must_use]
pub fn scrub_secret(text: &str, api_key: Option<&ApiKey>) -> String {
    let mut cleaned = text.to_owned();

    if let Some(key) = api_key {
        let secret = key.expose();
        if !secret.is_empty() {
            cleaned = cleaned.replace(secret, "[REDACTED]");
        }
    }

    cleaned = scrub_bearer_tokens(&cleaned);
    scrub_query_params(&cleaned)
}

fn scrub_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let needle = "bearer ";
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find(needle) {
        let prefix_end = cursor + rel + needle.len();
        out.push_str(&input[cursor..prefix_end]);

        let rest = &input[prefix_end..];
        let token_len = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
            .unwrap_or(rest.len());

        if token_len > 0 {
            out.push_str("[REDACTED]");
        }
        cursor = prefix_end + token_len;
    }

    out.push_str(&input[cursor..]);
    out
}

fn scrub_query_params(input: &str) -> String {
    let mut current = input.to_owned();

    for key in SENSITIVE_QUERY_KEYS {
        current = scrub_single_query_key(&current, key);
    }

    current
}

fn scrub_single_query_key(input: &str, key_eq: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find(key_eq) {
        let match_start = cursor + rel;
        let preceded_by_delim = match_start == 0
            || matches!(
                input.as_bytes()[match_start - 1],
                b'?' | b'&' | b';' | b' ' | b'\t'
            );

        let val_start = match_start + key_eq.len();
        if !preceded_by_delim {
            out.push_str(&input[cursor..val_start]);
            cursor = val_start;
            continue;
        }

        out.push_str(&input[cursor..val_start]);
        let rest = &input[val_start..];
        let val_len = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '&' | '#' | '"' | '\'' | ')'))
            .unwrap_or(rest.len());

        if val_len > 0 {
            out.push_str("[REDACTED]");
        }
        cursor = val_start + val_len;
    }

    out.push_str(&input[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_debug_is_redacted() {
        let key = ApiKey::new("demo-secret-value-12345").expect("non-empty key");
        let dbg = format!("{key:?}");
        assert_eq!(dbg, "ApiKey([REDACTED])");
        assert!(!dbg.contains("demo-secret-value-12345"));
    }

    #[test]
    fn api_key_rejects_empty_or_whitespace() {
        assert!(ApiKey::new("").is_none());
        assert!(ApiKey::new("   \n\t ").is_none());
        let trimmed = ApiKey::new("  abc123  ").expect("trimmed key");
        assert_eq!(trimmed.expose(), "abc123");
    }

    #[test]
    fn scrub_secret_removes_raw_key_bearer_and_query_tokens() {
        let key = ApiKey::new("super-secret-xyz").expect("key");
        let msg = "upstream failed for https://example.com/v1?key=querytok99&ok=1 with Authorization: Bearer bearertok77 and body super-secret-xyz";
        let scrubbed = scrub_secret(msg, Some(&key));

        assert!(!scrubbed.contains("super-secret-xyz"));
        assert!(!scrubbed.contains("querytok99"));
        assert!(!scrubbed.contains("bearertok77"));
        assert!(scrubbed.contains("ok=1"));
        assert!(scrubbed.contains("key=[REDACTED]"));
        assert!(scrubbed.contains("Bearer [REDACTED]"));
    }

    #[test]
    fn scrub_secret_handles_missing_api_key_and_preserves_clean_text() {
        let msg = "timeout calling upstream endpoint";
        assert_eq!(scrub_secret(msg, None), msg);
    }
}
