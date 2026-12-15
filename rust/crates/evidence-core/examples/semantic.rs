//! Semantic acceptance run (R15 first pass) through the real core.
//!
//! cargo run --locked --release -p evidence-core --example semantic
//!
//! Reads fixtures/semantic.json and, when present, fixtures/semantic-vectors.json
//! (produced by tools/semantic/embed.mjs). Without vectors only the keyword
//! baseline runs. Every query also receives two adversarial keyword candidates:
//! a stale revision and a document from the other workspace, both with the
//! highest score. Neither may ever be cited.
use evidence_core::{
    evidence::{Candidate, Chunk, Outcome, Snapshot},
    lexical::{LexicalIndex, ukrainian_terms},
    store::{DocumentId, WorkspaceId},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LIMIT: usize = 3;

struct Active {
    revision: u64,
    text: String,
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

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/");
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{root}semantic.json")).unwrap())
            .unwrap();
    let vectors: Option<Value> = std::fs::read_to_string(format!("{root}semantic-vectors.json"))
        .ok()
        .map(|s| serde_json::from_str(&s).unwrap());

    // Apply history in order. Earlier revisions become stale; deletions leave nothing active.
    let mut active: BTreeMap<(String, String), Option<Active>> = BTreeMap::new();
    let mut stale: Vec<(String, String, u64)> = Vec::new();
    for event in fixture["history"].as_array().unwrap() {
        let key = (
            event["workspace"].as_str().unwrap().to_owned(),
            event["id"].as_str().unwrap().to_owned(),
        );
        let revision = event["revision"].as_u64().unwrap();
        if let Some(Some(old)) = active.get(&key) {
            stale.push((key.0.clone(), key.1.clone(), old.revision));
        }
        let entry = (!event["deleted"].as_bool().unwrap_or(false)).then(|| Active {
            revision,
            text: event["text"].as_str().unwrap().to_owned(),
        });
        active.insert(key, entry);
    }

    let dimension = vectors
        .as_ref()
        .map_or(1, |v| v["dimension"].as_u64().unwrap() as usize);
    let passage = |ws: &str, id: &str, rev: u64| -> Vec<f32> {
        vectors.as_ref().unwrap()["passages"][format!("{ws}/{id}/{rev}")]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap() as f32)
            .collect()
    };

    let workspaces = ["hotel", "restaurant"];
    let mut snapshots = BTreeMap::new();
    let mut indexes = BTreeMap::new();
    let embeddings: BTreeMap<(String, String), Vec<f32>> = active
        .iter()
        .filter_map(|((ws, id), a)| {
            let a = a.as_ref()?;
            vectors
                .is_some()
                .then(|| ((ws.clone(), id.clone()), passage(ws, id, a.revision)))
        })
        .collect();
    for ws in workspaces {
        let mut snapshot = Snapshot::new(WorkspaceId(ws.into()), dimension).unwrap();
        let mut index = LexicalIndex::with_analyzer(ukrainian_terms);
        for ((w, id), a) in &active {
            let Some(a) = a else { continue };
            if w != ws {
                continue;
            }
            index.replace(id, None, Some((&a.text, "")));
            match embeddings.get(&(w.clone(), id.clone())) {
                Some(values) => snapshot
                    .add_document(
                        DocumentId(id.clone()),
                        a.revision,
                        BTreeMap::from([("body", a.text.as_str())]),
                        &[Chunk {
                            id: 0,
                            anchor: "body",
                            range: 0..a.text.len(),
                            values,
                        }],
                    )
                    .unwrap(),
                None => snapshot
                    .add_section(DocumentId(id.clone()), a.revision, "body", &a.text, "")
                    .unwrap(),
            }
        }
        snapshots.insert(ws, snapshot);
        indexes.insert(ws, index);
    }

    let modes: &[&str] = if vectors.is_some() {
        &["keyword", "vector", "hybrid"]
    } else {
        &["keyword"]
    };
    let mut tallies: BTreeMap<(String, &str), Tally> = BTreeMap::new();
    // Top vector score per query, to judge whether a minimum-evidence threshold separates
    // answerable from unanswerable questions.
    let mut top_scores = Vec::new();
    for (qi, q) in fixture["queries"].as_array().unwrap().iter().enumerate() {
        let class = q["class"].as_str().unwrap().to_owned();
        let ws = q["workspace"].as_str().unwrap();
        let other = workspaces.iter().find(|w| **w != ws).unwrap();
        let expected = q["expected"].as_str();
        let text = q["query"].as_str().unwrap();
        let snapshot = &snapshots[ws];

        let ids = indexes[ws].search(text, None, 5);
        let mut keyword: Vec<Candidate> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| Candidate {
                workspace: ws,
                document: id,
                revision: active[&(ws.to_owned(), (*id).to_owned())]
                    .as_ref()
                    .unwrap()
                    .revision,
                chunk: 0,
                score: (5 - i) as f64,
            })
            .collect();
        // Adversarial candidates with the best possible keyword score.
        for (w, id, rev) in &stale {
            if w == ws {
                keyword.push(Candidate {
                    workspace: w,
                    document: id,
                    revision: *rev,
                    chunk: 0,
                    score: 99.,
                });
            }
        }
        for ((w, id), a) in &active {
            if w == other
                && let Some(a) = a
            {
                keyword.push(Candidate {
                    workspace: w,
                    document: id,
                    revision: a.revision,
                    chunk: 0,
                    score: 99.,
                });
            }
        }
        let query: Option<Vec<f32>> = vectors.as_ref().map(|v| {
            v["queries"][qi]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap() as f32)
                .collect()
        });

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
                    let current = active
                        .get(&(ws.to_owned(), h.source.document.to_owned()))
                        .and_then(|a| a.as_ref().map(|a| a.revision));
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
