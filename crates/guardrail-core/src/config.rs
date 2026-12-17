//! Declarative `policies.toml` schema, strict deserialization, and validation.

use std::collections::HashSet;

use thiserror::Error;

use crate::types::{FailureAction, PoliciesResponse, PublicPolicyInfo};

/// Top-level `config/policies.toml` configuration.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoliciesConfig {
    /// Policy bundle version identifier (e.g., `"2026-12-17.1"`).
    pub version: String,
    /// Chunking and concurrency parameters for the evaluation engine.
    pub engine: EngineConfig,
    /// Declarative list of decision policies.
    pub policies: Vec<PolicySpec>,
}

/// Engine chunking and execution limits.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConfig {
    /// Maximum Unicode characters per provider call before chunking engages.
    pub max_input_chars: usize,
    /// Character overlap between consecutive chunks.
    pub chunk_overlap: usize,
    /// Maximum concurrent chunk dispatches allowed by native/async callers.
    pub max_concurrent_chunks: usize,
}

/// Declarative definition for a single guardrail policy predicate.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicySpec {
    /// Unique identifier (`^[A-Za-z0-9_-]{1,64}$`).
    pub id: String,
    /// Human-readable label shown in API responses and UI.
    pub label: String,
    /// Short description of violations covered by this policy.
    pub description: String,
    /// Semantic predicate prompt sent to Decisions API providers.
    pub instructions: String,
    /// Positive-class criterion description (for Noul-schema providers).
    pub true_description: String,
    /// Negative-class criterion description (for Noul-schema providers).
    pub false_description: String,
    /// Minimum calibrated probability that triggers `ESCALATE`.
    pub escalate_min: f64,
    /// Minimum calibrated probability that triggers `BLOCK`.
    pub block_min: f64,
    /// Conflict resolution priority (higher wins).
    pub priority: i32,
    /// Post-hoc temperature scaling factor (`> 0.0`).
    pub calibration_temperature: f64,
    /// Fail-closed action when a predicate returns a refusal.
    pub on_refusal: FailureAction,
    /// Fail-closed action when upstream fails or returns invalid data.
    pub on_error: FailureAction,
    /// Whether this policy is active when callers omit `policies` in `POST /v1/evaluate`.
    pub enabled_by_default: bool,
}

/// Errors produced when parsing, validating, or selecting policies.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// TOML syntax or unknown-field deserialization failure.
    #[error("failed to parse policies TOML: {0}")]
    TomlParse(#[from] toml::de::Error),
    /// `version` field is empty.
    #[error("policy config version must not be empty")]
    EmptyVersion,
    /// `policies` array is empty.
    #[error("policy config must define at least one policy")]
    EmptyPolicies,
    /// Invalid engine chunking or concurrency settings.
    #[error("invalid engine configuration: {0}")]
    InvalidEngineConfig(&'static str),
    /// Policy ID fails `^[A-Za-z0-9_-]{1,64}$`.
    #[error("invalid policy id '{0}': expected 1..=64 ASCII alphanumeric, '_' or '-' characters")]
    InvalidPolicyId(String),
    /// Duplicate policy ID detected.
    #[error("duplicate policy id '{0}'")]
    DuplicatePolicyId(String),
    /// Threshold ordering or bounds violated (`0.0 <= escalate_min < block_min <= 1.0`).
    #[error(
        "invalid thresholds for policy '{id}': expected 0.0 <= escalate_min ({escalate_min}) < block_min ({block_min}) <= 1.0"
    )]
    InvalidThresholds {
        /// Policy identifier.
        id: String,
        /// Configured escalation minimum.
        escalate_min: f64,
        /// Configured block minimum.
        block_min: f64,
    },
    /// Calibration temperature is non-finite or `<= 0.0`.
    #[error("invalid calibration_temperature ({temperature}) for policy '{id}': must be finite and > 0.0")]
    InvalidTemperature {
        /// Policy identifier.
        id: String,
        /// Configured temperature.
        temperature: f64,
    },
    /// Required policy text field is blank.
    #[error("policy '{id}' field '{field}' must not be empty")]
    EmptyField {
        /// Policy identifier.
        id: String,
        /// Field name.
        field: &'static str,
    },
    /// Caller requested a policy ID that does not exist in `config/policies.toml`.
    #[error("unknown policy id '{0}'")]
    UnknownPolicy(String),
    /// Effective active policy list resolved to zero policies.
    #[error("at least one active policy must be selected")]
    NoActivePolicies,
}

