//! Run with cargo run --locked -p evidence-store --example invoice.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use evidence_store::*;
fn main() -> Result<(), StoreError> {
    let root = Root::new("invoice");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("synthetic".into()),
            dimension: Some(2),
            code_pattern: Some(invoices()),
            ..Default::default()
        },
    );
    ws.apply(&[whole(
        "terms",
        1,
        "Сплатити протягом 30 днів.",
        &["INV-418"],
        None,
        Some(vec![1., 0.]),
    )])?;
    let text = "Умови. Сплатити протягом 14 днів.";
    ws.apply(&[Change::Upsert {
        id: "terms".into(),
        revision: 2,
        effective_from: None,
        hash: "current".into(),
        codes: vec!["INV-418".into()],
        sections: vec![Section {
            anchor: "p2".into(),
            text: text.into(),
        }],
        chunks: vec![ChunkInput {
            anchor: "p2".into(),
            start: "Умови. ".len(),
            end: text.len(),
            vector: Some(vec![1., 0.]),
        }],
    }])?;
    for code in ["INV-418", "INV-4180"] {
        match ws.query(&Query {
            text: "Сплатити".into(),
            codes: vec![code.into()],
            vector: Some(vec![1., 0.]),
            limit: 5,
            ..Default::default()
        })? {
            Answer::Candidates { citations, .. } => {
                for h in citations {
                    println!(
                        "{code} · {} v{} · {} · {:?} · {}",
                        h.document,
                        h.revision,
                        h.anchor,
                        h.start..h.end,
                        h.quote
                    );
                }
            }
            Answer::InsufficientEvidence { .. } => println!("{code} · Немає актуального джерела"),
            Answer::Supported { .. } => unreachable!(),
        }
    }
    Ok(())
}
