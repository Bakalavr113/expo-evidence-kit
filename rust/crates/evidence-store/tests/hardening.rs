//! Regressions found in the review of T1-T4.
mod common;
use common::*;
use evidence_store::*;

fn config() -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    }
}
fn with_vectors() -> WorkspaceConfig {
    WorkspaceConfig {
        embedding_model: Some("fixture".into()),
        dimension: Some(2),
        ..config()
    }
}
fn plain(id: &str, revision: u64, text: &str) -> Change {
    whole(id, revision, text, &[], None, None)
}
fn ask(store: &Workspace, date: Option<&str>) -> Result<Answer, StoreError> {
    store.query(&Query {
        text: "INV-1".into(),
        limit: 5,
        as_of: date.map(Into::into),
        ..Default::default()
    })
}
fn quote(store: &Workspace, date: Option<&str>) -> Option<String> {
    match ask(store, date).unwrap() {
        Answer::Supported { citations, .. } => Some(citations[0].quote.clone()),
        _ => None,
    }
}
const FORCE: ApplyOptions = ApplyOptions {
    supersede_scheduled: true,
};

#[test]
fn a_correction_cannot_silently_cancel_a_scheduled_change() {
    let root = Root::new("scheduled");
    let mut store = open(&root, "a", config());
    let terms = |rev, text, date| whole("terms", rev, text, &["INV-1"], date, None);
    store
        .apply(&[
            terms(1, "30 days", None),
            terms(2, "14 days", Some("2027-01-01")),
        ])
        .unwrap();
    // Undated, or dated before the scheduled change: both would hide it forever.
    for date in [None, Some("2026-12-20")] {
        assert_eq!(
            store.apply(&[plain("other", 1, "x"), terms(3, "30 days fixed", date)]),
            Err(StoreError::ScheduledConflict { index: 1 })
        );
    }
    let removal = Change::Remove {
        id: "terms".into(),
        revision: 3,
        effective_from: None,
    };
    assert_eq!(
        store.apply(std::slice::from_ref(&removal)),
        Err(StoreError::ScheduledConflict { index: 0 })
    );
    assert!(store.read_row("other").unwrap().is_none());
    assert_eq!(quote(&store, Some("2027-02-01")).unwrap(), "14 days");
    // Replacing it on the same date, or adding a later one, cancels nothing.
    store
        .apply(&[
            terms(3, "10 days", Some("2027-01-01")),
            terms(4, "7 days", Some("2028-01-01")),
        ])
        .unwrap();
    assert_eq!(quote(&store, Some("2026-06-01")).unwrap(), "30 days");
    assert_eq!(quote(&store, Some("2027-02-01")).unwrap(), "10 days");
    assert_eq!(quote(&store, Some("2028-02-01")).unwrap(), "7 days");
    // The host may cancel on purpose.
    store.apply_with(&[removal_at(5)], FORCE).unwrap();
    assert_eq!(quote(&store, Some("2028-02-01")), None);
}
fn removal_at(revision: u64) -> Change {
    Change::Remove {
        id: "terms".into(),
        revision,
        effective_from: None,
    }
}

#[test]
fn ranking_depends_only_on_active_text() {
    let rank = |revisions: u64| {
        let root = Root::new("rank");
        let mut store = open(&root, "a", config());
        store
            .apply(&[
                plain("a", 1, "alpha beta beta"),
                plain("b", 1, "alpha alpha beta"),
            ])
            .unwrap();
        for i in 0..5 {
            store
                .apply(&[plain(&format!("y{i}"), 1, "alpha only")])
                .unwrap();
        }
        for i in 0..20 {
            store
                .apply(&[plain(&format!("x{i}"), 1, "other words")])
                .unwrap();
        }
        for rev in 1..=revisions {
            store.apply(&[plain("d", rev, "beta zeta")]).unwrap();
        }
        store.apply(&[plain("d", revisions + 1, "gamma")]).unwrap();
        store.keyword_ids("alpha beta", None, 5).unwrap()
    };
    assert_eq!(rank(1), rank(60));
}

