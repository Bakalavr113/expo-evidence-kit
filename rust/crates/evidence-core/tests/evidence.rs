use evidence_core::{
    evidence::*,
    store::{DocumentId, WorkspaceId},
};
use std::{collections::BTreeMap, ops::Range};

fn chunk(
    id: u32,
    anchor: &'static str,
    range: Range<usize>,
    values: &'static [f32],
) -> Chunk<'static> {
    Chunk {
        id,
        anchor,
        range,
        values,
    }
}
fn snapshot() -> Snapshot<'static> {
    let mut s = Snapshot::new(WorkspaceId("hotel".into()), 2).unwrap();
    s.add_document(
        DocumentId("terms".into()),
        2,
        BTreeMap::from([("p1", "Payment is due in 14 days."), ("p2", "🙂 Київ שלום")]),
        &[
            chunk(1, "p1", 0..26, &[1., 0.]),
            chunk(2, "p1", 18..26, &[1., 0.]),
            chunk(3, "p2", 5..13, &[0., 1.]),
            chunk(4, "p2", 13..22, &[0., 1.]),
        ],
    )
    .unwrap();
    s
}
fn hit(chunk: u32, score: f64) -> Candidate<'static> {
    Candidate {
        workspace: "hotel",
        document: "terms",
        revision: 2,
        chunk,
        score,
    }
}
#[test]
fn filters_before_limit_and_resolves_current_quote() {
    let s = snapshot();
    let candidates = [
        Candidate {
            workspace: "restaurant",
            ..hit(1, 9.)
        },
        Candidate {
            revision: 1,
            ..hit(1, 8.)
        },
        Candidate {
            document: "deleted",
            ..hit(1, 7.)
        },
        hit(99, 6.),
        hit(1, 0.5),
    ];
    assert_eq!(
        s.rank(&candidates[..4], 1).unwrap(),
        Outcome::InsufficientEvidence
    );
    let Outcome::Supported(hits) = s.rank(&candidates, 1).unwrap() else {
        panic!()
    };
    assert_eq!(hits[0].quote, "Payment is due in 14 days.");
    assert_eq!(hits[0].source, hit(1, 0.5));
    assert_eq!(hits[0].range, 0..26);
}
#[test]
fn best_overlap_wins_and_adjacent_ranges_survive() {
    let s = snapshot();
    let mut candidates = [
        hit(1, 0.2),
        hit(2, 0.8),
        hit(2, 0.9),
        hit(4, 0.5),
        hit(3, 0.5),
    ];
    let result = s.rank(&candidates, 3).unwrap();
    candidates.reverse();
    assert_eq!(result, s.rank(&candidates, 3).unwrap());
    let Outcome::Supported(hits) = result else {
        panic!()
    };
    assert_eq!(hits[0].source, hit(2, 0.9));
    assert_eq!(hits[0].quote, "14 days.");
    assert_eq!(hits[1].quote, "Київ");
    assert_eq!(hits[2].quote, " שלום");
}
#[test]
fn exact_search_uses_every_chunk_before_deduplication() {
    let s = snapshot();
    let Outcome::Supported(hits) = s.search(&[5., 0.], 2).unwrap() else {
        panic!()
    };
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].source, hit(1, 1.));
    assert_eq!(hits[1].anchor, "p2");
    assert!(s.search(&[1.], 1).is_err());
    assert!(s.rank(&[], 0).is_err());
    assert!(s.rank(&[hit(1, f64::NAN)], 1).is_err());
}
#[test]
fn invalid_document_never_partially_installed() {
    let mut s = snapshot();
    for bad in [
        chunk(2, "a", 1..4, &[1., 0.]),
        chunk(2, "a", 0..5, &[1., 0.]),
        chunk(2, "a", 0..0, &[1., 0.]),
        chunk(2, "missing", 0..4, &[1., 0.]),
        chunk(1, "a", 0..4, &[1., 0.]),
        chunk(2, "a", 0..4, &[0., 0.]),
    ] {
        assert!(
            s.add_document(
                DocumentId("a".into()),
                1,
                BTreeMap::from([("a", "🙂")]),
                &[chunk(1, "a", 0..4, &[1., 0.]), bad]
            )
            .is_err()
        );
    }
    assert!(
        s.add_document(DocumentId("terms".into()), 3, BTreeMap::new(), &[])
            .is_err()
    );
    let Outcome::Supported(hits) = s.search(&[1., 0.], 1).unwrap() else {
        panic!()
    };
    assert_eq!(hits[0].source.document, "terms");
}

