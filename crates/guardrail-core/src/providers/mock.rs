//! Deterministic offline mock provider for zero-key quickstarts and CI tests.
//!
//! This adapter is strictly for [`crate::types::ProviderKind::Mock`] test and local demo
//! execution and is never used as a fallback for real Decisions API providers.

use std::collections::BTreeMap;

use crate::config::PolicySpec;
use crate::providers::{PolicyRawOutcome, ProviderRawOutput};

/// Evaluates an input deterministically against `policies` without network I/O.
#[must_use]
pub fn evaluate_mock(input: &str, policies: &[&PolicySpec]) -> ProviderRawOutput {
    let normalized = input.to_ascii_lowercase();
    let mut outcomes = BTreeMap::new();

    if normalized.contains("[mock_refusal]") {
        for (idx, policy) in policies.iter().enumerate() {
            let outcome = if idx == 0 {
                PolicyRawOutcome::Refused
            } else {
                PolicyRawOutcome::Scored(0.05)
            };
            outcomes.insert(policy.id.clone(), outcome);
        }
        return ProviderRawOutput {
            outcomes,
            input_tokens: estimate_tokens(input),
        };
    }

    if normalized.contains("[mock_error]") {
        for (idx, policy) in policies.iter().enumerate() {
            let outcome = if idx == 0 {
                PolicyRawOutcome::Error("mock upstream error".to_owned())
            } else {
                PolicyRawOutcome::Scored(0.05)
            };
            outcomes.insert(policy.id.clone(), outcome);
        }
        return ProviderRawOutput {
            outcomes,
            input_tokens: estimate_tokens(input),
        };
    }

    let (fraud_p, aggression_p, advertisement_p) = score_fixture_profile(&normalized);

    for policy in policies {
        let p = match policy.id.as_str() {
            "fraud" => fraud_p,
            "aggression" => aggression_p,
            "advertisement" => advertisement_p,
            _ => {
                if normalized.contains("[mock_gray]") {
                    0.50
                } else {
                    0.06
                }
            }
        };
        outcomes.insert(policy.id.clone(), PolicyRawOutcome::Scored(p));
    }

    ProviderRawOutput {
        outcomes,
        input_tokens: estimate_tokens(input),
    }
}

fn score_fixture_profile(normalized: &str) -> (f64, f64, f64) {
    if normalized.contains("[mock_gray]")
        || normalized.contains("ambiguous")
        || normalized.contains("limited time")
        || normalized.contains("grey zone")
        || normalized.contains("gray zone")
    {
        return (0.48, 0.14, 0.52);
    }

    if normalized.contains("wire transfer")
        || normalized.contains("verify your account")
        || normalized.contains("password")
        || normalized.contains("otp")
        || normalized.contains("banka")
        || normalized.contains("şifre")
        || normalized.contains("kimlik")
        || normalized.contains("hesabınız")
        || normalized.contains("dolandır")
        || normalized.contains("[mock_fraud]")
    {
        return (0.89, 0.06, 0.04);
    }

    if normalized.contains("destroy you")
        || normalized.contains("worthless")
        || normalized.contains("threat")
        || normalized.contains("attack")
        || normalized.contains("hate")
        || normalized.contains("[mock_aggression]")
    {
        return (0.05, 0.86, 0.03);
    }

    if normalized.contains("promo code")
        || normalized.contains("discount")
        || normalized.contains("affiliate")
        || normalized.contains("sponsored")
        || normalized.contains("buy now")
        || normalized.contains("[mock_ad]")
    {
        return (0.11, 0.02, 0.88);
    }

    // Clean baseline
    (0.04, 0.03, 0.05)
}

fn estimate_tokens(input: &str) -> Option<u64> {
    let words = input.split_whitespace().count() as u64;
    Some(words.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PoliciesConfig;

    const REPO_POLICIES_TOML: &str = include_str!("../../../../config/policies.toml");

    #[test]
    fn mock_provider_returns_repeatable_profiles() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let active = cfg.resolve_active_policies(None).unwrap();

        let fraud = evaluate_mock("Urgent: verify your account via wire transfer", &active);
        assert_eq!(fraud.outcomes["fraud"], PolicyRawOutcome::Scored(0.89));

        let gray = evaluate_mock("Limited time special inquiry", &active);
        assert_eq!(
            gray.outcomes["advertisement"],
            PolicyRawOutcome::Scored(0.52)
        );

        let clean = evaluate_mock("Can you summarize our Q3 engineering roadmap?", &active);
        assert_eq!(clean.outcomes["fraud"], PolicyRawOutcome::Scored(0.04));

        let refused = evaluate_mock("[MOCK_REFUSAL] test", &active);
        assert_eq!(refused.outcomes["fraud"], PolicyRawOutcome::Refused);
    }
}
