//! Reproduce warm scope and post-edit costs on synthetic 384-dimensional chunks.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use evidence_store::*;
use std::time::Instant;
fn main() {
    let root = Root::new("scope");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("test".into()),
            dimension: Some(384),
            ..Default::default()
        },
    );
    let change = |id: usize, r| {
        whole(
            &id.to_string(),
            r,
            "payment due",
            &[],
            None,
            Some(vec![1.; 384]),
        )
    };
    for i in (0..20_000).step_by(100) {
        ws.apply(&(i..i + 100).map(|id| change(id, 1)).collect::<Vec<_>>())
            .unwrap();
    }
    let q = Query {
        vector: Some(vec![1.; 384]),
        limit: 5,
        ..Default::default()
    };
    let query = |ws: &Workspace| {
        let start = Instant::now();
        assert!(matches!(ws.query(&q), Ok(Answer::Candidates { .. })));
        start.elapsed()
    };
    let mut cold = Vec::new();
    let mut warm = Vec::new();
    for r in 2..13 {
        ws.apply(&[change(500, r)]).unwrap();
        cold.push(query(&ws));
        warm.push(query(&ws));
    }
    cold.sort();
    warm.sort();
    println!("20k median after edit {:?}, warm {:?}", cold[5], warm[5]);
    for repetitions in [1, 100] {
        let mut times = Vec::new();
        for _ in 0..11 {
            let now = Instant::now();
            ws.keyword(&"payment ".repeat(repetitions), None, 5, None)
                .unwrap();
            times.push(now.elapsed());
        }
        times.sort();
        println!("keyword x{repetitions} {:?}", times[5]);
    }
}
