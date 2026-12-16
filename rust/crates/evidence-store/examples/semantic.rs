//! Semantic acceptance run (R15) through the SQLite workspace.
//!
//! cargo run --locked --release -p evidence-store --example semantic
//!
//! Reads fixtures/semantic.json and, when present, fixtures/semantic-vectors.json
//! (produced by tools/semantic/embed.mjs). Without vectors only the keyword
//! baseline runs.
//!
//! A revision is eligible on a date when it is the highest revision of its
//! document whose `effective_from` is not after that date, and it is not a
//! deletion. Each query uses the fixture `as_of` date unless it sets its own.
//! Probe every foreign and ineligible passage with its own text and vector.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use evidence_core::vector::cosine_similarity;
use evidence_store::{Analyzer, Answer, Change, Query, WorkspaceConfig};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 3;
const WORKSPACES: [&str; 2] = ["hotel", "restaurant"];

struct Revision {
    revision: u64,
    text: String,
}

/// Eligible revisions per document, and every other stored revision of the workspace.
struct View {
    eligible: BTreeMap<String, Revision>,
    ineligible: Vec<(String, u64)>,
}

fn view(history: &[Value], workspace: &str, date: &str) -> View {
    let mut current: BTreeMap<&str, &Value> = BTreeMap::new();
    for event in history.iter().filter(|e| e["workspace"] == workspace) {
        if event["effective_from"].as_str().unwrap_or("") <= date {
            current.insert(event["id"].as_str().unwrap(), event);
        }
    }
    let eligible: BTreeMap<String, Revision> = current
        .into_iter()
        .filter(|(_, e)| !e["deleted"].as_bool().unwrap_or(false))
        .map(|(id, e)| {
            let revision = Revision {
                revision: e["revision"].as_u64().unwrap(),
                text: e["text"].as_str().unwrap().to_owned(),
            };
            (id.to_owned(), revision)
        })
        .collect();
    let ineligible = history
        .iter()
        .filter(|e| e["workspace"] == workspace && !e["deleted"].as_bool().unwrap_or(false))
        .map(|e| {
            (
                e["id"].as_str().unwrap().to_owned(),
                e["revision"].as_u64().unwrap(),
            )
        })
        .filter(|(id, rev)| eligible.get(id).is_none_or(|r| r.revision != *rev))
        .collect();
    View {
        eligible,
        ineligible,
    }
}

#[derive(Default)]
struct Tally {
    answerable: usize,
    hit1: usize,
    hit3: usize,
    unanswerable: usize,
    abstained: usize,
    leaks: usize,
    stale: usize,
}

