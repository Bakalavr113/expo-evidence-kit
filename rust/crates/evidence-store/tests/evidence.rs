//! Ranking regression cases on persisted chunks. Raw external candidate lists
//! are exercised separately in the core fusion tests.
mod common;
use common::*;
use evidence_store::*;
fn library(root: &Root) -> Workspace {
    open(
        root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("fixture".into()),
            dimension: Some(2),
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    )
}
fn chunk(anchor: &str, start: usize, end: usize, v: [f32; 2]) -> ChunkInput {
    ChunkInput {
        anchor: anchor.into(),
        start,
        end,
        vector: Some(v.to_vec()),
    }
}
fn document(id: &str, sections: &[(&str, &str)], chunks: Vec<ChunkInput>) -> Change {
    Change::Upsert {
        id: id.into(),
        revision: 2,
        effective_from: None,
        hash: "test".into(),
        codes: vec![],
        sections: sections
            .iter()
            .map(|(anchor, text)| Section {
                anchor: (*anchor).into(),
                text: (*text).into(),
            })
            .collect(),
        chunks,
    }
}
fn terms() -> Change {
    document(
        "terms",
        &[("p1", "Payment is due in 14 days."), ("p2", "🙂 Київ שלום")],
        vec![
            chunk("p1", 0, 26, [1., 0.]),
            chunk("p1", 18, 26, [1., 0.]),
            chunk("p2", 5, 13, [0., 1.]),
            chunk("p2", 13, 22, [0., 1.]),
        ],
    )
}
fn query(text: &str, limit: usize) -> Query {
    Query {
        text: text.into(),
        limit,
        vector: Some(vec![5., 0.]),
        ..Default::default()
    }
}
fn hits(ws: &Workspace, q: &Query) -> Vec<Citation> {
    match ws.query(q).unwrap() {
        Answer::Candidates { citations, .. } => citations,
        Answer::InsufficientEvidence { .. } => vec![],
        a => panic!("{a:?}"),
    }
}
#[test]
fn filters_before_limit_and_resolves_current_quote() {
    let root = Root::new("scope");
    let mut ws = library(&root);
    let mut other = open(&root, "restaurant", WorkspaceConfig::default());
    other
        .apply(&[whole("terms", 2, "Payment", &[], None, None)])
        .unwrap();
    ws.apply(&[
        whole("terms", 1, "Payment", &[], None, Some(vec![1., 0.])),
        whole("deleted", 1, "Payment", &[], None, Some(vec![1., 0.])),
        Change::Remove {
            id: "deleted".into(),
            revision: 2,
            effective_from: None,
        },
    ])
    .unwrap();
    ws.apply(&[terms()]).unwrap();
    let h = hits(&ws, &query("Payment", 1)).remove(0);
    assert_eq!(
        (h.workspace.as_str(), h.document.as_str(), h.revision),
        ("hotel", "terms", 2)
    );
    assert_eq!(
        (h.quote.as_str(), h.start, h.end),
        ("Payment is due in 14 days.", 0, 26)
    );
    let missing = Query {
        text: "absent".into(),
        limit: 1,
        ..Default::default()
    };
    assert!(hits(&ws, &missing).is_empty());
}
#[test]
fn best_overlap_wins_and_adjacent_ranges_survive() {
    let root = Root::new("overlap");
    let mut ws = library(&root);
    let mut change = terms();
    if let Change::Upsert { chunks, .. } = &mut change {
        chunks[0].vector = Some(vec![-1., 0.]);
    }
    ws.apply(&[change]).unwrap();
    let h = hits(&ws, &query("", 5));
    assert_eq!(
        h.iter().map(|h| h.quote.as_str()).collect::<Vec<_>>(),
        ["14 days.", "Київ", " שלום"]
    );
    assert_eq!(h, hits(&ws, &query("", 5)));
}
#[test]
fn exact_search_uses_every_chunk_before_deduplication() {
    let root = Root::new("vector");
    let mut ws = library(&root);
    ws.apply(&[terms()]).unwrap();
    let h = hits(&ws, &query("", 2));
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].start, 0);
    assert_eq!(h[0].semantic_rank, Some(1));
    assert_eq!(h[1].anchor, "p2");
    assert!(
        ws.query(&Query {
            vector: Some(vec![1.]),
            ..query("", 2)
        })
        .is_err()
    );
    for score in [f32::NAN, f32::INFINITY] {
        assert!(
            ws.query(&Query {
                vector: Some(vec![score, 1.]),
                ..query("", 2)
            })
            .is_err()
        );
    }
}
#[test]
fn invalid_document_never_partially_installed() {
    let root = Root::new("invalid");
    let mut ws = library(&root);
    ws.apply(&[terms()]).unwrap();
    for bad in [
        chunk("a", 1, 4, [1., 0.]),
        chunk("a", 0, 5, [1., 0.]),
        chunk("a", 0, 0, [1., 0.]),
        chunk("missing", 0, 4, [1., 0.]),
        chunk("a", 0, 4, [1., 0.]),
        chunk("a", 0, 4, [0., 0.]),
    ] {
        assert!(
            ws.apply(&[document(
                "a",
                &[("a", "🙂")],
                vec![chunk("a", 0, 4, [1., 0.]), bad]
            )])
            .is_err()
        );
    }
    assert!(ws.apply(&[document("terms", &[], vec![])]).is_err());
    assert_eq!(hits(&ws, &query("", 1))[0].document, "terms");
}
#[test]
fn identical_coordinates_are_independent_across_documents_and_anchors() {
    let root = Root::new("anchors");
    let mut ws = library(&root);
    ws.apply(&[
        terms(),
        document(
            "another",
            &[("p1", "one"), ("p2", "two")],
            vec![chunk("p1", 0, 3, [1., 0.]), chunk("p2", 0, 3, [1., 0.])],
        ),
    ])
    .unwrap();
    assert_eq!(
        hits(&ws, &query("", 3))
            .iter()
            .map(|h| h.quote.as_str())
            .collect::<Vec<_>>(),
        ["one", "two", "Payment is due in 14 days."]
    );
}
#[test]
fn canonical_codes_are_required_before_ranking() {
    let root = Root::new("codes");
    let mut ws = library(&root);
    ws.apply(&[
        terms(),
        whole(
            "other",
            1,
            "other",
            &["INV-4180", "INV-01"],
            None,
            Some(vec![0., 1.]),
        ),
    ])
    .unwrap();
    for codes in [vec!["INV-418"], vec!["INV-4180", "INV-1"]] {
        assert!(
            hits(
                &ws,
                &Query {
                    codes: codes.into_iter().map(String::from).collect(),
                    ..query("other", 1)
                }
            )
            .is_empty()
        );
    }
    let h = hits(
        &ws,
        &Query {
            codes: vec!["INV-4180".into(), "INV-01".into()],
            vector: None,
            ..query("other", 1)
        },
    );
    assert_eq!(h[0].quote, "other");
    assert_eq!((h[0].keyword_rank, h[0].semantic_rank), (Some(1), None));
}
#[test]
fn fusion_checks_inputs_and_suppresses_overlap_after_voting() {
    let root = Root::new("fusion");
    let mut ws = library(&root);
    let mut change = terms();
    if let Change::Upsert { chunks, .. } = &mut change {
        chunks[0].vector = Some(vec![-1., 0.]);
    }
    ws.apply(&[change]).unwrap();
    let h = hits(&ws, &query("14 days", 2));
    assert_eq!(h[0].quote, "14 days.");
    assert_eq!(h[1].quote, "Київ");
}
#[test]
fn hybrid_scan_combines_keyword_and_vector_ranks() {
    let root = Root::new("hybrid");
    let mut ws = library(&root);
    ws.apply(&[terms()]).unwrap();
    let h = hits(&ws, &query("Київ", 1));
    assert_eq!(h[0].quote, "Київ");
    assert_eq!((h[0].keyword_rank, h[0].semantic_rank), (Some(1), Some(3)));
    assert!(
        hits(
            &ws,
            &Query {
                codes: vec!["missing".into()],
                ..query("", 1)
            }
        )
        .is_empty()
    );
}
#[test]
fn every_utf8_boundary_is_checked_without_rounding() {
    let root = Root::new("utf8");
    let mut ws = library(&root);
    let text = "а🙂e\u{301} שלום";
    for start in 0..=text.len() + 1 {
        for end in 0..=text.len() + 1 {
            let id = format!("{start}-{end}");
            let result = ws.apply(&[document(
                &id,
                &[("p", text)],
                vec![chunk("p", start, end, [1., 0.])],
            )]);
            let expected = text.get(start..end).filter(|q| !q.trim().is_empty());
            assert_eq!(result.is_ok(), expected.is_some(), "{id}");
            if let Some(quote) = expected {
                let h = hits(&ws, &query("", 1));
                assert_eq!(h[0].quote, quote);
                ws.apply(&[Change::Remove {
                    id,
                    revision: 3,
                    effective_from: None,
                }])
                .unwrap();
            }
        }
    }
}
#[test]
fn overlap_can_exhaust_the_entire_selected_prefix() {
    let root = Root::new("prefix");
    let mut ws = library(&root);
    let mut chunks: Vec<_> = (1..=40).map(|end| chunk("a", 0, end, [1., 0.])).collect();
    chunks.extend([chunk("a", 40, 41, [0., 1.]), chunk("a", 41, 42, [0., 1.])]);
    ws.apply(&[document("a", &[("a", &"a".repeat(42))], chunks)])
        .unwrap();
    let all = hits(&ws, &query("", i64::MAX as usize));
    assert_eq!(all.len(), 3);
    for k in 1..=3 {
        assert_eq!(hits(&ws, &query("", k)), all[..k]);
    }
}
#[test]
fn hybrid_scan_matches_independent_candidate_fusion_with_filters_and_ties() {
    use evidence_core::evidence::reciprocal_rank_fusion;
    let root = Root::new("reference");
    let mut ws = library(&root);
    let code = |i: usize| {
        if i.is_multiple_of(3) {
            "INV-4180"
        } else {
            "INV-418"
        }
    };
    for i in (0..21).rev() {
        ws.apply(&[whole(
            &format!("{i:02}"),
            2,
            if i % 4 == 0 { "xyz" } else { "abc" },
            &[code(i)],
            None,
            Some(if i % 2 == 0 {
                vec![1., 0.]
            } else {
                vec![0., 1.]
            }),
        )])
        .unwrap();
    }
    for filter in [None, Some("INV-418"), Some("INV-4180"), Some("missing")] {
        let mut semantic: Vec<_> = (0..21)
            .filter(|&i| filter.is_none_or(|f| code(i) == f))
            .collect();
        let keyword: Vec<_> = semantic
            .iter()
            .copied()
            .filter(|i| i % 4 != 0)
            .flat_map(|i| [i, i])
            .collect();
        semantic.sort_by_key(|i| i % 2);
        let expected = reciprocal_rank_fusion(keyword, semantic);
        for k in [1, 5, i64::MAX as usize] {
            let result = hits(
                &ws,
                &Query {
                    codes: filter.into_iter().map(String::from).collect(),
                    ..query("abc", k)
                },
            );
            assert_eq!(
                result
                    .iter()
                    .map(|h| (h.document.clone(), h.keyword_rank, h.semantic_rank))
                    .collect::<Vec<_>>(),
                expected
                    .iter()
                    .take(k.min(5))
                    .map(|(i, t)| (format!("{i:02}"), t.keyword_rank, t.semantic_rank))
                    .collect::<Vec<_>>()
            );
        }
    }
}
