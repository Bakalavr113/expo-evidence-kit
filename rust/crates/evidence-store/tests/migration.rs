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
#[ignore = "R12 step 2: migrate evidence-v1 JSON workspaces"]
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
#[ignore = "R12 step 2: a corrupt row aborts migration without touching data"]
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
