//! A starting child process briefly inherits the workspace lock of this process. Keep tests
//! that start one in their own binary, or their neighbours can see BUSY.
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
