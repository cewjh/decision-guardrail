//! UTF-8 char-boundary safe text chunking and conservative chunk outcome aggregation.

use crate::calibration::apply_temperature_scaling;
use crate::config::PolicySpec;
use crate::providers::PolicyRawOutcome;
use crate::types::{PolicyThresholds, Verdict};

/// Splits `input` into slices of at most `max_chars` Unicode scalar values,
/// overlapping consecutive chunks by `overlap` characters.
///
/// Guarantees UTF-8 codepoint boundary safety and guaranteed progress even when
/// `overlap >= max_chars` or `max_chars == 0`.
#[must_use]
pub fn chunk_text(input: &str, max_chars: usize, overlap: usize) -> Vec<&str> {
    let effective_max = max_chars.max(1);

    // Fast path: UTF-8 byte length is an upper bound on Unicode scalar count.
    if input.len() <= effective_max {
        return vec![input];
    }

    let char_starts: Vec<usize> = input.char_indices().map(|(idx, _)| idx).collect();
    let total_chars = char_starts.len();
    if total_chars <= effective_max {
        return vec![input];
    }

    let effective_overlap = overlap.min(effective_max.saturating_sub(1));
    let step = effective_max - effective_overlap;
    let mut chunks = Vec::new();
    let mut start_char = 0;

    loop {
        let end_char = (start_char + effective_max).min(total_chars);
        let start_byte = char_starts[start_char];
        let end_byte = if end_char == total_chars {
            input.len()
        } else {
            char_starts[end_char]
        };

        chunks.push(&input[start_byte..end_byte]);

        if end_char == total_chars {
            break;
        }
        start_char += step;
    }

    chunks
}

/// Aggregates per-chunk provider outcomes for a single policy.
///
/// Scored chunks combine via `max(probability)`, while `Refused` and `Error`
/// outcomes propagate conservatively based on `policy.on_refusal` / `policy.on_error`
/// so a refusal or upstream failure is never masked by an `ALLOW` chunk.
#[must_use]
pub fn aggregate_chunk_outcomes(
    policy: &PolicySpec,
    outcomes: &[PolicyRawOutcome],
) -> PolicyRawOutcome {
    if outcomes.is_empty() {
        return PolicyRawOutcome::Error("no chunk outcomes produced".to_owned());
    }

    let mut max_scored: Option<f64> = None;
    let mut has_refusal = false;
    let mut first_error: Option<&str> = None;

    for outcome in outcomes {
        match outcome {
            PolicyRawOutcome::Scored(p) => {
                if p.is_finite() && (0.0..=1.0).contains(p) {
                    max_scored = Some(match max_scored {
                        Some(prev) => prev.max(*p),
                        None => *p,
                    });
                } else if first_error.is_none() {
                    first_error = Some("non-finite or out-of-range probability");
                }
            }
            PolicyRawOutcome::Refused => {
                has_refusal = true;
            }
            PolicyRawOutcome::Error(msg) => {
                if first_error.is_none() {
                    first_error = Some(msg.as_str());
                }
            }
        }
    }

    let thresholds = PolicyThresholds {
        escalate_min: policy.escalate_min,
        block_min: policy.block_min,
    };

    let scored_rank = max_scored.map(|raw_p| {
        let cal_p = apply_temperature_scaling(raw_p, policy.calibration_temperature);
        classify_verdict(cal_p, &thresholds).rank()
    });
    let refusal_rank = if has_refusal {
        Some(policy.on_refusal.to_verdict().rank())
    } else {
        None
    };
    let error_rank = first_error.map(|_| policy.on_error.to_verdict().rank());

    let best_failure_rank = refusal_rank.into_iter().chain(error_rank).max();

    match (scored_rank, best_failure_rank) {
        (Some(s_rank), Some(f_rank)) if s_rank > f_rank => {
            PolicyRawOutcome::Scored(max_scored.unwrap_or(1.0))
        }
        (Some(_), None) => PolicyRawOutcome::Scored(max_scored.unwrap_or(0.0)),
        (_, Some(_)) => {
            if error_rank >= refusal_rank {
                PolicyRawOutcome::Error(
                    first_error
                        .unwrap_or("upstream chunk evaluation failed")
                        .to_owned(),
                )
            } else {
                PolicyRawOutcome::Refused
            }
        }
        (None, None) => PolicyRawOutcome::Error("no chunk outcomes produced".to_owned()),
    }
}

