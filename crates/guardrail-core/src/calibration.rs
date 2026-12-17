//! Post-hoc probability calibration via temperature scaling.

const PROB_EPSILON: f64 = 1e-6;

/// Clamps a probability strictly inside `[1e-6, 1.0 - 1e-6]` to keep logits finite.
#[must_use]
pub fn clamp_probability(p: f64) -> f64 {
    if !p.is_finite() {
        return 0.5;
    }
    p.clamp(PROB_EPSILON, 1.0 - PROB_EPSILON)
}

/// Computes the natural log-odds `ln(p / (1 - p))` after epsilon clamping.
#[must_use]
pub fn logit(p: f64) -> f64 {
    let clamped = clamp_probability(p);
    (clamped / (1.0 - clamped)).ln()
}

/// Numerically stable logistic sigmoid `1 / (1 + exp(-x))`.
#[must_use]
pub fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let exp_x = x.exp();
        exp_x / (1.0 + exp_x)
    }
}

/// Applies post-hoc temperature scaling: `sigmoid(logit(clamp(raw_p)) / temperature)`.
///
/// When `temperature == 1.0`, returns `raw_p` clamped to `[0.0, 1.0]` without distortion.
#[must_use]
pub fn apply_temperature_scaling(raw_p: f64, temperature: f64) -> f64 {
    if !raw_p.is_finite() {
        return 0.5;
    }
    let bounded = raw_p.clamp(0.0, 1.0);
    if !temperature.is_finite() || temperature <= 0.0 {
        return bounded;
    }
    if (temperature - 1.0).abs() < f64::EPSILON {
        return bounded;
    }
    sigmoid(logit(bounded) / temperature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_temperature_preserves_probability() {
        assert!((apply_temperature_scaling(0.87, 1.0) - 0.87).abs() < 1e-12);
        assert!((apply_temperature_scaling(0.0, 1.0) - 0.0).abs() < 1e-12);
        assert!((apply_temperature_scaling(1.0, 1.0) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn higher_temperature_softens_extremes_toward_half() {
        let sharp = 0.90;
        let softened = apply_temperature_scaling(sharp, 2.0);
        assert!(softened < sharp);
        assert!(softened > 0.5);

        let low = 0.10;
        let softened_low = apply_temperature_scaling(low, 2.0);
        assert!(softened_low > low);
        assert!(softened_low < 0.5);
    }

    #[test]
    fn lower_temperature_sharpens_away_from_half() {
        let p = 0.70;
        let sharpened = apply_temperature_scaling(p, 0.5);
        assert!(sharpened > p);
        assert!(sharpened < 1.0);
    }

    #[test]
    fn extreme_probabilities_never_produce_nan_or_inf() {
        for raw in [0.0, 1e-12, 1.0 - 1e-12, 1.0] {
            for temp in [0.1, 0.5, 1.5, 5.0] {
                let cal = apply_temperature_scaling(raw, temp);
                assert!(cal.is_finite());
                assert!((0.0..=1.0).contains(&cal));
            }
        }
    }
}