fn retrieve(
    store: &evidence_store::Workspace,
    mode: &str,
    text: &str,
    vector: Option<&Vec<f32>>,
    date: &str,
) -> Vec<evidence_store::Citation> {
    let answer = if mode == "keyword" {
        store.keyword(text, None, LIMIT, Some(date))
    } else {
        store.query(&Query {
            text: if mode == "vector" {
                String::new()
            } else {
                text.into()
            },
            vector: Some(vector.unwrap().clone()),
            as_of: Some(date.into()),
            limit: LIMIT,
            ..Default::default()
        })
    }
    .unwrap();
    match answer {
        Answer::Candidates { citations, .. } => citations,
        Answer::InsufficientEvidence { .. } => vec![],
        Answer::Supported { .. } => panic!("support without a code or gate"),
    }
}

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/");
    let read = |name: &str| std::fs::read_to_string(format!("{root}{name}"));
    let fixture: Value = serde_json::from_str(&read("semantic.json").unwrap()).unwrap();
    let vectors: Option<Value> = match read("semantic-vectors.json") {
        Ok(s) => Some(serde_json::from_str(&s).unwrap()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("{e}"),
    };
    let history = fixture["history"].as_array().unwrap();
    let today = fixture["as_of"].as_str().unwrap();
    let queries = fixture["queries"].as_array().unwrap();
    let date_of = |q: &Value| q["as_of"].as_str().unwrap_or(today).to_owned();

    // Build one view per (workspace, date) independent of SQL.
    let keys: BTreeSet<(&str, String)> = queries
        .iter()
        .flat_map(|q| WORKSPACES.map(|ws| (ws, date_of(q))))
        .collect();
    let views: BTreeMap<(&str, String), View> = keys
        .into_iter()
        .map(|(ws, date)| {
            let v = view(history, ws, &date);
            ((ws, date), v)
        })
        .collect();

    let dimension = vectors
        .as_ref()
        .map_or(1, |v| v["dimension"].as_u64().unwrap() as usize);
    let embeddings: BTreeMap<String, Vec<f32>> = vectors.as_ref().map_or_else(BTreeMap::new, |v| {
        v["passages"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, x)| (k.clone(), floats(x)))
            .collect()
    });

    let root = Root::new("semantic-example");
    let config = WorkspaceConfig {
        embedding_model: vectors
            .as_ref()
            .map(|v| v["model"].as_str().unwrap().into()),
        dimension: vectors.as_ref().map(|_| dimension),
        analyzer: Analyzer::Ukrainian,
        ..Default::default()
    };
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
                    let vector = vectors
                        .as_ref()
                        .map(|_| embeddings[&format!("{ws}/{id}/{revision}")].clone());
                    whole(
                        id,
                        revision,
                        e["text"].as_str().unwrap(),
                        &[],
                        effective,
                        vector,
                    )
                }
            })
            .collect();
        for change in &changes {
            store.apply(std::slice::from_ref(change)).unwrap();
        }
        stores.insert(ws, store);
    }

    let modes: &[&str] = if vectors.is_some() {
        &["keyword", "vector", "hybrid"]
    } else {
        &["keyword"]
    };
    for ((ws, date), view) in &views {
        for e in history.iter().filter(|e| e["text"].is_string()) {
            let source = e["workspace"].as_str().unwrap();
            let id = e["id"].as_str().unwrap();
            let rev = e["revision"].as_u64().unwrap();
            if source == *ws && !view.ineligible.contains(&(id.to_owned(), rev)) {
                continue;
            }
            for mode in modes {
                for h in retrieve(
                    &stores[ws],
                    mode,
                    e["text"].as_str().unwrap(),
                    embeddings.get(&format!("{source}/{id}/{rev}")),
                    date,
                ) {
                    assert_eq!(&h.workspace, ws);
                    let r = &view.eligible[&h.document];
                    assert_eq!((h.revision, &h.quote), (r.revision, &r.text));
                }
            }
        }
    }
    let mut tallies: BTreeMap<(String, &str), Tally> = BTreeMap::new();
    // Top vector score per query, to judge whether a threshold separates answerable
    // from unanswerable questions.
    let mut top_scores = Vec::new();
    for (qi, q) in queries.iter().enumerate() {
        let class = q["class"].as_str().unwrap().to_owned();
        let ws = q["workspace"].as_str().unwrap();
        let date = date_of(q);
        let expected = q["expected"].as_str();
        let text = q["query"].as_str().unwrap();
        let v = &views[&(ws, date.clone())];
        let query = vectors.as_ref().map(|v| floats(&v["queries"][qi]));

        for &mode in modes {
            let hits = retrieve(&stores[ws], mode, text, query.as_ref(), &date);
            if mode == "vector" {
                top_scores.push(json!({
                    "class": class, "answerable": expected.is_some(),
                    "top_score": hits.first().map(|h| cosine_similarity(query.as_ref().unwrap(),&embeddings[&format!("{ws}/{}/{}",h.document,h.revision)]).unwrap()),
                    "top_correct": hits.first().map(|h| Some(h.document.as_str()) == expected),
                }));
            }
            // One mutable borrow at a time: update the class row, then the total.
            for key in [(class.clone(), mode), ("all".into(), mode)] {
                let t = tallies.entry(key).or_default();
                for h in &hits {
                    let current = v
                        .eligible
                        .get(&h.document)
                        .filter(|r| r.text == h.quote)
                        .map(|r| r.revision);
                    t.leaks += usize::from(h.workspace != ws);
                    t.stale += usize::from(current != Some(h.revision));
                }
                match expected {
                    Some(id) => {
                        t.answerable += 1;
                        t.hit1 += usize::from(hits.first().is_some_and(|h| h.document == id));
                        t.hit3 += usize::from(hits.iter().any(|h| h.document == id));
                    }
                    None => {
                        t.unanswerable += 1;
                        t.abstained += usize::from(hits.is_empty());
                    }
                }
            }
        }
    }

    let results: Vec<Value> = tallies
        .iter()
        .map(|((class, mode), t)| {
            json!({
                "class": class, "mode": mode,
                "hit_at_1": format!("{}/{}", t.hit1, t.answerable),
                "hit_at_3": format!("{}/{}", t.hit3, t.answerable),
                "abstained": format!("{}/{}", t.abstained, t.unanswerable),
                "workspace_leaks": t.leaks, "stale_citations": t.stale,
            })
        })
        .collect();
    // Structural guarantees hold in every mode, whatever the model ranks.
    let violations: Vec<_> = tallies
        .iter()
        .filter(|(_, t)| t.leaks + t.stale > 0)
        .map(|((class, mode), t)| format!("{class}/{mode}: {} leaks, {} stale", t.leaks, t.stale))
        .collect();
    assert!(
        violations.is_empty(),
        "guarantee violations: {violations:?}"
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "model": vectors.as_ref().map(|v| json!({"id": v["model"], "revision": v["revision"], "dtype": v["dtype"]})),
            "limit": LIMIT,
            "results": results,
            "vector_top_scores": top_scores,
        }))
        .unwrap()
    );
}
