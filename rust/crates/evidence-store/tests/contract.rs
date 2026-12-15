//! fixtures/cases.json through the store: revisions, reopen, deletion and isolation.
mod common;
use common::*;
use evidence_store::{Answer, Change, Query, Reason, StoreError, WorkspaceConfig};
use std::collections::BTreeMap;

fn config() -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        ..Default::default()
    }
}

#[test]
#[ignore = "R12 step 1: evidence-store schema, apply and exact code query"]
fn invoice_fixture_replays_through_the_store() {
    let root = Root::new("contract");
    let cases = fixture("cases.json");
    let mut open_workspaces = BTreeMap::new();
    let mut checked = 0;
    for step in cases["steps"].as_array().unwrap() {
        let ws = step["workspace"].as_str().unwrap();
        let op = step["op"].as_str().unwrap();
        if op == "reopen" {
            open_workspaces.remove(ws);
        }
        let store = open_workspaces
            .entry(ws.to_owned())
            .or_insert_with(|| open(&root, ws, config()));
        match op {
            "upsert" => store
                .apply(&[whole(
                    step["id"].as_str().unwrap(),
                    step["revision"].as_u64().unwrap(),
                    step["quote"].as_str().unwrap(),
                    &[step["code"].as_str().unwrap()],
                    None,
                    None,
                )])
                .unwrap(),
            "remove" => store
                .apply(&[Change::Remove {
                    id: step["id"].as_str().unwrap().into(),
                    revision: step["revision"].as_u64().unwrap(),
                    effective_from: None,
                }])
                .unwrap(),
            "reopen" => {}
            "search" | "ask" => {
                let answer = store
                    .query(&Query {
                        text: step["query"].as_str().unwrap().into(),
                        limit: 5,
                        ..Default::default()
                    })
                    .unwrap();
                if step["expected"] == "insufficient_evidence" {
                    assert!(
                        matches!(answer, Answer::InsufficientEvidence { .. }),
                        "{step}: {answer:?}"
                    );
                } else {
                    let Answer::Supported {
                        reason: Reason::ExactCode,
                        citations,
                    } = answer
                    else {
                        panic!("{step}: {answer:?}");
                    };
                    let hit = &citations[0];
                    assert_eq!(hit.workspace, ws);
                    assert_eq!(
                        serde_json::json!([hit.document, hit.revision, hit.quote]),
                        step["expected"]
                    );
                }
                checked += 1;
            }
            other => panic!("unknown op {other}"),
        }
    }
    assert_eq!(checked, 7);
}

#[test]
#[ignore = "R12 step 1: revision rules and batch rollback"]
fn stale_conflict_and_idempotent_writes_roll_back_the_whole_batch() {
    let root = Root::new("revisions");
    let mut store = open(&root, "hotel", config());
    let v2 = whole(
        "terms",
        2,
        "Payment is due in 14 days.",
        &["INV-418"],
        None,
        None,
    );
    store.apply(std::slice::from_ref(&v2)).unwrap();
    store.apply(std::slice::from_ref(&v2)).unwrap(); // identical retry is a no-op
    let other = whole(
        "other",
        1,
        "Payment is due in 45 days.",
        &["INV-4180"],
        None,
        None,
    );
    let stale = whole(
        "terms",
        1,
        "Payment is due in 30 days.",
        &["INV-418"],
        None,
        None,
    );
    assert_eq!(
        store.apply(&[other, stale]),
        Err(StoreError::Stale { index: 1 })
    );
    let conflict = whole(
        "terms",
        2,
        "Payment is due in 99 days.",
        &["INV-418"],
        None,
        None,
    );
    assert_eq!(
        store.apply(&[conflict]),
        Err(StoreError::Conflict { index: 0 })
    );
    // The rolled-back batch must not have stored "other".
    let answer = store
        .query(&Query {
            text: "INV-4180".into(),
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert!(
        matches!(answer, Answer::InsufficientEvidence { .. }),
        "{answer:?}"
    );
}

#[test]
#[ignore = "R14: configurable code patterns, homoglyphs and ambiguity"]
fn exact_codes_are_byte_exact_and_unambiguous() {
    let root = Root::new("codes");
    let mut store = open(&root, "hotel", config());
    store
        .apply(&[
            whole(
                "a",
                1,
                "Mentions INV-418 in passing.",
                &["INV-4180"],
                None,
                None,
            ),
            whole(
                "z",
                1,
                "Payment is due in 14 days.",
                &["INV-418"],
                None,
                None,
            ),
        ])
        .unwrap();
    let ask = |text: &str| {
        store
            .query(&Query {
                text: text.into(),
                limit: 5,
                ..Default::default()
            })
            .unwrap()
    };
    assert!(matches!(
        ask("INV-418"),
        Answer::Supported {
            reason: Reason::ExactCode,
            ..
        }
    ));
    // Cyrillic І (U+0406), fullwidth digits, lowercase, a second distinct code.
    for query in [
        "\u{406}NV-418",
        "INV-４１８",
        "inv-418",
        "INV-418 INV-4180",
        "INV-0418",
    ] {
        assert!(
            !matches!(
                ask(query),
                Answer::Supported {
                    reason: Reason::ExactCode,
                    ..
                }
            ),
            "{query}"
        );
    }
}
