//! fixtures/semantic.json through query + verify, replaying recorded reranker scores
//! from fixtures/semantic-scores.json so no model is needed.
mod common;
use common::*;
use evidence_store::{Answer, Change, GateConfig, GateKind, Query, Reason, WorkspaceConfig};
use serde_json::Value;
use std::collections::BTreeMap;

const WORKSPACES: [&str; 2] = ["hotel", "restaurant"];

/// Allowed shortfall against the recorded gate decisions, because the store fuses an
/// OR keyword channel with the vector channel and may surface different candidates.
const TOLERANCE: usize = 2;

#[test]
fn candidates_reach_verify() {
    replay_candidates(0, true);
}
fn replay(gate_index: usize) {
    replay_candidates(gate_index, false)
}
fn replay_candidates(gate_index: usize, candidates_only: bool) {
    let root = Root::new("semantic");
    let semantic = fixture("semantic.json");
    let vectors = fixture("semantic-vectors.json");
    let recorded = fixture("semantic-scores.json");
    let gate = &recorded["gates"][gate_index];
    let model = gate["model"].as_str().unwrap();
    let config = WorkspaceConfig {
        embedding_model: Some(vectors["model"].as_str().unwrap().into()),
        dimension: Some(vectors["dimension"].as_u64().unwrap() as usize),
        gate: Some(GateConfig {
            reranker: model.into(),
            kind: if gate["kind"] == "margin" {
                GateKind::Margin
            } else {
                GateKind::Score
            },
            threshold: gate["threshold"].as_f64().unwrap() as f32,
        }),
        ..Default::default()
    };

    let history = semantic["history"].as_array().unwrap();
    let mut stores = BTreeMap::new();
    for ws in WORKSPACES {
        let mut store = open(&root, ws, config.clone());
        let changes: Vec<Change> = history
            .iter()
            .filter(|e| e["workspace"] == ws)
            .map(|e| {
                let id = e["id"].as_str().unwrap();
                let revision = e["revision"].as_u64().unwrap();
                let effective = e["effective_from"].as_str();
                if e["deleted"].as_bool().unwrap_or(false) {
                    Change::Remove {
                        id: id.into(),
                        revision,
                        effective_from: effective.map(Into::into),
                    }
                } else {
                    let vector = floats(&vectors["passages"][format!("{ws}/{id}/{revision}")]);
                    whole(
                        id,
                        revision,
                        e["text"].as_str().unwrap(),
                        &[],
                        effective,
                        Some(vector),
                    )
                }
            })
            .collect();
        for change in &changes {
            store.apply(std::slice::from_ref(change)).unwrap();
        }
        stores.insert(ws, store);
    }

    let (mut correct, mut expected_correct) = (0, 0);
    let mut reached = 0;
    for (case, q) in recorded["cases"]
        .as_array()
        .unwrap()
        .iter()
        .zip(semantic["queries"].as_array().unwrap())
    {
        let ws = case["workspace"].as_str().unwrap();
        let date = case["as_of"].as_str().unwrap();
        let eligible = eligible(history, ws, date);
        let store = &stores[ws];
        let answer = store
            .query(&Query {
                text: q["query"].as_str().unwrap().into(),
                vector: Some(floats(
                    &vectors["queries"][case["index"].as_u64().unwrap() as usize],
                )),
                limit: 5,
                as_of: Some(date.into()),
                ..Default::default()
            })
            .unwrap();
        let answer = match answer {
            Answer::Candidates {
                query_id,
                citations,
            } => {
                for c in &citations {
                    assert_eq!(c.workspace, ws, "workspace leak in {q}");
                    assert!(
                        eligible.contains(&(c.document.clone(), c.revision)),
                        "ineligible {} r{} for {q}",
                        c.document,
                        c.revision
                    );
                }
                let scores = recorded_scores(case, model, &citations);
                if candidates_only {
                    assert_eq!(
                        store.verify(query_id, &scores),
                        Err(evidence_store::StoreError::Unimplemented)
                    );
                    reached += 1;
                    continue;
                }
                store.verify(query_id, &scores).unwrap()
            }
            other => other,
        };
        let expected = q["expected"].as_str();
        match (&answer, expected) {
            (Answer::Supported { reason, citations }, None) => {
                panic!(
                    "false support {reason:?} {:?} for {q}",
                    citations[0].document
                )
            }
            (
                Answer::Supported {
                    reason: Reason::Verified,
                    citations,
                },
                Some(id),
            ) => {
                assert!(eligible.contains(&(citations[0].document.clone(), citations[0].revision)));
                correct += usize::from(citations[0].document == id);
            }
            (Answer::Supported { .. }, Some(_)) => panic!("unexpected exact-code answer for {q}"),
            (Answer::Candidates { .. }, _) => panic!("verify must decide for {q}"),
            (Answer::InsufficientEvidence { .. }, _) => {}
        }
        expected_correct +=
            usize::from(expected.is_some() && case["expected"][model]["id"].as_str() == expected);
    }
    if candidates_only {
        assert_eq!(reached, semantic["queries"].as_array().unwrap().len());
        return;
    }
    assert!(
        correct + TOLERANCE >= expected_correct,
        "{correct} correct, recorded gate reached {expected_correct}"
    );
}

/// Recorded score for each citation by document; 0 for candidates the recording lacks.
fn recorded_scores(case: &Value, model: &str, citations: &[evidence_store::Citation]) -> Vec<f32> {
    citations
        .iter()
        .map(|c| {
            case["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .position(|p| p["id"] == c.document.as_str())
                .map_or(0., |i| case["scores"][model][i].as_f64().unwrap() as f32)
        })
        .collect()
}

#[test]
#[ignore = "R17 steps 5-6: vectors, fusion and the answerability gate"]
fn compact_reranker_gate_never_supports_unanswerable_questions() {
    replay(0);
}

#[test]
#[ignore = "R17 steps 5-6: vectors, fusion and the answerability gate"]
fn reference_reranker_gate_never_supports_unanswerable_questions() {
    replay(1);
}

#[test]
fn future_revisions_are_not_eligible_before_their_date() {
    let root = Root::new("effective");
    let mut store = open(
        &root,
        "hotel",
        WorkspaceConfig {
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    store
        .apply(&[
            whole(
                "terms",
                1,
                "Payment is due in 14 days.",
                &["INV-418"],
                None,
                None,
            ),
            whole(
                "terms",
                2,
                "Payment is due in 7 days.",
                &["INV-418"],
                Some("2027-01-01"),
                None,
            ),
        ])
        .unwrap();
    let quote_on = |as_of: Option<&str>| match store
        .query(&Query {
            text: "INV-418".into(),
            limit: 5,
            as_of: as_of.map(Into::into),
            ..Default::default()
        })
        .unwrap()
    {
        Answer::Supported { citations, .. } => (citations[0].revision, citations[0].quote.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(quote_on(Some("2026-12-31")).0, 1);
    assert_eq!(quote_on(Some("2027-01-01")).0, 2);
    // Without a date, a dated revision is never eligible.
    assert_eq!(quote_on(None).0, 1);
}
