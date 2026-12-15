//! One-time import of evidence-v1 JSON workspaces (R12 step 2).
mod common;
use common::*;
use evidence_store::{Answer, Query, StoreError, Workspace, WorkspaceConfig};
use serde_json::json;
use std::{fs, path::PathBuf};

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Write rows in the evidence-v1 layout used by evidence-ffi's JSON session.
fn v1(root: &Root, workspace: &str, rows: &[serde_json::Value]) -> PathBuf {
    let dir = root.0.join("evidence-v1").join(hex(workspace));
    fs::create_dir_all(&dir).unwrap();
    for row in rows {
        let id = row["id"].as_str().unwrap();
        fs::write(dir.join(hex(id) + ".json"), row.to_string()).unwrap();
    }
    dir
}

fn config() -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    }
}

#[test]
fn migrates_active_rows_and_tombstones_once() {
    let root = Root::new("migrate");
    let dir = v1(
        &root,
        "hotel",
        &[
            json!({"id":"terms","revision":2,"section":{"text":"Payment is due in 14 days.","anchor":"p1","code":"INV-418"}}),
            json!({"id":"old","revision":5,"section":null}),
        ],
    );
    let mut store = open(&root, "hotel", config());
    let answer = store
        .query(&Query {
            text: "INV-418".into(),
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    let Answer::Supported { citations, .. } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(
        (citations[0].revision, citations[0].quote.as_str()),
        (2, "Payment is due in 14 days.")
    );
    // The tombstone keeps its revision: an older write is stale.
    let stale = whole("old", 4, "Resurrected text.", &[], None, None);
    assert_eq!(store.apply(&[stale]), Err(StoreError::Stale { index: 0 }));
    // Imported chunks have no vectors yet.
    assert_eq!(store.missing_vectors(10).unwrap().len(), 1);
    // The JSON directory is renamed, never deleted.
    assert!(!dir.exists());
    assert!(
        dir.with_file_name(format!("{}.migrated-v1", hex("hotel")))
            .exists()
    );
}

#[test]
fn corrupt_v1_row_leaves_both_layouts_untouched() {
    let root = Root::new("corrupt");
    let dir = v1(
        &root,
        "hotel",
        &[json!({"id":"terms","revision":1,"section":null})],
    );
    fs::write(dir.join(hex("broken") + ".json"), "{").unwrap();
    let result = Workspace::open(evidence_store::OpenOptions {
        root: root.0.clone(),
        workspace: "hotel".into(),
        config: config(),
    });
    assert_eq!(result.unwrap_err(), StoreError::Corrupt);
    assert!(dir.exists());
    assert!(
        !root
            .0
            .join("evidence-v2")
            .join(format!("{}.sqlite", hex("hotel")))
            .exists()
    );
}

#[test]
fn unmatched_codes_preserve_text_and_report_count_across_reopens() {
    let root = Root::new("unmatched");
    let rows = [
        json!({"id":"po","revision":4,"section":{"text":"Goods received","anchor":"p2","code":"PO-1"}}),
        json!({"id":"empty","revision":3,"section":{"text":"No code","anchor":"p3","code":""}}),
        json!({"id":"inv","revision":2,"section":{"text":"Invoice","anchor":"p4","code":"INV-1"}}),
    ];
    v1(&root, "hotel", &rows);
    for _ in 0..2 {
        let store = open(&root, "hotel", config());
        assert_eq!(store.migration_skipped_codes(), 1);
        assert_eq!(store.missing_vectors(10).unwrap().len(), 3);
        assert_eq!(store.keyword_ids("goods", None, 5).unwrap(), ["po"]);
        let row = store.read_row("po").unwrap().unwrap();
        assert_eq!(row.revision, 4);
        let section = row.section.unwrap();
        assert_eq!(section.text, "Goods received");
        assert_eq!(section.anchor, "p2");
        assert!(section.code.is_empty());
        assert!(store.keyword_ids("", Some("PO-1"), 5).unwrap().is_empty());
        assert_eq!(store.keyword_ids("", Some("INV-1"), 5).unwrap(), ["inv"]);
    }
}

#[test]
fn failed_import_leaves_no_database_or_sidecars_and_can_retry() {
    let root = Root::new("retry");
    let dir = v1(
        &root,
        "hotel",
        &[
            json!({"id":"ok","revision":1,"section":null}),
            json!({"id":"bad","revision":2}),
        ],
    );
    let options = evidence_store::OpenOptions {
        root: root.0.clone(),
        workspace: "hotel".into(),
        config: config(),
    };
    assert_eq!(
        Workspace::open(options.clone()).unwrap_err(),
        StoreError::Corrupt
    );
    assert!(dir.join(hex("bad") + ".json").exists());
    for file in fs::read_dir(root.0.join("evidence-v2")).unwrap() {
        assert_eq!(file.unwrap().path().extension().unwrap(), "lock");
    }
    v1(
        &root,
        "hotel",
        &[json!({"id":"bad","revision":2,"section":null})],
    );
    let store = Workspace::open(options).unwrap();
    assert_eq!(store.read_row("ok").unwrap().unwrap().revision, 1);
    assert_eq!(store.read_row("bad").unwrap().unwrap().revision, 2);
}

#[test]
fn migration_respects_live_writer_and_existing_archive() {
    let root = Root::new("busy");
    let dir = v1(
        &root,
        "hotel",
        &[json!({"id":"ok","revision":1,"section":null})],
    );
    let lock = fs::File::create(dir.join("writer")).unwrap();
    lock.lock().unwrap();
    let options = evidence_store::OpenOptions {
        root: root.0.clone(),
        workspace: "hotel".into(),
        config: config(),
    };
    assert_eq!(
        Workspace::open(options.clone()).unwrap_err(),
        StoreError::Busy
    );
    drop(lock);
    let archive = dir.with_extension("migrated-v1");
    fs::create_dir(&archive).unwrap();
    assert_eq!(Workspace::open(options).unwrap_err(), StoreError::Io);
    assert!(dir.exists() && archive.exists());
}

#[test]
fn reopen_finishes_interrupted_archive_without_reimporting() {
    let root = Root::new("interrupted");
    let source = v1(
        &root,
        "hotel",
        &[json!({"id":"terms","revision":2,"section":{"text":"Old","anchor":"p1","code":"INV-1"}})],
    );
    let mut store = open(&root, "hotel", config());
    store
        .apply(&[whole("terms", 3, "New", &["INV-1"], None, None)])
        .unwrap();
    drop(store);
    // Reproduce the layout after SQLite publication but before the directory rename.
    let archive = source.with_extension("migrated-v1");
    fs::rename(&archive, &source).unwrap();
    let store = open(&root, "hotel", config());
    assert_eq!(store.read_row("terms").unwrap().unwrap().revision, 3);
    assert!(archive.join(hex("terms") + ".json").exists());
    assert!(!source.exists());
}
