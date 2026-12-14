use super::*;

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
}

#[test]
fn signed_arithmetic() {
    let a = [-3., 4.];
    assert_eq!(dot_product(&a, &[2., -1.]), Ok(-10.));
    assert_eq!(magnitude(&a), Ok(5.));
    assert_eq!(normalize(&a).unwrap(), [-0.6, 0.8]);
    close(cosine_similarity(&a, &[1., 0.]).unwrap(), -0.6);
}

#[test]
fn angles() {
    let a = [1., 2.];
    for (b, expected) in [(a, 1.), ([3., 6.], 1.), ([-1., -2.], -1.), ([-2., 1.], 0.)] {
        close(cosine_similarity(&a, &b).unwrap(), expected);
    }
}

#[test]
fn zero_has_no_direction() {
    let z = [-0., 0.];
    assert_eq!(magnitude(&z), Ok(0.));
    assert_eq!(dot_product(&z, &[1., 2.]), Ok(0.));
    assert_eq!(normalize(&z), Err(VectorError::ZeroMagnitude));
    assert_eq!(
        cosine_similarity(&z, &[1., 2.]),
        Err(VectorError::ZeroMagnitude)
    );
    assert_eq!(
        cosine_similarity(&[1., 2.], &z),
        Err(VectorError::ZeroMagnitude)
    );
}

#[test]
fn empty_inputs() {
    assert_eq!(normalize(&[]), Err(VectorError::Empty));
    assert_eq!(magnitude(&[]), Err(VectorError::Empty));
    for op in [dot_product, cosine_similarity] {
        assert_eq!(op(&[], &[]), Err(VectorError::Empty));
        assert_eq!(op(&[], &[1.]), Err(VectorError::Empty));
        assert_eq!(op(&[1.], &[]), Err(VectorError::Empty));
    }
}

#[test]
fn zip_must_never_truncate() {
    for op in [dot_product, cosine_similarity] {
        assert_eq!(
            op(&[1.], &[2., 3.]),
            Err(VectorError::DimensionMismatch { left: 1, right: 2 })
        );
    }
}

#[test]
fn invalid_component_in_either_operand() {
    for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let bad = [1., x];
        let error = VectorError::NonFinite { index: 1 };
        assert_eq!(normalize(&bad), Err(error));
        assert_eq!(magnitude(&bad), Err(error));
        for op in [dot_product, cosine_similarity] {
            assert_eq!(op(&bad, &[1., 2.]), Err(error));
            assert_eq!(op(&[1., 2.], &bad), Err(error));
        }
    }
}

#[test]
fn widen_before_multiplication() {
    for x in [f32::MAX, f32::from_bits(1)] {
        assert_eq!(magnitude(&[x]), Ok(f64::from(x)));
        assert_eq!(normalize(&[x]), Ok(vec![1.]));
        close(cosine_similarity(&[x, x], &[x, x]).unwrap(), 1.);
    }
}

#[test]
fn embedding_dimension() {
    let normalized = normalize(&[2.; 384]).unwrap();
    assert_eq!(normalized.len(), 384);
    close(magnitude(&normalized).unwrap(), 1.);
}
