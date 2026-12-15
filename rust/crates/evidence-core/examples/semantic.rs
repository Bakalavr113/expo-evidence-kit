//! Semantic acceptance run (R15) through the real core.
//!
//! cargo run --locked --release -p evidence-core --example semantic
//!
//! Reads fixtures/semantic.json and, when present, fixtures/semantic-vectors.json
//! (produced by tools/semantic/embed.mjs). Without vectors only the keyword
//! baseline runs.
//!
//! A revision is eligible on a date when it is the highest revision of its
//! document whose `effective_from` is not after that date, and it is not a
//! deletion. Each query uses the fixture `as_of` date unless it sets its own.
//! Every query also receives adversarial keyword candidates with the highest
//! score: every other revision of its workspace (older or not yet effective)
//! and every document of the other workspace. None may ever be cited.
#[path = "../tests/support/lexical_index.rs"]
mod lexical_index;
use evidence_core::{
    evidence::{Candidate, Chunk, Outcome, Snapshot},
    lexical::ukrainian_terms,
    store::{DocumentId, WorkspaceId},
};
use lexical_index::LexicalIndex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 3;
const WORKSPACES: [&str; 2] = ["hotel", "restaurant"];

struct Revision {
    id: String,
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
                id: id.to_owned(),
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

fn floats(value: &Value) -> Vec<f32> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap() as f32)
        .collect()
}

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/");
    let read = |name: &str| std::fs::read_to_string(format!("{root}{name}"));
    let fixture: Value = serde_json::from_str(&read("semantic.json").unwrap()).unwrap();
    let vectors: Option<Value> = read("semantic-vectors.json")
        .ok()
        .map(|s| serde_json::from_str(&s).unwrap());
    let history = fixture["history"].as_array().unwrap();
    let today = fixture["as_of"].as_str().unwrap();
    let queries = fixture["queries"].as_array().unwrap();
    let date_of = |q: &Value| q["as_of"].as_str().unwrap_or(today).to_owned();

    // Build one view per (workspace, date) first, so snapshots can borrow its text.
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

    let mut engines = BTreeMap::new();
    for ((ws, date), v) in &views {
        let mut snapshot = Snapshot::new(WorkspaceId((*ws).into()), dimension).unwrap();
        let mut index = LexicalIndex::with_analyzer(ukrainian_terms);
        for r in v.eligible.values() {
            index.replace(&r.id, None, Some((&r.text, "")));
            match embeddings.get(&format!("{ws}/{}/{}", r.id, r.revision)) {
                Some(values) => snapshot
                    .add_document(
                        DocumentId(r.id.clone()),
                        r.revision,
                        BTreeMap::from([("body", r.text.as_str())]),
                        &[Chunk {
                            id: 0,
                            anchor: "body",
                            range: 0..r.text.len(),
                            values,
                        }],
                    )
                    .unwrap(),
                None => snapshot
                    .add_section(DocumentId(r.id.clone()), r.revision, "body", &r.text, "")
                    .unwrap(),
            }
        }
        engines.insert((*ws, date.clone()), (snapshot, index));
    }

    let modes: &[&str] = if vectors.is_some() {
        &["keyword", "vector", "hybrid"]
    } else {
        &["keyword"]
    };
    let mut tallies: BTreeMap<(String, &str), Tally> = BTreeMap::new();
    // Top vector score per query, to judge whether a threshold separates answerable
    // from unanswerable questions.
    let mut top_scores = Vec::new();
    for (qi, q) in queries.iter().enumerate() {
        let class = q["class"].as_str().unwrap().to_owned();
        let ws = q["workspace"].as_str().unwrap();
        let date = date_of(q);
        let other = WORKSPACES.iter().find(|w| **w != ws).unwrap();
        let expected = q["expected"].as_str();
        let text = q["query"].as_str().unwrap();
        let v = &views[&(ws, date.clone())];
        let (snapshot, index) = &engines[&(ws, date.clone())];

        let ids = index.search(text, None, 5);
        let mut keyword: Vec<Candidate> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| Candidate {
                workspace: ws,
                document: id,
                revision: v.eligible[*id].revision,
                chunk: 0,
                score: (5 - i) as f64,
            })
            .collect();
        // Adversarial candidates with the best possible keyword score.
        for (id, rev) in &v.ineligible {
            keyword.push(Candidate {
                workspace: ws,
                document: id,
                revision: *rev,
                chunk: 0,
                score: 99.,
            });
        }
        for r in views[&(*other, date.clone())].eligible.values() {
            keyword.push(Candidate {
                workspace: other,
                document: &r.id,
                revision: r.revision,
                chunk: 0,
                score: 99.,
            });
        }
        let query = vectors.as_ref().map(|v| floats(&v["queries"][qi]));

        for &mode in modes {
            let outcome = match mode {
                "keyword" => snapshot.rank(&keyword, LIMIT),
                "vector" => snapshot.search(query.as_ref().unwrap(), LIMIT),
                _ => snapshot.hybrid_search(&keyword, query.as_ref().unwrap(), &[], LIMIT),
            }
            .unwrap();
            let hits = match &outcome {
                Outcome::Supported(hits) => hits.as_slice(),
                Outcome::InsufficientEvidence => &[],
            };
            if mode == "vector" {
                top_scores.push(json!({
                    "class": class, "answerable": expected.is_some(),
                    "top_score": hits.first().map(|h| h.source.score),
                    "top_correct": hits.first().map(|h| Some(h.source.document) == expected),
                }));
            }
            // One mutable borrow at a time: update the class row, then the total.
            for key in [(class.clone(), mode), ("all".into(), mode)] {
                let t = tallies.entry(key).or_default();
                for h in hits {
                    let current = v.eligible.get(h.source.document).map(|r| r.revision);
                    t.leaks += usize::from(h.source.workspace != ws);
                    t.stale += usize::from(current != Some(h.source.revision));
                }
                match expected {
                    Some(id) => {
                        t.answerable += 1;
                        t.hit1 +=
                            usize::from(hits.first().is_some_and(|h| h.source.document == id));
                        t.hit3 += usize::from(hits.iter().any(|h| h.source.document == id));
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
