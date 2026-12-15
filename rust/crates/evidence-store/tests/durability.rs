//! A process killed during writes leaves either the old or the new revision.
//!
//! The parent re-runs this test binary as a child that writes revisions in a loop,
//! kills it with SIGKILL at varying moments, reopens the workspace and checks that
//! the stored quote belongs to the stored revision. No crash hooks are needed.
mod common;
use common::*;
use evidence_store::{Answer, Query, WorkspaceConfig};
use std::{process::Command, time::Duration};

const CHILD: &str = "EVIDENCE_STORE_DURABILITY_ROOT";

fn config() -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    }
}

fn text(revision: u64) -> String {
    format!("Payment is due in {revision} days.")
}

#[test]
fn killed_writer_never_leaves_a_partial_revision() {
    if let Ok(path) = std::env::var(CHILD) {
        // Child: write forever until killed.
        let root = Root(path.into());
        let mut store = open(&root, "hotel", config());
        for revision in 1..=u64::MAX {
            store
                .apply(&[whole(
                    "terms",
                    revision,
                    &text(revision),
                    &["INV-418"],
                    None,
                    None,
                )])
                .unwrap();
        }
        std::mem::forget(root);
        return;
    }
    let mut recovered = false;
    for round in 0..20u64 {
        let root = Root::new("durability");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "killed_writer_never_leaves_a_partial_revision",
                "--include-ignored",
                "--nocapture",
            ])
            .env(CHILD, &root.0)
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(50 + round * 37));
        child.kill().unwrap();
        child.wait().unwrap();
        let store = open(&root, "hotel", config());
        match store
            .query(&Query {
                text: "INV-418".into(),
                limit: 5,
                ..Default::default()
            })
            .unwrap()
        {
            Answer::Supported { citations, .. } => {
                recovered = true;
                assert_eq!(citations[0].quote, text(citations[0].revision));
            }
            Answer::InsufficientEvidence { .. } => {} // killed before the first commit
            other => panic!("{other:?}"),
        }
    }
    assert!(recovered, "no round recovered a committed revision");
}
