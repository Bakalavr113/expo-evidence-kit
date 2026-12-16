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

fn documents(ws: &Workspace, text: &str, vector: Option<Vec<f32>>) -> Vec<String> {
    let answer = ws
        .query(&Query {
            text: text.into(),
            vector,
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    match answer {
        Answer::Candidates { citations, .. } => citations.into_iter().map(|c| c.document).collect(),
        Answer::InsufficientEvidence { .. } => vec![],
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn only_malformed_codes_are_refused() {
    let root = Root::new("refusals");
    let mut config = WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    };
    let mut ws = open(&root, "invoices", config.clone());
    ws.apply(&[
        whole("vat", 1, "Ставка ПДВ-20 для готелів", &[], None, None),
        whole("note", 1, "when is inv-418 due", &[], None, None),
    ])
    .unwrap();
    assert_eq!(documents(&ws, "Яка ставка ПДВ-20?", None), ["vat"]);
    for text in [
        "when is inv-418 due",
        "when is INV-４１８ due",
        "when is INV-418-A due",
        "when is INV- due",
        "when are INV-1 and INV-2 due",
    ] {
        assert!(documents(&ws, text, None).is_empty(), "{text}");
    }
    config.code_pattern.as_mut().unwrap().prefix = "PO-".into();
    let mut ws = open(&root, "orders", config);
    ws.apply(&[whole("fair", 1, "Expo-2026 uses a po-box", &[], None, None)])
        .unwrap();
    for text in ["When does Expo-2026 open?", "Where is the po-box?"] {
        assert_eq!(documents(&ws, text, None), ["fair"], "{text}");
    }
}

#[test]
fn insertion_order_never_decides_a_tie() {
    let config = WorkspaceConfig {
        embedding_model: Some("fixture".into()),
        dimension: Some(2),
        ..Default::default()
    };
    // One document leads by words and the other by meaning, so their scores are equal.
    let mut pair = vec![
        whole("b-words", 1, "payment", &[], None, None),
        whole("a-meaning", 1, "other", &[], None, Some(vec![1., 0.])),
    ];
    // Identical vectors and text must also agree on which fifty survive.
    let mut same: Vec<_> = (0..60)
        .map(|i| {
            whole(
                &format!("{i:02}"),
                1,
                "payment",
                &[],
                None,
                Some(vec![1., 0.]),
            )
        })
        .collect();
    for pass in 0..2 {
        let root = Root::new("ties");
        let mut ws = open(&root, "pair", config.clone());
        for change in &pair {
            ws.apply(std::slice::from_ref(change)).unwrap();
        }
        let found = documents(&ws, "payment", Some(vec![1., 0.]));
        assert_eq!(found, ["a-meaning", "b-words"], "pass {pass}");
        let mut ws = open(&root, "same", config.clone());
        ws.apply(&same).unwrap();
        for vector in [None, Some(vec![1., 0.])] {
            let found = documents(&ws, "payment", vector.clone());
            assert_eq!(found, ["00", "01", "02", "03", "04"], "{vector:?}");
        }
        assert_eq!(documents(&ws, "", Some(vec![1., 0.]))[0], "00");
        pair.reverse();
        same.reverse();
    }
}

#[test]
fn a_cached_scope_follows_dates_codes_and_every_write() {
    let root = Root::new("scope");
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
    let unit = || Some(vec![1., 0.]);
    let found = |ws: &Workspace, as_of: Option<&str>, code: Option<&str>| {
        let q = Query {
            text: "due".into(),
            vector: unit(),
            codes: code.into_iter().map(Into::into).collect(),
            limit: 5,
            as_of: as_of.map(Into::into),
        };
        match ws.query(&q).unwrap() {
            Answer::Candidates { citations, .. } => citations
                .into_iter()
                .map(|c| (c.document, c.revision))
                .collect(),
            _ => vec![],
        }
    };
    let own = |id: &str, revision| (id.to_owned(), revision);
    ws.apply(&[
        whole("a", 1, "due", &["INV-1"], None, unit()),
        whole("a", 2, "due", &["INV-1"], Some("2027-01-01"), unit()),
        whole("b", 1, "due", &["INV-2"], None, unit()),
    ])
    .unwrap();
    for _ in 0..2 {
        assert_eq!(found(&ws, None, None), [own("a", 1), own("b", 1)]);
        assert_eq!(
            found(&ws, Some("2027-01-01"), None),
            [own("a", 2), own("b", 1)]
        );
        assert_eq!(found(&ws, None, Some("INV-2")), [own("b", 1)]);
    }
    assert_eq!(found(&ws, None, None).len(), 2);
    ws.apply(&[Change::Remove {
        id: "b".into(),
        revision: 2,
        effective_from: None,
    }])
    .unwrap();
    assert_eq!(found(&ws, None, None), [own("a", 1)]);
    // Deleted text leaves the index by itself. New text depends on a fresh scope.
    // Two documents, because SQLite gives the first one the row ID of the deleted one.
    ws.apply(&[
        whole("c", 1, "due", &["INV-3"], None, unit()),
        whole("d", 1, "due", &["INV-4"], None, unit()),
    ])
    .unwrap();
    assert_eq!(
        found(&ws, None, None),
        [own("a", 1), own("c", 1), own("d", 1)]
    );
    // Compaction keeps the rule in force but moves the undated answer.
    ws.compact("2027-01-01").unwrap();
    assert_eq!(found(&ws, None, None), [own("c", 1), own("d", 1)]);
}

#[test]
fn backfill_errors_name_the_update() {
    let root = Root::new("backfill");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("fixture".into()),
            dimension: Some(2),
            ..Default::default()
        },
    );
    ws.apply(&[whole("a", 1, "due", &[], None, None)]).unwrap();
    let update = |document: &str, vector: Vec<f32>| VectorUpdate {
        document: document.into(),
        revision: 1,
        anchor: "body".into(),
        start: 0,
        end: 3,
        vector,
    };
    let good = update("a", vec![1., 0.]);
    for bad in [update("gone", vec![1., 0.]), update("a", vec![1.])] {
        assert!(matches!(
            ws.set_vectors_indexed(&[good.clone(), bad]),
            Err((Some(1), StoreError::Invalid(_)))
        ));
    }
    assert_eq!(ws.missing_vectors(5).unwrap().len(), 1);
}
