//! Decide whether reranker scores support an answer (decision 021).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateKind {
    /// The top score must reach the threshold.
    Score,
    /// The top score minus the second must reach the threshold. One candidate alone
    /// has nothing to compare with and never passes.
    Margin,
}

/// Index of the supported candidate, or `None` when the evidence is insufficient.
/// Equal top scores keep the earlier candidate. A non-finite score never passes.
pub fn decide(scores: &[f32], kind: GateKind, threshold: f32) -> Option<usize> {
    if scores.iter().any(|s| !s.is_finite()) {
        return None;
    }
    let (mut top, mut second) = (None, None);
    for (index, &score) in scores.iter().enumerate() {
        if top.is_none_or(|(_, best)| score > best) {
            second = top.map(|(_, best)| best);
            top = Some((index, score));
        } else if second.is_none_or(|s| score > s) {
            second = Some(score);
        }
    }
    let (index, best) = top?;
    let value = match kind {
        GateKind::Score => best,
        GateKind::Margin => best - second?,
    };
    (value >= threshold).then_some(index)
}

#[test]
fn gates_abstain_without_clear_evidence() {
    use GateKind::*;
    for (scores, kind, threshold, expected) in [
        (&[][..], Score, 0., None),
        (&[0.5], Score, 0.5, Some(0)),
        (&[0.4, 0.49], Score, 0.5, None),
        (&[0.1, 0.9, 0.9], Score, 0.5, Some(1)),
        (&[0.9], Margin, 0.1, None),
        (&[0.75, 0.5, 0.25], Margin, 0.25, Some(0)),
        (&[0.25, 0.5, 0.75], Margin, 0.25, Some(2)),
        (&[0.25, 0.75, 0.5], Margin, 0.3, None),
        (&[0.9, 0.9], Margin, 0.1, None),
        (&[f32::NAN, 0.9], Score, 0.5, None),
        (&[f32::INFINITY, 0.9], Margin, 0.5, None),
    ] {
        assert_eq!(decide(scores, kind, threshold), expected, "{scores:?}");
    }
}