fn classify_verdict(probability: f64, thresholds: &PolicyThresholds) -> Verdict {
    if probability >= thresholds.block_min {
        Verdict::Block
    } else if probability >= thresholds.escalate_min {
        Verdict::Escalate
    } else {
        Verdict::Allow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FailureAction;

    fn sample_policy() -> PolicySpec {
        PolicySpec {
            id: "fraud".to_owned(),
            label: "Fraud".to_owned(),
            description: "Fraud".to_owned(),
            instructions: "Detect fraud".to_owned(),
            true_description: "Fraud".to_owned(),
            false_description: "Benign".to_owned(),
            escalate_min: 0.35,
            block_min: 0.72,
            priority: 100,
            calibration_temperature: 1.0,
            on_refusal: FailureAction::Escalate,
            on_error: FailureAction::Block,
            enabled_by_default: true,
            resolved_instructions: None,
        }
    }

    #[test]
    fn chunk_text_handles_multibyte_utf8_boundaries() {
        // Each Turkish character is 2 UTF-8 bytes.
        let text = "ğüşiöçĞÜŞİÖÇ12345";
        let chunks = chunk_text(text, 6, 2);
        assert_eq!(chunks.len(), 4);
        assert_eq!(chunks[0], "ğüşiöç");
        assert_eq!(chunks[1], "öçĞÜŞİ");
        assert_eq!(chunks[2], "ŞİÖÇ12");
        assert_eq!(chunks[3], "12345");
    }

    #[test]
    fn chunk_text_fast_path_for_short_inputs() {
        assert_eq!(chunk_text("hello", 24000, 2000), vec!["hello"]);
        assert_eq!(chunk_text("", 24000, 2000), vec![""]);
    }

    #[test]
    fn chunk_text_handles_overlap_gte_max_chars_and_zero_max() {
        let equal = chunk_text("abcdef", 3, 3);
        assert_eq!(equal, vec!["abc", "bcd", "cde", "def"]);

        let larger = chunk_text("abcdef", 3, 10);
        assert_eq!(larger, vec!["abc", "bcd", "cde", "def"]);

        let zero_max = chunk_text("abc", 0, 5);
        assert_eq!(zero_max, vec!["a", "b", "c"]);
    }

    #[test]
    fn aggregate_takes_max_scored_probability() {
        let policy = sample_policy();
        let agg = aggregate_chunk_outcomes(
            &policy,
            &[
                PolicyRawOutcome::Scored(0.12),
                PolicyRawOutcome::Scored(0.68),
                PolicyRawOutcome::Scored(0.31),
            ],
        );
        assert_eq!(agg, PolicyRawOutcome::Scored(0.68));
    }

    #[test]
    fn aggregate_propagates_refusal_and_error_conservatively() {
        let policy = sample_policy();

        // Refusal (Escalate) beats Allow (0.10)
        let ref_vs_allow = aggregate_chunk_outcomes(
            &policy,
            &[PolicyRawOutcome::Scored(0.10), PolicyRawOutcome::Refused],
        );
        assert_eq!(ref_vs_allow, PolicyRawOutcome::Refused);

        // Scored Block (0.95) beats Refusal (Escalate)
        let block_vs_ref = aggregate_chunk_outcomes(
            &policy,
            &[PolicyRawOutcome::Scored(0.95), PolicyRawOutcome::Refused],
        );
        assert_eq!(block_vs_ref, PolicyRawOutcome::Scored(0.95));

        // Error (Block) beats Refusal (Escalate)
        let err_vs_ref = aggregate_chunk_outcomes(
            &policy,
            &[
                PolicyRawOutcome::Refused,
                PolicyRawOutcome::Error("timeout".to_owned()),
            ],
        );
        assert!(matches!(err_vs_ref, PolicyRawOutcome::Error(_)));
    }
}
