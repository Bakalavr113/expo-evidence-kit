mod common;
use common::*;
use evidence_store::*;
fn gate(t: f32) -> GateConfig {
    GateConfig {
        kind: GateKind::Score,
        threshold: t,
        reranker: "model".into(),
    }
}
fn issued(ws: &Workspace) -> u64 {
    let Answer::Candidates { query_id, .. } = ws.keyword("payment", None, 5, None).unwrap() else {
        panic!()
    };
    query_id
}
#[test]
fn explicit_changes_are_atomic_and_retire_issued_queries() {
    let root = Root::new("reconfigure");
    let config = WorkspaceConfig {
        embedding_model: Some("old".into()),
        dimension: Some(2),
        gate: Some(gate(0.5)),
        ..Default::default()
    };
    let mut db = open(&root, "a", config.clone());
    db.apply(&[
        whole("a", 1, "payment", &[], None, Some(vec![1., 0.])),
        whole("b", 1, "dated", &[], Some("2027-01-01"), Some(vec![0., 1.])),
    ])
    .unwrap();
    let id = issued(&db);
    assert!(db.change_gate(Some(gate(f32::NAN))).is_err());
    assert!(matches!(
        db.verify(id, &[0.6]),
        Ok(Answer::Supported { .. })
    ));
    db.change_gate(Some(gate(0.8))).unwrap();
    assert_eq!(db.verify(id, &[0.9]), Err(StoreError::Closed));
    let id = issued(&db);
    assert!(matches!(
        db.verify(id, &[0.6]),
        Ok(Answer::InsufficientEvidence { .. })
    ));
    assert!(db.change_embedding_model("new".into(), 0).is_err());
    assert!(db.missing_vectors(5).unwrap().is_empty());
    let external = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    external
        .execute_batch(
            "CREATE TRIGGER fail BEFORE UPDATE OF vector ON chunks
             BEGIN SELECT RAISE(ABORT,'rollback'); END;",
        )
        .unwrap();
    assert!(db.change_embedding_model("new".into(), 3).is_err());
    assert!(db.missing_vectors(5).unwrap().is_empty());
    external.execute_batch("DROP TRIGGER fail").unwrap();
    drop(external);
    assert!(db.verify(id, &[1.]).is_ok());
    assert_eq!(db.change_embedding_model("new".into(), 3).unwrap(), 2);
    assert_eq!(db.verify(id, &[1.]), Err(StoreError::Closed));
    assert_eq!(
        db.missing_vectors_at(5, Some("2027-01-01")).unwrap().len(),
        2
    );
    let q = Query {
        vector: Some(vec![0., 1., 0.]),
        limit: 1,
        ..Default::default()
    };
    assert!(matches!(
        db.query(&q),
        Ok(Answer::InsufficientEvidence { .. })
    ));
    db.set_vectors(&[VectorUpdate {
        document: "a".into(),
        revision: 1,
        anchor: "body".into(),
        start: 0,
        end: 7,
        vector: vec![0., 1., 0.],
    }])
    .unwrap();
    assert!(matches!(db.query(&q), Ok(Answer::Candidates { .. })));
    drop(db);
    assert!(matches!(
        Workspace::open(OpenOptions {
            root: root.0.clone(),
            workspace: "a".into(),
            config
        }),
        Err(StoreError::ConfigMismatch)
    ));
    let mut db = open(
        &root,
        "a",
        WorkspaceConfig {
            embedding_model: Some("new".into()),
            dimension: Some(3),
            gate: Some(gate(0.8)),
            ..Default::default()
        },
    );
    assert!(matches!(db.query(&q), Ok(Answer::Candidates { .. })));
    db.change_gate(None).unwrap();
    assert!(matches!(
        db.verify(issued(&db), &[1.]),
        Ok(Answer::Candidates { .. })
    ));
}
