//! The gate decides only over issued candidates, and only where one is configured.
mod common;
use common::*;
use evidence_store::*;

fn gate(kind: GateKind, threshold: f32) -> GateConfig {
    GateConfig {
        reranker: "fixture".into(),
        kind,
        threshold,
    }
}
fn config(gate: Option<GateConfig>) -> WorkspaceConfig {
    WorkspaceConfig {
        code_pattern: Some(invoices()),
        gate,
        ..Default::default()
    }
}
fn seeded(root: &Root, name: &str, gate: Option<GateConfig>) -> Workspace {
    let mut ws = open(root, name, config(gate));
    ws.apply(&[
        whole("a", 1, "payment due soon", &["INV-1"], None, None),
        whole("b", 1, "payment due later", &["INV-2"], None, None),
    ])
    .unwrap();
    ws
}
fn candidates(answer: Answer) -> (u64, Vec<String>) {
    let Answer::Candidates {
        query_id,
        citations,
    } = answer
    else {
        panic!("{answer:?}")
    };
    (
        query_id,
        citations.into_iter().map(|c| c.document).collect(),
    )
}
fn keyword(ws: &Workspace) -> (u64, Vec<String>) {
    candidates(ws.keyword("payment", None, 5, None).unwrap())
}

#[test]
fn verify_supports_one_citation_or_abstains() {
    let root = Root::new("gate");
    let ws = seeded(&root, "hotel", Some(gate(GateKind::Score, 0.5)));
    let hybrid = candidates(
        ws.query(&Query {
            text: "payment".into(),
            limit: 5,
            ..Default::default()
        })
        .unwrap(),
    );
    for (id, documents) in [hybrid, keyword(&ws)] {
        assert_eq!(documents, ["a", "b"]);
        let Answer::Supported {
            reason: Reason::Verified,
            citations,
        } = ws.verify(id, &[0.1, 0.9]).unwrap()
        else {
            panic!()
        };
        assert_eq!(citations.len(), 1);
        assert_eq!(
            (citations[0].document.as_str(), citations[0].quote.as_str()),
            ("b", "payment due later")
        );
        assert!(matches!(
            ws.verify(id, &[0.1, 0.2]),
            Ok(Answer::InsufficientEvidence { .. })
        ));
        for bad in [&[][..], &[0.9], &[0.9, 0.9, 0.9], &[f32::NAN, 0.9]] {
            assert!(matches!(ws.verify(id, bad), Err(StoreError::Invalid(_))));
        }
    }
}

#[test]
fn without_a_gate_no_score_creates_support() {
    let root = Root::new("ungated");
    let ws = seeded(&root, "hotel", None);
    let (id, documents) = keyword(&ws);
    assert_eq!(
        candidates(ws.verify(id, &[1., 1.]).unwrap()),
        (id, documents)
    );
}

#[test]
fn query_ids_die_with_writes_workspaces_and_age() {
    let root = Root::new("stale");
    let mut ws = seeded(&root, "hotel", Some(gate(GateKind::Margin, 0.1)));
    let other = seeded(&root, "bar", Some(gate(GateKind::Margin, 0.1)));
    let scores = [0.9, 0.1];
    let (id, _) = keyword(&ws);
    assert_eq!(other.verify(id, &scores), Err(StoreError::Closed));
    for _ in 0..31 {
        keyword(&ws);
    }
    assert!(matches!(
        ws.verify(id, &scores),
        Ok(Answer::Supported { .. })
    ));
    keyword(&ws);
    assert_eq!(ws.verify(id, &scores), Err(StoreError::Closed));
    let (id, _) = keyword(&ws);
    ws.apply(&[whole("c", 1, "other", &[], None, None)])
        .unwrap();
    assert_eq!(ws.verify(id, &scores), Err(StoreError::Closed));
    assert_eq!(ws.verify(0, &[]), Err(StoreError::Closed));
}

#[test]
fn a_gate_is_enabled_once_and_then_fixed() {
    let root = Root::new("enable");
    drop(seeded(&root, "hotel", None));
    let first = gate(GateKind::Score, 0.5);
    let reopen = |gate| {
        Workspace::open(OpenOptions {
            root: root.0.clone(),
            workspace: "hotel".into(),
            config: config(gate),
        })
        .map(drop)
    };
    assert_eq!(reopen(Some(first.clone())), Ok(()));
    assert_eq!(reopen(Some(first.clone())), Ok(()));
    for changed in [
        None,
        Some(gate(GateKind::Score, 0.4)),
        Some(gate(GateKind::Margin, 0.5)),
        Some(GateConfig {
            reranker: "other".into(),
            ..first
        }),
    ] {
        assert_eq!(reopen(changed), Err(StoreError::ConfigMismatch));
    }
}
