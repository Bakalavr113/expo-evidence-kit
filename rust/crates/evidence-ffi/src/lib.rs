//! Native transport types. All numerical rules live in evidence-core.
use evidence_core::vector::{self, VectorError};

mod benchmark;
uniffi::setup_scaffolding!();

/// Use fixed-width fields so the error payload is identical on 32- and 64-bit targets.
#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum SimilarityError {
    Empty,
    DimensionMismatch { left: u64, right: u64 },
    NonFinite { index: u64 },
    ZeroMagnitude,
}

impl std::fmt::Display for SimilarityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty vector"),
            Self::DimensionMismatch { left, right } => {
                write!(f, "dimensions differ ({left} vs {right})")
            }
            Self::NonFinite { index } => write!(f, "non-finite component at index {index}"),
            Self::ZeroMagnitude => f.write_str("zero vector has no direction"),
        }
    }
}

impl std::error::Error for SimilarityError {}

impl From<VectorError> for SimilarityError {
    fn from(error: VectorError) -> Self {
        match error {
            VectorError::Empty => Self::Empty,
            VectorError::DimensionMismatch { left, right } => Self::DimensionMismatch {
                left: left as u64,
                right: right as u64,
            },
            VectorError::NonFinite { index } => Self::NonFinite {
                index: index as u64,
            },
            VectorError::ZeroMagnitude => Self::ZeroMagnitude,
        }
    }
}

/// Small-input diagnostic. Keep production corpus scans inside Rust.
#[uniffi::export]
pub fn cosine_similarity(left: Vec<f32>, right: Vec<f32>) -> Result<f64, SimilarityError> {
    Ok(vector::cosine_similarity(&left, &right)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_core() {
        let left = vec![1., 0., 0.];
        let right = vec![0.8, 0.6, 0.];
        let expected = vector::cosine_similarity(&left, &right).unwrap();
        assert_eq!(cosine_similarity(left, right), Ok(expected));
    }

    #[test]
    fn preserves_error_details() {
        use SimilarityError::*;
        for (left, right, error) in [
            (vec![], vec![], Empty),
            (
                vec![1.],
                vec![1., 2.],
                DimensionMismatch { left: 1, right: 2 },
            ),
            (vec![0.], vec![1.], ZeroMagnitude),
            (vec![1., 2.], vec![0., f32::NAN], NonFinite { index: 1 }),
        ] {
            assert_eq!(cosine_similarity(left, right), Err(error));
        }
    }
}
mod reranker;
mod search;
