mod common;
use common::*;
use evidence_store::*;
use std::{process::Command, time::Duration};

fn config() -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    }
}
fn query() -> Query {
    Query {
        text: "INV-1?".into(),
        limit: 1,
        ..Default::default()
    }
}

#[test]
fn lock_and_metadata_survive_reopen() {
    let root = Root::new("lock");
    let mut options = OpenOptions {
        root: root.0.clone(),
        workspace: "é".into(),
        config: config(),
    };
    let first = Workspace::open(options.clone()).unwrap();
    assert!(root.0.join("evidence-v2/c3a9.sqlite").exists());
    assert_eq!(
        Workspace::open(options.clone()).unwrap_err(),
        StoreError::Busy
    );
    drop(first);
    options.config.analyzer = Analyzer::Ukrainian;
    assert_eq!(
        Workspace::open(options).unwrap_err(),
        StoreError::ConfigMismatch
    );
    open(&root, "é", config());
}

#[test]
fn mandatory_codes_ambiguity_and_exclusions_follow_effective_revision() {
    let root = Root::new("filters");
    let mut ws = open(&root, "test", config());
    ws.apply(&[
        whole("a", 1, "alpha", &["INV-1", "INV-2"], None, None),
        whole("b", 1, "beta", &["INV-1"], None, None),
        whole("a", 2, "other", &["INV-3"], Some("2028-02-29"), None),
        Change::Remove {
            id: "b".into(),
            revision: 2,
            effective_from: Some("2028-02-29".into()),
        },
    ])
    .unwrap();
    assert!(matches!(
        ws.query(&query()).unwrap(),
        Answer::InsufficientEvidence { .. }
    ));
    let filtered = Query {
        codes: vec!["INV-2".into()],
        ..query()
    };
    assert!(
        matches!(ws.query(&filtered).unwrap(),Answer::Supported{citations,..} if citations[0].document=="a")
    );
    let dated = Query {
        as_of: Some("2028-02-29".into()),
        ..query()
    };
    assert_eq!(
        ws.query(&dated).unwrap(),
        Answer::InsufficientEvidence {
            excluded_deleted: 1,
            excluded_superseded: 1,
            ambiguous: 0,
        }
    );
    assert_eq!(
        ws.apply(&[whole("a", 2, "other", &["INV-3"], None, None)]),
        Err(StoreError::Conflict { index: 0 })
    );
}

#[test]
fn validation_precedes_writes_and_preserves_utf8_and_index() {
    let root = Root::new("validation");
    let mut ws = open(
        &root,
        "a",
        WorkspaceConfig {
            embedding_model: Some("test".into()),
            dimension: Some(2),
            ..config()
        },
    );
    let mut good = whole("a", 1, "€days", &["INV-1"], None, Some(vec![3., 4.]));
    if let Change::Upsert { chunks, .. } = &mut good {
        chunks[0].start = 3;
    }
    let mut bad = good.clone();
    if let Change::Upsert { chunks, .. } = &mut bad {
        chunks[0].start = 1;
    }
    for invalid in [
        bad,
        whole("x", 1, "x", &["INV-１"], None, None),
        whole("x", 1, "x", &[], Some("2027-02-29"), None),
        whole("x", 1, "x", &[], None, Some(vec![0., 0.])),
        whole("x", 1, "x", &[], None, Some(vec![f32::NAN, 1.])),
    ] {
        assert!(matches!(
            ws.apply(&[good.clone(), invalid]),
            Err(StoreError::Invalid(_))
        ));
    }
    assert!(ws.apply(&vec![good.clone(); 101]).is_err());
    assert!(matches!(
        ws.query(&query()).unwrap(),
        Answer::InsufficientEvidence { .. }
    ));
    ws.apply(&[good]).unwrap();
    assert!(
        matches!(ws.query(&query()).unwrap(),Answer::Supported{citations,..} if citations[0].quote=="days" && citations[0].start==3)
    );
    drop(ws);
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    let count = || {
        db.query_row(
            "SELECT count(*) FROM chunk_terms WHERE chunk_terms MATCH 'days'",
            [],
            |r| r.get::<_, usize>(0),
        )
        .unwrap()
    };
    assert_eq!(count(), 1);
    db.execute("DELETE FROM chunks", []).unwrap();
    assert_eq!(count(), 0);
}