#[test]
fn identical_coordinates_are_independent_across_documents_and_anchors() {
    let mut s = snapshot();
    s.add_document(
        DocumentId("another".into()),
        7,
        BTreeMap::from([("p1", "one"), ("p2", "two")]),
        &[
            chunk(1, "p1", 0..3, &[1., 0.]),
            chunk(2, "p2", 0..3, &[1., 0.]),
        ],
    )
    .unwrap();
    let Outcome::Supported(hits) = s.search(&[1., 0.], 3).unwrap() else {
        panic!()
    };
    assert_eq!(
        hits.iter().map(|h| h.quote).collect::<Vec<_>>(),
        ["one", "two", "Payment is due in 14 days."]
    );
}

#[test]
fn consensus_beats_single_channel_and_duplicates_vote_once() {
    let s = snapshot();
    let mut keyword = [hit(1, 10000.), hit(1, 500.), hit(3, 1.)];
    let semantic = [hit(4, 0.9), hit(3, 0.1)];
    let result = s.fuse(&keyword, &semantic, &[], 2).unwrap();
    keyword.reverse();
    assert_eq!(result, s.fuse(&keyword, &semantic, &[], 2).unwrap());
    let Outcome::Supported(hits) = result else {
        panic!()
    };
    assert_eq!(hits[0].source.chunk, 3);
    assert_eq!(hits[0].source.score, 2. / 62.);
    let trace = hits[0].fusion.unwrap();
    assert_eq!(
        (trace.keyword_rank, trace.semantic_rank),
        (Some(2), Some(2))
    );
    assert_eq!(hits[1].source.chunk, 1);
    assert_eq!(hits[1].source.score, 1. / 61.);
}

#[test]
fn canonical_codes_are_required_before_ranking() {
    let mut s = snapshot();
    s.add_document_with_codes(
        DocumentId("other".into()),
        1,
        BTreeMap::from([("p", "other")]),
        &[chunk(1, "p", 0..5, &[1., 0.])],
        &["INV-4180", "PO-01"],
    )
    .unwrap();
    let other = Candidate {
        document: "other",
        revision: 1,
        ..hit(1, 0.1)
    };
    let list = [
        hit(1, 10.),
        Candidate {
            workspace: "restaurant",
            ..other
        },
        Candidate {
            revision: 2,
            ..other
        },
        other,
    ];
    for codes in [&["INV-418"][..], &["INV-4180", "PO-1"]] {
        assert_eq!(
            s.fuse(&list, &list, codes, 1).unwrap(),
            Outcome::InsufficientEvidence
        );
    }
    let Outcome::Supported(hits) = s.fuse(&list, &[], &["INV-4180", "PO-01"], 1).unwrap() else {
        panic!()
    };
    assert_eq!(hits[0].quote, "other");
    assert_eq!(hits[0].source.score, 1. / 61.);
    assert_eq!(hits[0].fusion.unwrap().semantic_rank, None);
}

#[test]
fn fusion_checks_inputs_and_suppresses_overlap_after_voting() {
    let s = snapshot();
    assert_eq!(
        s.fuse(&[], &[], &[], 1).unwrap(),
        Outcome::InsufficientEvidence
    );
    assert!(s.fuse(&[], &[], &[" "], 1).is_err());
    assert!(s.fuse(&[], &[], &[], 0).is_err());
    assert!(s.fuse(&[], &[hit(1, f64::INFINITY)], &[], 1).is_err());
    let Outcome::Supported(hits) = s
        .fuse(&[hit(1, 9.), hit(2, 5.)], &[hit(2, 9.), hit(3, 1.)], &[], 2)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(hits[0].source.chunk, 2);
    assert_eq!(hits[1].source.chunk, 3);
}

#[test]
fn hybrid_scan_combines_keyword_and_vector_ranks() {
    let s = snapshot();
    let Outcome::Supported(hits) = s.hybrid_search(&[hit(3, 42.)], &[1., 0.], &[], 1).unwrap()
    else {
        panic!()
    };
    assert_eq!(hits[0].quote, "Київ");
    assert_eq!(
        hits[0].fusion,
        Some(FusionTrace {
            keyword_rank: Some(1),
            semantic_rank: Some(3)
        })
    );
    assert_eq!(
        s.hybrid_search(&[], &[1., 0.], &["missing"], 1).unwrap(),
        Outcome::InsufficientEvidence
    );
}

