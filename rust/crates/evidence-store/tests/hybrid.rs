mod common;
use common::*;
use evidence_store::*;
#[test]
fn live_and_reopened_tiles_agree_after_backfill_pruning_and_compaction() {
    let root = Root::new("tiles");
    let config = WorkspaceConfig {
        embedding_model: Some("fixture".into()),
        dimension: Some(2),
        code_pattern: Some(invoices()),
        ..Default::default()
    };
    let mut ws = open(&root, "hotel", config.clone());
    let date = "2026-03-01";
    ws.apply(&[
        whole("a", 1, "before", &["INV-1"], None, Some(vec![1., 0.])),
        whole("a", 2, "after", &["INV-1"], Some(date), None),
        whole("b", 1, "after", &["INV-2"], None, Some(vec![1., 0.])),
    ])
    .unwrap();
    assert!(ws.missing_vectors(10).unwrap().is_empty());
    let c = ws
        .missing_vectors_at(10, Some(date))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(c.revision, 2);
    ws.set_vectors(&[VectorUpdate {
        document: c.document,
        revision: c.revision,
        anchor: c.anchor,
        start: c.start,
        end: c.end,
        vector: vec![0., 1.],
    }])
    .unwrap();
    let query = Query {
        text: "after absent".into(),
        codes: vec!["INV-1".into()],
        as_of: Some(date.into()),
        vector: Some(vec![1., 0.]),
        limit: 5,
    };
    let run = |ws: &Workspace| {
        let Answer::Candidates {
            citations,
            query_id,
        } = ws.query(&query).unwrap()
        else {
            panic!()
        };
        assert_eq!(citations.len(), 1);
        let hit = &citations[0];
        assert_eq!(
            (hit.revision, hit.keyword_rank, hit.semantic_rank),
            (2, Some(1), Some(1))
        );
        (citations, query_id)
    };
    let initial = run(&ws);
    ws.compact(date).unwrap();
    ws.apply(&[Change::Remove {
        id: "b".into(),
        revision: 2,
        effective_from: None,
    }])
    .unwrap();
    let live = run(&ws);
    assert_eq!(initial.0, live.0);
    drop(ws);
    let reopened = run(&open(&root, "hotel", config));
    assert_eq!(live.0, reopened.0);
    assert_ne!(initial.1, reopened.1);
}

#[test]
fn both_channels_filter_before_top_fifty() {
    let root = Root::new("top");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("fixture".into()),
            dimension: Some(2),
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    let mut changes: Vec<_> = (0..60)
        .map(|id| {
            whole(
                &id.to_string(),
                1,
                "due",
                &["INV-1"],
                None,
                Some(vec![1., 0.]),
            )
        })
        .collect();
    changes.push(whole(
        "eligible",
        1,
        "due tomorrow",
        &["INV-1", "INV-2"],
        None,
        Some(vec![-1., 0.]),
    ));
    ws.apply(&changes).unwrap();
    // Also outnumber the cutoff with future rows satisfying both required codes.
    ws.apply(
        &(0..60)
            .map(|id| {
                whole(
                    &format!("future-{id}"),
                    1,
                    "due",
                    &["INV-1", "INV-2"],
                    Some("2027-01-01"),
                    Some(vec![1., 0.]),
                )
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    ws.wait_for_vectors().unwrap();
    let mut q = Query {
        text: "due missing".into(),
        as_of: Some("2026-12-31".into()),
        codes: vec!["INV-1".into(), "INV-2".into()],
        limit: 20,
        ..Default::default()
    };
    for vector in [None, Some(vec![1., 0.])] {
        q.vector = vector;
        let Answer::Candidates { citations, .. } = ws.query_with_wait(&q, false).unwrap() else {
            panic!()
        };
        assert_eq!(citations.len(), 1);
        assert_eq!(citations[0].document, "eligible");
        assert_eq!(citations[0].keyword_rank, Some(1));
        assert_eq!(citations[0].semantic_rank, q.vector.as_ref().map(|_| 1));
    }
    q.codes.clear();
    let Answer::Candidates { citations, .. } = ws.query(&q).unwrap() else {
        panic!()
    };
    assert_eq!(citations.len(), 5);
}

#[test]
fn quoted_terms_and_bm25_ties_follow_source_order() {
    let root = Root::new("terms");
    let mut ws = open(&root, "hotel", WorkspaceConfig::default());
    let text = "tax-rate line_total";
    let mut first = whole("a", 1, text, &[], None, None);
    if let Change::Upsert {
        sections, chunks, ..
    } = &mut first
    {
        sections.push(Section {
            anchor: "appendix".into(),
            text: text.into(),
        });
        chunks.push(ChunkInput {
            anchor: "appendix".into(),
            start: 0,
            end: text.len(),
            vector: None,
        });
    }
    ws.apply(&[whole("z", 1, text, &[], None, None), first])
        .unwrap();
    for term in ["tax-rate", "line_total"] {
        let Answer::Candidates { citations, .. } = ws
            .query(&Query {
                text: term.into(),
                limit: 5,
                ..Default::default()
            })
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            citations
                .iter()
                .map(|c| (c.document.as_str(), c.anchor.as_str(), c.keyword_rank))
                .collect::<Vec<_>>(),
            [
                ("a", "body", Some(1)),
                ("a", "appendix", Some(2)),
                ("z", "body", Some(3))
            ]
        );
    }
}