impl PoliciesConfig {
    /// Parses and validates a [`PoliciesConfig`] from a TOML string.
    pub fn from_toml_str(raw: &str) -> Result<Self, ConfigError> {
        let cfg: Self = toml::from_str(raw)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Validates all engine and policy invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version.trim().is_empty() {
            return Err(ConfigError::EmptyVersion);
        }

        if self.engine.max_input_chars == 0 {
            return Err(ConfigError::InvalidEngineConfig(
                "max_input_chars must be > 0",
            ));
        }
        if self.engine.max_concurrent_chunks == 0 {
            return Err(ConfigError::InvalidEngineConfig(
                "max_concurrent_chunks must be > 0",
            ));
        }
        if self.engine.chunk_overlap >= self.engine.max_input_chars {
            return Err(ConfigError::InvalidEngineConfig(
                "chunk_overlap must be strictly less than max_input_chars",
            ));
        }

        if self.policies.is_empty() {
            return Err(ConfigError::EmptyPolicies);
        }

        let mut seen_ids = HashSet::with_capacity(self.policies.len());
        for policy in &self.policies {
            validate_policy(policy)?;
            if !seen_ids.insert(policy.id.as_str()) {
                return Err(ConfigError::DuplicatePolicyId(policy.id.clone()));
            }
        }

        Ok(())
    }

    /// Converts the configuration into the public `GET /v1/policies` response DTO.
    #[must_use]
    pub fn to_public_response(&self) -> PoliciesResponse {
        PoliciesResponse {
            version: self.version.clone(),
            policies: self
                .policies
                .iter()
                .map(|p| PublicPolicyInfo {
                    id: p.id.clone(),
                    label: p.label.clone(),
                    description: p.description.clone(),
                    escalate_min: p.escalate_min,
                    block_min: p.block_min,
                    priority: p.priority,
                    enabled_by_default: p.enabled_by_default,
                })
                .collect(),
        }
    }

    /// Resolves the ordered list of active policies for an evaluation request.
    ///
    /// When `requested` is `None`, selects all policies with `enabled_by_default = true`.
    /// When `requested` is `Some(ids)`, preserves config order after validating all IDs exist.
    pub fn resolve_active_policies(
        &self,
        requested: Option<&[String]>,
    ) -> Result<Vec<&PolicySpec>, ConfigError> {
        let selected: Vec<&PolicySpec> = match requested {
            None => self
                .policies
                .iter()
                .filter(|p| p.enabled_by_default)
                .collect(),
            Some(ids) => {
                if ids.is_empty() {
                    return Err(ConfigError::NoActivePolicies);
                }
                let mut requested_set = HashSet::with_capacity(ids.len());
                for id in ids {
                    if !self.policies.iter().any(|p| p.id == *id) {
                        return Err(ConfigError::UnknownPolicy(id.clone()));
                    }
                    requested_set.insert(id.as_str());
                }
                self.policies
                    .iter()
                    .filter(|p| requested_set.contains(p.id.as_str()))
                    .collect()
            }
        };

        if selected.is_empty() {
            return Err(ConfigError::NoActivePolicies);
        }

        Ok(selected)
    }
}