#[test]
fn signed_zero_ties_use_chunk_id() {
    let s = snapshot();
    let Outcome::Supported(hits) = s.rank(&[hit(4, 0.0), hit(3, -0.0)], 1).unwrap() else {
        panic!()
    };
    assert_eq!(hits[0].source.chunk, 3);
}

#[test]
fn inactive_nan_cannot_break_active_results() {
    let s = snapshot();
    let invalid = Candidate {
        revision: 3,
        ..hit(3, f64::NAN)
    };
    let valid = hit(1, -1.);
    assert_eq!(
        s.fuse(&[invalid, valid], &[], &[], 5),
        s.fuse(&[valid], &[], &[], 5)
    );
}

#[test]
fn repeated_votes_keep_ranks_dense_under_load() {
    let s = snapshot();
    let mut duplicates = vec![hit(1, 1.); 100_000];
    duplicates.push(hit(3, 0.1));
    let expected = s
        .fuse(&[hit(1, 1.), hit(3, 0.1)], &[hit(3, 2.)], &[], 5)
        .unwrap();
    assert_eq!(
        s.fuse(&duplicates, &[hit(3, 2.)], &[], 5).unwrap(),
        expected
    );
}

#[test]
fn every_utf8_boundary_is_checked_without_rounding() {
    let text = "а🙂e\u{301} שלום";
    for start in 0..=text.len() + 1 {
        for end in 0..=text.len() + 1 {
            let mut s = Snapshot::new(WorkspaceId("hotel".into()), 2).unwrap();
            let result = s.add_document(
                DocumentId("terms".into()),
                2,
                BTreeMap::from([("p", text)]),
                &[chunk(1, "p", start..end, &[1., 0.])],
            );
            let expected = text.get(start..end).filter(|q| !q.trim().is_empty());
            assert_eq!(result.is_ok(), expected.is_some());
            if let Some(quote) = expected {
                let Outcome::Supported(hits) = s.rank(&[hit(1, 1.)], 1).unwrap() else {
                    panic!()
                };
                assert_eq!(hits[0].quote, quote);
            }
        }
    }
}

#[test]
fn overlap_can_exhaust_the_entire_selected_prefix() {
    let s = snapshot();
    let mut candidates = vec![hit(2, 1.); 100];
    candidates.extend([hit(1, 2.), hit(4, 0.5), hit(3, 0.5)]);
    let Outcome::Supported(all) = s.rank(&candidates, usize::MAX).unwrap() else {
        panic!()
    };
    assert_eq!(all.len(), 3);
    candidates.reverse();
    for k in 1..=3 {
        let Outcome::Supported(hits) = s.rank(&candidates, k).unwrap() else {
            panic!()
        };
        assert_eq!(hits, all[..k]);
    }
}

#[test]
fn hybrid_scan_matches_independent_candidate_fusion_with_filters_and_ties() {
    let mut s = Snapshot::new(WorkspaceId("hotel".into()), 2).unwrap();
    let ids: Vec<_> = (0..21).map(|i| format!("{i:02}")).collect();
    let mut semantic = Vec::new();
    let mut keyword = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let (values, score) = if i % 2 == 0 {
            (&[1., 0.], 1.)
        } else {
            (&[0., 1.], 0.)
        };
        let code = if i % 3 == 0 { "INV-4180" } else { "INV-418" };
        s.add_document_with_codes(
            DocumentId(id.clone()),
            2,
            BTreeMap::from([("p", "abc")]),
            &[chunk(1, "p", 0..3, values)],
            &[code],
        )
        .unwrap();
        let candidate = Candidate {
            document: id,
            ..hit(1, score)
        };
        semantic.push(candidate);
        keyword.push(Candidate {
            revision: 1,
            score: f64::NAN,
            ..candidate
        });
        if i % 4 != 0 {
            keyword.extend([
                candidate,
                Candidate {
                    score: (i % 5) as f64,
                    ..candidate
                },
            ]);
        }
    }
    keyword.reverse();
    for codes in [&[][..], &["INV-418"], &["INV-4180"], &["missing"]] {
        for k in [1, 5, usize::MAX] {
            assert_eq!(
                s.hybrid_search(&keyword, &[1., 0.], codes, k).unwrap(),
                s.fuse(&keyword, &semantic, codes, k).unwrap()
            );
        }
    }
}