// The original acceptance child uses --ignored. Exercise a confirmed writer
// in normal CI runs too, requiring recovery of a complete two-document batch.
#[test]
fn recover_committed_batch_after_kill() {
    const CHILD: &str = "T1_BATCH_CHILD";
    if let Some(path) = std::env::var_os(CHILD) {
        let root = Root(path.into());
        let mut ws = open(&root, "test", config());
        for rev in 1..=u64::MAX {
            ws.apply(&[
                whole("a", rev, &rev.to_string(), &["INV-1"], None, None),
                whole("b", rev, &rev.to_string(), &["INV-2"], None, None),
            ])
            .unwrap();
            if rev == 1 {
                std::fs::write(root.0.join("ready"), []).unwrap();
            }
        }
        return;
    }
    let root = Root::new("kill");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "recover_committed_batch_after_kill"])
        .env(CHILD, &root.0)
        .spawn()
        .unwrap();
    for _ in 0..500 {
        if root.0.join("ready").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(30));
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(root.0.join("ready").exists());
    let ws = open(&root, "test", config());
    let read = |code: &str| {
        let Answer::Supported { citations, .. } = ws
            .query(&Query {
                text: code.into(),
                ..query()
            })
            .unwrap()
        else {
            panic!("missing committed row")
        };
        assert_eq!(citations[0].quote, citations[0].revision.to_string());
        citations[0].revision
    };
    assert_eq!(read("INV-1"), read("INV-2"));
}

#[test]
fn vector_backfill_is_atomic_and_durable() {
    let root = Root::new("vectors");
    let reopen = || {
        open(
            &root,
            "vectors",
            WorkspaceConfig {
                embedding_model: Some("fixture".into()),
                dimension: Some(2),
                ..config()
            },
        )
    };
    let mut ws = reopen();
    ws.apply(&[whole("a", 1, "hello", &[], None, None)])
        .unwrap();
    assert_eq!(ws.missing_vectors(10).unwrap().len(), 1);
    let update = VectorUpdate {
        document: "a".into(),
        revision: 1,
        anchor: "body".into(),
        start: 0,
        end: 5,
        vector: vec![3., 4.],
    };
    let different = VectorUpdate {
        vector: vec![1., 0.],
        ..update.clone()
    };
    assert!(matches!(
        ws.set_vectors(&[
            update.clone(),
            VectorUpdate {
                end: 4,
                ..update.clone()
            }
        ]),
        Err(StoreError::Invalid(_))
    ));
    assert_eq!(
        ws.set_vectors(&[update.clone(), different.clone()]),
        Err(StoreError::Conflict { index: 1 })
    );
    assert_eq!(ws.missing_vectors(10).unwrap().len(), 1);
    ws.set_vectors(std::slice::from_ref(&update)).unwrap();
    drop(ws);
    let mut ws = reopen();
    assert!(ws.missing_vectors(10).unwrap().is_empty());
    assert_eq!(
        ws.set_vectors(&[different]),
        Err(StoreError::Conflict { index: 0 })
    );
    ws.set_vectors(&[update]).unwrap();
}

