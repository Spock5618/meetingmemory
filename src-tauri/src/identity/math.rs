//! Small numeric helpers shared by matching and tests.
//!
//! Every function validates its input and returns an error without echoing
//! vector values, so embeddings never reach logs through error messages.

use super::error::{IdentityError, IdentityResult};

/// Cosine similarity in `[-1, 1]` computed in `f64`.
pub(crate) fn cosine(left: &[f32], right: &[f32]) -> IdentityResult<f64> {
    if left.is_empty() || right.is_empty() {
        return Err(IdentityError::invalid("embedding must not be empty"));
    }
    if left.len() != right.len() {
        return Err(IdentityError::invalid(
            "embeddings must have the same length",
        ));
    }
    if left.iter().any(|value| !value.is_finite()) || right.iter().any(|value| !value.is_finite()) {
        return Err(IdentityError::invalid(
            "embedding contains non-finite values",
        ));
    }

    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (a, b) in left.iter().zip(right.iter()) {
        let a = f64::from(*a);
        let b = f64::from(*b);
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm <= 0.0 || right_norm <= 0.0 {
        return Err(IdentityError::invalid("embedding L2 norm must be positive"));
    }
    Ok((dot / (left_norm.sqrt() * right_norm.sqrt())).clamp(-1.0, 1.0))
}

/// Return an L2-normalized copy of `values`.
pub(crate) fn l2_normalize(values: &[f32]) -> IdentityResult<Vec<f32>> {
    if values.is_empty() {
        return Err(IdentityError::invalid("embedding must not be empty"));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(IdentityError::invalid(
            "embedding contains non-finite values",
        ));
    }
    let norm = values
        .iter()
        .map(|value| {
            let value = f64::from(*value);
            value * value
        })
        .sum::<f64>()
        .sqrt();
    if norm <= 0.0 {
        return Err(IdentityError::invalid("embedding L2 norm must be positive"));
    }
    Ok(values
        .iter()
        .map(|value| (f64::from(*value) / norm) as f32)
        .collect())
}

/// Round to six decimal places before persisting a score.
pub(crate) fn round6(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    (value * 1_000_000.0).round() / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_is_one_for_identical_vectors() {
        let score = cosine(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]).expect("cosine");
        assert!((score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn cosine_rejects_malformed_vectors() {
        assert!(cosine(&[], &[]).is_err());
        assert!(cosine(&[1.0], &[1.0, 2.0]).is_err());
        assert!(cosine(&[f32::NAN], &[1.0]).is_err());
        assert!(cosine(&[0.0, 0.0], &[1.0, 0.0]).is_err());
    }

    #[test]
    fn errors_do_not_contain_vector_values() {
        let error = l2_normalize(&[0.123_456, 0.654_321])
            .and_then(|_| l2_normalize(&[0.0, 0.0]))
            .expect_err("zero norm");
        let message = error.to_string();
        assert!(!message.contains("0.123"));
        assert!(!message.contains("0.654"));
    }

    #[test]
    fn l2_normalize_produces_unit_length() {
        let normalized = l2_normalize(&[3.0, 4.0]).expect("normalize");
        let norm = normalized
            .iter()
            .map(|value| f64::from(*value).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((norm - 1.0).abs() < 1e-6);
    }

    #[test]
    fn round6_keeps_six_digits() {
        assert_eq!(round6(0.123_456_78), 0.123_457);
        assert_eq!(round6(1.0), 1.0);
    }
}
