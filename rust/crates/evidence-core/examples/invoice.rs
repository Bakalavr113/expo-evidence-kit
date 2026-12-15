//! Run with cargo run --locked -p evidence-core --example invoice.
use evidence_core::{
    evidence::{Candidate, Chunk, EvidenceError, Outcome, Snapshot},
    store::{DocumentId, WorkspaceId},
};
use std::collections::BTreeMap;

fn main() -> Result<(), EvidenceError> {
    // The host chooses the authorized workspace and the current revision.
    let mut snapshot = Snapshot::new(WorkspaceId("hotel".into()), 2)?;
    let text = "Умови. Сплатити протягом 14 днів.";
    snapshot.add_document_with_codes(
        DocumentId("terms".into()),
        2,
        BTreeMap::from([("p2", text)]),
        &[Chunk {
            id: 1,
            anchor: "p2",
            range: "Умови. ".len()..text.len(),
            values: &[1., 0.], // Synthetic embedding for the example.
        }],
        &["INV-418"],
    )?;

    // Simulate keyword results from a host index, including a stale hit.
    let current = Candidate {
        workspace: "hotel",
        document: "terms",
        revision: 2,
        chunk: 1,
        score: 0.5,
    };
    let stale = Candidate {
        revision: 1,
        score: 0.9,
        ..current
    };
    for code in ["INV-418", "INV-4180"] {
        match snapshot.hybrid_search(&[stale, current], &[1., 0.], &[code], 5)? {
            Outcome::Supported(hits) => {
                for hit in hits {
                    println!(
                        "{code} · {} v{} · {} · {:?} · {}",
                        hit.source.document, hit.source.revision, hit.anchor, hit.range, hit.quote
                    );
                }
            }
            Outcome::InsufficientEvidence => println!("{code} · Немає актуального джерела"),
        }
    }
    Ok(())
}