fn validate_policy(policy: &PolicySpec) -> Result<(), ConfigError> {
    if !is_valid_policy_id(&policy.id) {
        return Err(ConfigError::InvalidPolicyId(policy.id.clone()));
    }

    let required_fields = [
        ("label", policy.label.as_str()),
        ("description", policy.description.as_str()),
        ("instructions", policy.instructions.as_str()),
        ("true_description", policy.true_description.as_str()),
        ("false_description", policy.false_description.as_str()),
    ];
    for (field, value) in required_fields {
        if value.trim().is_empty() {
            return Err(ConfigError::EmptyField {
                id: policy.id.clone(),
                field,
            });
        }
    }

    let thresholds_ok = policy.escalate_min.is_finite()
        && policy.block_min.is_finite()
        && policy.escalate_min >= 0.0
        && policy.escalate_min < policy.block_min
        && policy.block_min <= 1.0;

    if !thresholds_ok {
        return Err(ConfigError::InvalidThresholds {
            id: policy.id.clone(),
            escalate_min: policy.escalate_min,
            block_min: policy.block_min,
        });
    }

    if !policy.calibration_temperature.is_finite() || policy.calibration_temperature <= 0.0 {
        return Err(ConfigError::InvalidTemperature {
            id: policy.id.clone(),
            temperature: policy.calibration_temperature,
        });
    }

    Ok(())
}

fn is_valid_policy_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO_POLICIES_TOML: &str = include_str!("../../../config/policies.toml");

    #[test]
    fn repo_policies_toml_parses_and_validates() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML)
            .expect("config/policies.toml must be valid");
        assert_eq!(cfg.version, "2026-12-17.1");
        assert_eq!(cfg.policies.len(), 3);
        assert_eq!(cfg.engine.max_input_chars, 24000);
        assert_eq!(cfg.engine.chunk_overlap, 2000);
        assert_eq!(cfg.engine.max_concurrent_chunks, 8);
    }

    #[test]
    fn rejects_unknown_toml_fields() {
        let invalid = format!("{REPO_POLICIES_TOML}\nextra_field = true\n");
        let err = PoliciesConfig::from_toml_str(&invalid).unwrap_err();
        assert!(matches!(err, ConfigError::TomlParse(_)));
    }

    #[test]
    fn rejects_invalid_thresholds_and_overlap() {
        let mut cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        cfg.policies[0].escalate_min = 0.80;
        cfg.policies[0].block_min = 0.72;
        assert!(matches!(
            cfg.validate().unwrap_err(),
            ConfigError::InvalidThresholds { .. }
        ));

        let mut cfg2 = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        cfg2.engine.chunk_overlap = cfg2.engine.max_input_chars;
        assert!(matches!(
            cfg2.validate().unwrap_err(),
            ConfigError::InvalidEngineConfig(_)
        ));
    }

    #[test]
    fn rejects_duplicate_and_malformed_ids() {
        let mut cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        cfg.policies[1].id = cfg.policies[0].id.clone();
        assert!(matches!(
            cfg.validate().unwrap_err(),
            ConfigError::DuplicatePolicyId(_)
        ));

        let mut cfg2 = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        cfg2.policies[0].id = "bad id!".to_owned();
        assert!(matches!(
            cfg2.validate().unwrap_err(),
            ConfigError::InvalidPolicyId(_)
        ));
    }

    #[test]
    fn resolves_requested_and_default_policies() {
        let cfg = PoliciesConfig::from_toml_str(REPO_POLICIES_TOML).unwrap();
        let default_active = cfg.resolve_active_policies(None).unwrap();
        assert_eq!(default_active.len(), 3);

        let subset = cfg
            .resolve_active_policies(Some(&["advertisement".to_owned(), "fraud".to_owned()]))
            .unwrap();
        // Preserves deterministic config order
        assert_eq!(subset[0].id, "fraud");
        assert_eq!(subset[1].id, "advertisement");

        let unknown = cfg.resolve_active_policies(Some(&["nope".to_owned()]));
        assert!(matches!(
            unknown.unwrap_err(),
            ConfigError::UnknownPolicy(_)
        ));
    }
}