#[test]
fn apostrophes_are_equivalent_in_text_but_never_in_codes() {
    let root = Root::new("apostrophe");
    let mut store = open(&root, "a", config());
    let forms = ["об'єкт", "об’єкт", "обʼєкт"];
    for (i, form) in forms.iter().enumerate() {
        store
            .apply(&[plain(&format!("d{i}"), 1, &format!("Здати {form} вчасно"))])
            .unwrap();
    }
    store
        .apply(&[plain("e", 1, "The supplier's invoice")])
        .unwrap();
    for form in forms {
        assert_eq!(store.keyword_ids(form, None, 5).unwrap().len(), 3, "{form}");
    }
    assert_eq!(store.keyword_ids("supplier", None, 5).unwrap(), ["e"]);
    assert!(matches!(
        store.apply(&[whole("c", 1, "x", &["INV-1ʼ"], None, None)]),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
fn vowel_signs_distinguish_words() {
    let root = Root::new("marks");
    let mut store = open(&root, "a", config());
    store
        .apply(&[
            plain("day", 1, "दिन"),
            plain("gift", 1, "दान"),
            plain("water", 1, "น้ำ"),
            plain("aunt", 1, "น้า"),
        ])
        .unwrap();
    for (word, id) in [
        ("दिन", "day"),
        ("दान", "gift"),
        ("น้ำ", "water"),
        ("น้า", "aunt"),
    ] {
        assert_eq!(store.keyword_ids(word, None, 5).unwrap(), [id], "{word}");
    }
}

#[test]
fn several_documents_with_one_code_are_reported_as_ambiguous() {
    let root = Root::new("ambiguous");
    let mut store = open(&root, "a", config());
    store
        .apply(&[
            whole("invoice", 1, "Invoice", &["INV-1"], None, None),
            whole("credit", 1, "Credit note", &["INV-1"], None, None),
        ])
        .unwrap();
    let Answer::InsufficientEvidence { ambiguous, .. } = ask(&store, None).unwrap() else {
        panic!()
    };
    assert_eq!(ambiguous, 2);
}

#[test]
fn repeating_a_write_fills_a_missing_vector_or_conflicts() {
    let root = Root::new("retry-vector");
    let mut store = open(&root, "a", with_vectors());
    let doc = |v| whole("a", 1, "hello", &[], None, v);
    store.apply(&[doc(None)]).unwrap();
    store.apply(&[doc(Some(vec![3., 4.]))]).unwrap();
    assert!(store.missing_vectors(5).unwrap().is_empty());
    store.apply(&[doc(Some(vec![3., 4.])), doc(None)]).unwrap();
    assert_eq!(
        store.apply(&[plain("b", 1, "x"), doc(Some(vec![1., 0.]))]),
        Err(StoreError::Conflict { index: 1 })
    );
    assert!(store.read_row("b").unwrap().is_none());
}

/// Bytes of every file of the workspace, including the write-ahead log.
fn raw(root: &Root) -> Vec<u8> {
    std::fs::read_dir(root.0.join("evidence-v2"))
        .unwrap()
        .flat_map(|f| std::fs::read(f.unwrap().path()).unwrap())
        .collect()
}
fn contains(bytes: &[u8], needle: &str) -> bool {
    // FTS5 stores lowercase terms with shared prefixes removed, so look for a tail.
    [needle.to_owned(), needle.to_lowercase()[4..].to_owned()]
        .iter()
        .any(|n| bytes.windows(n.len()).any(|w| w == n.as_bytes()))
}

#[test]
fn compaction_erases_text_and_refuses_earlier_dates() {
    let root = Root::new("compact");
    let mut store = open(&root, "a", config());
    let secret = |id: &str, rev, text: &str, date| whole(id, rev, text, &["INV-1"], date, None);
    store
        .apply(&[
            secret("gone", 1, "ZEBRASALARY", None),
            secret("dated", 1, "QUOKKATERMS", None),
            secret("dated", 2, "current rule", Some("2027-01-01")),
            secret("dated", 3, "future rule", Some("2028-01-01")),
            plain("keep", 1, "untouched words"),
        ])
        .unwrap();
    store
        .apply(&[Change::Remove {
            id: "gone".into(),
            revision: 2,
            effective_from: Some("2026-12-01".into()),
        }])
        .unwrap();
    assert_eq!(
        store
            .keyword_ids_at("quokkaterms", None, 5, Some("2026-12-31"))
            .unwrap(),
        ["dated"]
    );
    assert_eq!(store.compact("2027-01-01").unwrap(), 2);
    assert_eq!(store.compact("2027-01-01").unwrap(), 0);
    let bytes = raw(&root);
    for text in ["ZEBRASALARY", "QUOKKATERMS"] {
        assert!(!contains(&bytes, text), "{text} is still on disk");
    }
    assert_eq!(quote(&store, Some("2027-01-01")).unwrap(), "current rule");
    assert_eq!(quote(&store, Some("2028-01-01")).unwrap(), "future rule");
    assert_eq!(store.keyword_ids("untouched", None, 5).unwrap(), ["keep"]);
    // An undated query must not fall back to the erased rule.
    assert_eq!(quote(&store, None), None);

    let early = Some("2026-12-31");
    assert_eq!(ask(&store, early), Err(StoreError::HistoryCompacted));
    assert_eq!(
        store.read_row_at("dated", early),
        Err(StoreError::HistoryCompacted)
    );
    assert_eq!(
        store.keyword_ids_at("rule", None, 5, early),
        Err(StoreError::HistoryCompacted)
    );
    assert_eq!(
        store.compact("2026-12-31"),
        Err(StoreError::HistoryCompacted)
    );
    assert!(matches!(store.compact("soon"), Err(StoreError::Invalid(_))));
    assert_eq!(
        store.apply(&[secret("gone", 1, "back", None)]),
        Err(StoreError::Stale { index: 0 })
    );
    // A change already in force is no longer "scheduled", a later one still is.
    assert_eq!(
        store.apply(&[secret("dated", 4, "fix", None)]),
        Err(StoreError::ScheduledConflict { index: 0 })
    );
    store.compact("2028-01-01").unwrap();
    store.apply(&[secret("dated", 4, "fix", None)]).unwrap();
    drop(store);
    let store = open(&root, "a", config());
    assert_eq!(ask(&store, early), Err(StoreError::HistoryCompacted));
    assert_eq!(quote(&store, None).unwrap(), "fix");
}

#[test]
fn replaced_text_is_erased_and_close_leaves_no_log() {
    let root = Root::new("erase");
    let mut store = open(&root, "a", config());
    store.apply(&[plain("a", 1, "ZEBRASALARY")]).unwrap();
    store.apply(&[plain("a", 2, "replacement")]).unwrap();
    drop(store);
    assert!(!root.0.join("evidence-v2/61.sqlite-wal").exists());
    assert!(contains(&raw(&root), "replacement"));
    // Only the caller's content hash may outlive the text; compaction drops it too.
    let mut store = open(&root, "a", config());
    store.compact("2026-12-16").unwrap();
    drop(store);
    assert!(!contains(&raw(&root), "ZEBRASALARY"));
}

#[test]
fn upgrades_a_version_2_database_in_place() {
    let root = Root::new("upgrade");
    let dir = root.0.join("evidence-v2");
    std::fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("61.sqlite")).unwrap();
    db.execute_batch(include_str!("schema-v2.sql")).unwrap();
    db.execute_batch(
        "INSERT INTO meta VALUES ('schema_version','2'),('analyzer','plain'),
           ('code_pattern','digits:INV-'),('migration_skipped_codes','3');
         INSERT INTO revisions VALUES ('a',1,NULL,'h1'),('a',2,NULL,'h2'),('b',1,NULL,'h'),
           ('b',2,NULL,NULL),('c',1,NULL,'h'),('c',2,'2027-01-01','h');
         INSERT INTO chunks(document,revision,ordinal,anchor,start,end,quote,terms) VALUES
           ('a',1,0,'p',0,9,'ZEBRAOLDS','zebraolds'),('a',2,0,'p',0,11,'обʼєкт','обʼєкт'),
           ('b',1,0,'p',0,5,'gone!','gone'),('c',1,0,'p',0,3,'now','now'),
           ('c',2,0,'p',0,5,'later','later');
         INSERT INTO codes VALUES ('INV-1','a',2);",
    )
    .unwrap();
    drop(db);
    for _ in 0..2 {
        let store = open(&root, "a", config());
        assert_eq!(store.migration_skipped_codes(), 3);
        assert_eq!(store.keyword_ids("об'єкт", None, 5).unwrap(), ["a"]);
        assert_eq!(quote(&store, None).unwrap(), "обʼєкт");
        assert!(store.keyword_ids("zebraolds", None, 5).unwrap().is_empty());
        assert_eq!(
            store
                .keyword_ids_at("later", None, 5, Some("2027-01-01"))
                .unwrap(),
            ["c"]
        );
        drop(store);
        assert!(!contains(&raw(&root), "ZEBRAOLDS"));
    }
    let db = rusqlite::Connection::open(dir.join("61.sqlite")).unwrap();
    db.execute("UPDATE meta SET value='99' WHERE key='schema_version'", [])
        .unwrap();
    drop(db);
    let newer = Workspace::open(OpenOptions {
        root: root.0.clone(),
        workspace: "a".into(),
        config: config(),
    });
    assert_eq!(newer.unwrap_err(), StoreError::ConfigMismatch);
}

#[test]
fn the_v1_archive_is_deleted_only_on_request() {
    let root = Root::new("archive");
    let source = root.0.join("evidence-v1/61");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("61.json"),
        r#"{"id":"a","revision":1,"section":null}"#,
    )
    .unwrap();
    let store = open(&root, "a", config());
    let archive = root.0.join("evidence-v1/61.migrated-v1");
    assert!(archive.exists());
    assert_eq!(store.delete_v1_archive(), Ok(true));
    assert!(!archive.exists());
    assert_eq!(store.delete_v1_archive(), Ok(false));
}
