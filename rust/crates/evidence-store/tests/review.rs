mod common;
use common::*;
use evidence_store::*;

fn exact(text: &str) {
    let root = Root::new("boundary");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    ws.apply(&[whole("a", 1, "INV-418", &["INV-418"], None, None)])
        .unwrap();
    let q = Query {
        text: text.into(),
        limit: 5,
        ..Default::default()
    };
    for a in [ws.lookup_code(&q), ws.query(&q)] {
        assert!(
            matches!(a, Ok(Answer::InsufficientEvidence { .. })),
            "{text}: {a:?}"
        );
    }
}
#[test]
fn refuse_joined_codes() {
    for text in [
        "INV-418//2",
        "INV-418/-2",
        "INV-418/_2",
        "INV-418\u{200b}\u{200b}9",
        "INV-418\u{2060}\u{200b}/9",
        "2026/INV-418",
        "A.INV-418",
        "7\u{200b}INV-418",
    ] {
        exact(text);
    }
}
#[test]
fn suffixes() {
    for suffix in [
        "/2",
        ".1",
        ":7",
        "+9",
        "#3",
        ",5",
        "\u{200b}9",
        "/INV-419",
        "/a",
    ] {
        exact(&format!("INV-418{suffix}"));
    }
    let root = Root::new("punctuation");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    ws.apply(&[whole("a", 1, "due", &["INV-418"], None, None)])
        .unwrap();
    for text in [
        "INV-418.",
        "INV-418?",
        "(INV-418)",
        "INV-418, INV-418?",
        "INV-418—коли?",
        "INV-418’s total",
        "INV-418's",
        "INV-418,INV-418",
        "«INV-418»?",
        "INV-418 — коли?",
        "INV-418\nдалі",
    ] {
        let q = Query {
            text: text.into(),
            limit: 1,
            ..Default::default()
        };
        for answer in [ws.query(&q), ws.lookup_code(&q)] {
            assert!(matches!(answer, Ok(Answer::Supported { .. })), "{text}");
        }
    }
}
#[test]
fn malformed_neighbor() {
    for text in ["INV-418 inv-999", "INV-418 INV-", "INV- INV-418"] {
        exact(text)
    }
}
#[test]
fn repair() {
    let root = Root::new("repair");
    let config = WorkspaceConfig {
        dimension: Some(2),
        embedding_model: Some("m".into()),
        ..Default::default()
    };
    let mut ws = open(&root, "a", config.clone());
    ws.apply(&[whole("bad", 1, "bad", &[], None, Some(vec![1., 0.]))])
        .unwrap();
    drop(ws);
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    db.execute("UPDATE chunks SET vector=x'00'", []).unwrap();
    drop(db);
    let mut ws = open(&root, "a", config);
    let q = Query {
        vector: Some(vec![1., 0.]),
        limit: 1,
        ..Default::default()
    };
    assert_eq!(ws.query(&q), Err(StoreError::Corrupt));
    ws.apply(&[whole("other", 1, "other", &[], None, None)])
        .unwrap();
    assert_eq!(ws.query(&q), Err(StoreError::Corrupt));
    ws.apply(&[whole("bad", 2, "fixed", &[], None, Some(vec![1., 0.]))])
        .unwrap();
    assert!(
        matches!(ws.query(&q).unwrap(), Answer::Candidates { citations, .. } if citations[0].quote == "fixed")
    );
}
#[test]
fn repeated_terms_do_not_reweight() {
    let root = Root::new("repeat");
    let mut ws = open(&root, "a", WorkspaceConfig::default());
    ws.apply(&[
        whole("a", 1, "payment due due", &[], None, None),
        whole("b", 1, "payment payment due", &[], None, None),
    ])
    .unwrap();
    for hybrid in [false, true] {
        let run = |text: &str| {
            let a = if hybrid {
                ws.query(&Query {
                    text: text.into(),
                    limit: 2,
                    ..Default::default()
                })
            } else {
                ws.keyword(text, None, 2, None)
            };
            let Answer::Candidates { citations, .. } = a.unwrap() else {
                panic!()
            };
            citations
        };
        assert_eq!(run("payment due"), run("payment payment due"));
        assert_eq!(run("payment due"), run("payment due due"));
    }
}
#[test]
fn compact_reports_committed_deletions_with_pinned_reader() {
    let root = Root::new("reader");
    let mut ws = open(&root, "a", WorkspaceConfig::default());
    ws.apply(&[
        whole("a", 1, "before", &[], None, None),
        whole("a", 2, "after", &[], Some("2026-01-01"), None),
    ])
    .unwrap();
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    db.execute_batch("BEGIN; SELECT * FROM chunks;").unwrap();
    assert_eq!(ws.compact("2026-01-01"), Ok(1));
    db.execute_batch("ROLLBACK").unwrap();
    ws.apply(&[whole("next", 1, "next", &[], None, None)])
        .unwrap();
    assert_eq!(
        std::fs::metadata(root.0.join("evidence-v2/61.sqlite-wal"))
            .unwrap()
            .len(),
        0
    );
}

fn damaged(mode: &str) {
    let root = Root::new("repair-same");
    let cfg = WorkspaceConfig {
        embedding_model: Some("m".into()),
        dimension: Some(2),
        ..Default::default()
    };
    let change = whole("bad", 1, "bad", &[], None, Some(vec![1., 0.]));
    let mut ws = open(&root, "a", cfg.clone());
    ws.apply(std::slice::from_ref(&change)).unwrap();
    drop(ws);
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    db.execute(
        "UPDATE chunks SET vector=?",
        [if mode == "write" {
            vec![1]
        } else {
            [f32::NAN.to_le_bytes(), 1f32.to_le_bytes()].concat()
        }],
    )
    .unwrap();
    drop(db);
    let mut ws = open(&root, "a", cfg);
    let mut update = VectorUpdate {
        document: "bad".into(),
        revision: 1,
        anchor: "body".into(),
        start: 0,
        end: 3,
        vector: vec![1., 0.],
    };
    match mode {
        "list" => {
            assert_eq!(ws.missing_vectors(1).unwrap()[0].document, "bad");
            return;
        }
        "write" => ws.apply(&[change]).unwrap(),
        _ => ws.set_vectors(std::slice::from_ref(&update)).unwrap(),
    };
    ws.wait_for_vectors().unwrap();
    assert!(ws.missing_vectors(1).unwrap().is_empty());
    update.vector = vec![0., 1.];
    assert!(matches!(
        ws.set_vectors(&[update]),
        Err(StoreError::Conflict { .. })
    ));
    assert!(matches!(
        ws.apply(&[whole("bad", 1, "bad", &[], None, Some(vec![0., 1.]))]),
        Err(StoreError::Conflict { .. })
    ));
}
#[test]
fn corrupt_list() {
    damaged("list")
}
#[test]
fn corrupt_repeat() {
    damaged("write")
}
#[test]
fn corrupt_set() {
    damaged("set")
}
