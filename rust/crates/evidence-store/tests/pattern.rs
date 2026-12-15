mod common;
use common::*;
use evidence_store::*;

fn orders() -> CodePattern {
    CodePattern {
        prefix: "PO-".into(),
        body: CodeBody::Alphanumeric,
    }
}

fn options(root: &Root, pattern: CodePattern) -> OpenOptions {
    OpenOptions {
        root: root.0.clone(),
        workspace: "a".into(),
        config: WorkspaceConfig {
            code_pattern: Some(pattern),
            embedding_model: Some("test".into()),
            dimension: Some(2),
            ..Default::default()
        },
    }
}

fn lookup(store: &Workspace, text: &str) -> Option<String> {
    match store
        .query(&Query {
            text: text.into(),
            limit: 5,
            ..Default::default()
        })
        .unwrap()
    {
        Answer::Supported {
            reason: Reason::ExactCode,
            citations,
        } => Some(citations[0].document.clone()),
        Answer::InsufficientEvidence { .. } => None,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn orders_are_literal_and_ambiguous_matches_abstain() {
    let root = Root::new("orders");
    let mut store = Workspace::open(options(&root, orders())).unwrap();
    store
        .apply(&[whole(
            "mention",
            1,
            "mentions PO-A7",
            &["PO-A70"],
            None,
            None,
        )])
        .unwrap();
    assert_eq!(lookup(&store, "PO-A7"), None);
    store
        .apply(&[whole("order", 1, "Delivery", &["PO-A7"], None, None)])
        .unwrap();
    assert_eq!(lookup(&store, "PO-A7, PO-A7?").as_deref(), Some("order"));
    for text in [
        "PO-A7 PO-A70",
        "PO-0A7",
        "XPO-A7",
        "PO-A7-A",
        "PO-A7_2",
        "PO-A7\u{301}",
        "PO-Ａ7",
        "PO-A７",
        "РO-A7",
        "PО-A7",
        "po-A7",
        "PO-a7",
        "PO-",
    ] {
        assert_eq!(lookup(&store, text), None, "{text}");
    }
    for code in ["PO-", "PO-Ａ7", "PO-A７", "PO-A!", "INV-1"] {
        assert!(matches!(
            store.apply(&[whole("bad", 1, "x", &[code], None, None)]),
            Err(StoreError::Invalid(_))
        ));
    }
    store
        .apply(&[whole("duplicate", 1, "other", &["PO-A7"], None, None)])
        .unwrap();
    assert_eq!(lookup(&store, "PO-A7"), None);
    store
        .apply(&[Change::Remove {
            id: "duplicate".into(),
            revision: 2,
            effective_from: None,
        }])
        .unwrap();
    assert_eq!(lookup(&store, "PO-A7").as_deref(), Some("order"));
}

#[test]
fn migrate_all_revisions_preserving_vectors_and_tombstones() {
    let root = Root::new("migration");
    let old = options(&root, invoices());
    let new = options(&root, orders());
    let mut store = Workspace::open(old.clone()).unwrap();
    store
        .apply(&[
            whole("a", 1, "first", &["INV-1"], None, None),
            whole("a", 2, "latest", &["INV-2"], None, Some(vec![3., 4.])),
            whole("b", 1, "removed", &["INV-1"], None, None),
            Change::Remove {
                id: "b".into(),
                revision: 2,
                effective_from: None,
            },
            whole("a", 3, "scheduled", &["INV-3"], Some("2027-01-01"), None),
        ])
        .unwrap();
    drop(store);
    assert_eq!(
        Workspace::open(new.clone()).unwrap_err(),
        StoreError::ConfigMismatch
    );
    let mut store = Workspace::open(old.clone()).unwrap();
    assert_eq!(store.change_code_pattern(orders()).unwrap(), 4);
    assert_eq!(store.change_code_pattern(orders()).unwrap(), 0);
    assert_eq!(lookup(&store, "INV-2"), None);
    assert!(matches!(
        store.apply(&[whole("x", 1, "old", &["INV-1"], None, None)]),
        Err(StoreError::Invalid(_))
    ));
    store
        .apply(&[whole("x", 1, "new", &["PO-B2"], None, None)])
        .unwrap();
    drop(store);
    assert_eq!(
        Workspace::open(old).unwrap_err(),
        StoreError::ConfigMismatch
    );
    let store = Workspace::open(new).unwrap();
    assert_eq!(lookup(&store, "Where is PO-B2?").as_deref(), Some("x"));
    let row = store.read_row("a").unwrap().unwrap();
    assert_eq!(row.revision, 2);
    let section = row.section.unwrap();
    assert_eq!(section.text, "latest");
    assert!(section.code.is_empty());
    assert_eq!(store.keyword_ids("latest", None, 5).unwrap(), ["a"]);
    let tombstone = store.read_row("b").unwrap().unwrap();
    assert_eq!(tombstone.revision, 2);
    assert!(tombstone.section.is_none());
    assert_eq!(store.missing_vectors(5).unwrap().len(), 1);
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM revisions", [], |r| r
            .get::<_, usize>(0))
            .unwrap(),
        6
    );
    let bytes = db
        .query_row(
            "SELECT vector FROM chunks WHERE document='a' AND revision=2",
            [],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .unwrap();
    assert_eq!(
        bytes,
        [0.6_f32.to_le_bytes(), 0.8_f32.to_le_bytes()].concat()
    );
}

#[test]
fn metadata_failure_rolls_back_deletions_and_leaves_live_pattern_unchanged() {
    let root = Root::new("rollback");
    let old = options(&root, invoices());
    let mut store = Workspace::open(old.clone()).unwrap();
    store
        .apply(&[whole("a", 1, "terms", &["INV-1"], None, None)])
        .unwrap();
    assert!(matches!(
        store.change_code_pattern(CodePattern {
            prefix: "РO-".into(),
            ..orders()
        }),
        Err(StoreError::Invalid(_))
    ));
    let db = rusqlite::Connection::open(root.0.join("evidence-v2/61.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE UPDATE ON meta BEGIN SELECT RAISE(ABORT,'rollback'); END;",
    )
    .unwrap();
    assert!(store.change_code_pattern(orders()).is_err());
    assert_eq!(lookup(&store, "INV-1").as_deref(), Some("a"));
    store
        .apply(&[whole("b", 1, "terms", &["INV-2"], None, None)])
        .unwrap();
    drop(store);
    let reopened = Workspace::open(old).unwrap();
    assert_eq!(lookup(&reopened, "INV-1").as_deref(), Some("a"));
}

#[test]
fn narrowing_retains_compatible_postings_across_pages() {
    let root = Root::new("narrow");
    let mut store = Workspace::open(options(&root, orders())).unwrap();
    let mut codes: Vec<_> = (0..520).map(|i| format!("PO-{i}X")).collect();
    codes.extend(["PO-7".to_string(), "PO-99".to_string()]);
    let refs: Vec<_> = codes.iter().map(String::as_str).collect();
    store
        .apply(&[whole("x", 1, "x", &refs, None, None)])
        .unwrap();
    let digits = CodePattern {
        body: CodeBody::Digits,
        ..orders()
    };
    assert_eq!(store.change_code_pattern(digits.clone()).unwrap(), 520);
    drop(store);
    let store = Workspace::open(options(&root, digits)).unwrap();
    for code in ["PO-7", "PO-99"] {
        assert_eq!(lookup(&store, code).as_deref(), Some("x"));
    }
    assert!(
        store
            .keyword_ids("", Some("PO-519X"), 1)
            .unwrap()
            .is_empty()
    );
}

// Preserve the previous LexicalIndex boundary cases through the configured store.
#[test]
fn invoice_boundaries_require_one_distinct_code_and_one_active_document() {
    let root = Root::new("boundaries");
    let mut store = Workspace::open(options(&root, invoices())).unwrap();
    store
        .apply(&[whole("a", 1, "mentions INV-418", &["INV-4180"], None, None)])
        .unwrap();
    assert_eq!(lookup(&store, "INV-418"), None);
    let source = |id| whole(id, 1, "14 days", &["INV-418"], None, None);
    store.apply(&[source("z")]).unwrap();
    assert_eq!(lookup(&store, "INV-418, INV-418?").as_deref(), Some("z"));
    for text in [
        "INV-418 INV-4180",
        "INV-0418",
        "XINV-418",
        "INV-418-A",
        "INV-418_2",
        "INV-418\u{301}",
        "INV-４１８",
        "inv-418",
        "INV-",
    ] {
        assert_eq!(lookup(&store, text), None, "{text}");
    }
    store.apply(&[source("b")]).unwrap();
    assert_eq!(lookup(&store, "INV-418"), None);
    store
        .apply(&[Change::Remove {
            id: "b".into(),
            revision: 2,
            effective_from: None,
        }])
        .unwrap();
    assert_eq!(lookup(&store, "INV-418").as_deref(), Some("z"));
}
