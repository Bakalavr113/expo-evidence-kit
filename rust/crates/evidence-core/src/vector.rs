//! Operations on nonempty, finite embeddings of arbitrary dimension.
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorError {
    Empty,
    DimensionMismatch { left: usize, right: usize },
    NonFinite { index: usize },
    ZeroMagnitude,
}

impl fmt::Display for VectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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

impl std::error::Error for VectorError {}

fn check_dimensions(a: &[f32], b: &[f32]) -> Result<(), VectorError> {
    if a.is_empty() || b.is_empty() {
        return Err(VectorError::Empty);
    }
    if a.len() != b.len() {
        return Err(VectorError::DimensionMismatch {
            left: a.len(),
            right: b.len(),
        });
    }
    Ok(())
}

/// Compute the signed dot product, including for zero vectors.
pub fn dot_product(a: &[f32], b: &[f32]) -> Result<f64, VectorError> {
    check_dimensions(a, b)?;
    let mut sum = 0.0;
    for (index, (&x, &y)) in a.iter().zip(b).enumerate() {
        if !x.is_finite() || !y.is_finite() {
            return Err(VectorError::NonFinite { index });
        }
        sum += f64::from(x) * f64::from(y);
    }
    Ok(sum)
}

/// Euclidean length, including zero.
pub fn magnitude(v: &[f32]) -> Result<f64, VectorError> {
    Ok(dot_product(v, v)?.sqrt())
}

fn nonzero_length(v: &[f32]) -> Result<f64, VectorError> {
    match magnitude(v)? {
        0.0 => Err(VectorError::ZeroMagnitude),
        length => Ok(length),
    }
}

/// Cosine in [-1, 1]. Either zero vector makes the angle undefined.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> Result<f64, VectorError> {
    let dot = dot_product(a, b)?;
    let denominator = nonzero_length(a)? * nonzero_length(b)?;
    Ok((dot / denominator).clamp(-1.0, 1.0))
}

/// Allocate a unit vector, leaving the original unchanged. Reject zero length.
pub fn normalize(v: &[f32]) -> Result<Vec<f32>, VectorError> {
    let length = nonzero_length(v)?;
    Ok(v.iter().map(|&x| (f64::from(x) / length) as f32).collect())
}

/// Only normalized, finite inputs can enter a search index. The private
/// field keeps that guarantee valid across repeated queries.
pub(crate) struct UnitVector(Vec<f32>);

impl UnitVector {
    pub(crate) fn components(&self) -> &[f32] {
        &self.0
    }
    pub(crate) fn new(values: &[f32], dimension: usize) -> Result<Self, VectorError> {
        if values.len() != dimension {
            return Err(VectorError::DimensionMismatch {
                left: dimension,
                right: values.len(),
            });
        }
        normalize(values).map(Self)
    }
}

#[cfg(test)]
mod tests;