#[test]
fn backfill_filters_history_and_rolls_back_invalid_batches() {
    let root = Root::new("backfill");
    let mut store = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("fixture".into()),
            dimension: Some(2),
            ..config()
        },
    );
    store
        .apply(&[
            whole("a", 1, "stale", &[], None, None),
            whole("a", 2, "now", &[], None, None),
            whole("a", 3, "later", &[], Some("2027-01-01"), None),
            whole("b", 1, "old", &[], None, None),
            Change::Remove {
                id: "b".into(),
                revision: 2,
                effective_from: None,
            },
            whole("c", 1, "yes", &[], None, Some(vec![0., 1.])),
        ])
        .unwrap();
    let valid = VectorUpdate {
        document: "a".into(),
        revision: 2,
        anchor: "body".into(),
        start: 0,
        end: 3,
        vector: vec![1., 0.],
    };
    for vector in [vec![0., 0.], vec![f32::NAN, 0.], vec![1.]] {
        assert!(matches!(
            store.set_vectors(&[
                valid.clone(),
                VectorUpdate {
                    vector,
                    ..valid.clone()
                }
            ]),
            Err(StoreError::Invalid(_))
        ));
    }
    let conflict = VectorUpdate {
        document: "c".into(),
        revision: 1,
        ..valid.clone()
    };
    assert_eq!(
        store.set_vectors(&[valid, conflict]),
        Err(StoreError::Conflict { index: 1 })
    );
    assert!(store.missing_vectors(0).unwrap().is_empty());
    let missing = store.missing_vectors(10).unwrap();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].quote, "now");
}

#[test]
fn first_open_cleans_only_its_locked_stage_and_rejects_truncation() {
    let root = Root::new("first-open");
    let dir = root.0.join("evidence-v2");
    let stage = dir.join("61.staging");
    let other = dir.join("62.staging");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(stage.join("workspace.sqlite"), []).unwrap();
    let options = OpenOptions {
        root: root.0.clone(),
        workspace: "a".into(),
        config: config(),
    };
    let first = Workspace::open(options.clone()).unwrap();
    assert!(!stage.exists() && other.exists());
    std::fs::create_dir(&stage).unwrap();
    assert_eq!(
        Workspace::open(options.clone()).unwrap_err(),
        StoreError::Busy
    );
    assert!(stage.exists());
    drop(first);
    drop(Workspace::open(options.clone()).unwrap());
    assert!(!stage.exists());
    let db = dir.join("61.sqlite");
    for bytes in [&b""[..], b"SQLite format 3"] {
        std::fs::write(&db, bytes).unwrap();
        assert_eq!(
            Workspace::open(options.clone()).unwrap_err(),
            StoreError::Corrupt
        );
        assert_eq!(std::fs::read(&db).unwrap(), bytes);
    }
}

#[test]
fn enable_embeddings_once_and_backfill_after_reopen() {
    let root = Root::new("enable");
    let mut ws = open(&root, "hotel", config());
    ws.apply(&[whole("a", 1, "hello", &["INV-1"], None, None)])
        .unwrap();
    drop(ws);
    let with_model = WorkspaceConfig {
        embedding_model: Some("fixture".into()),
        dimension: Some(2),
        ..config()
    };
    let reopen = |config| {
        Workspace::open(OpenOptions {
            root: root.0.clone(),
            workspace: "hotel".into(),
            config,
        })
    };
    let mismatch = WorkspaceConfig {
        analyzer: Analyzer::Ukrainian,
        ..with_model.clone()
    };
    assert_eq!(reopen(mismatch).unwrap_err(), StoreError::ConfigMismatch);
    drop(reopen(config()).unwrap());
    let mut ws = reopen(with_model.clone()).unwrap();
    let [chunk]: [ChunkRef; 1] = ws.missing_vectors(10).unwrap().try_into().unwrap();
    ws.set_vectors(&[VectorUpdate {
        document: chunk.document,
        revision: chunk.revision,
        anchor: chunk.anchor,
        start: chunk.start,
        end: chunk.end,
        vector: vec![0., 1.],
    }])
    .unwrap();
    drop(ws);
    for other in [
        config(),
        WorkspaceConfig {
            dimension: Some(3),
            ..with_model.clone()
        },
        WorkspaceConfig {
            embedding_model: Some("changed".into()),
            ..with_model.clone()
        },
    ] {
        assert_eq!(reopen(other).unwrap_err(), StoreError::ConfigMismatch);
    }
    let ws = reopen(with_model).unwrap();
    assert!(ws.missing_vectors(10).unwrap().is_empty());
    assert!(matches!(
        ws.query(&query()).unwrap(),
        Answer::Supported { .. }
    ));
}
