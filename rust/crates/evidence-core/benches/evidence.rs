use criterion::{Criterion, criterion_group, criterion_main};
use evidence_core::{
    evidence::{Candidate, Chunk, Snapshot},
    store::{DocumentId, WorkspaceId},
};
use std::{collections::BTreeMap, hint::black_box};

fn evidence(c: &mut Criterion) {
    let mut s = Snapshot::new(WorkspaceId("hotel".into()), 384).unwrap();
    for i in 0..500 {
        let v: Vec<f32> = (0..384)
            .map(|j| ((i * 17 + j * 13) % 997) as f32 - 498.)
            .collect();
        s.add_document(
            DocumentId(format!("{i:03}")),
            1,
            BTreeMap::from([("terms", "Payment is due in 14 days.")]),
            &[
                Chunk {
                    id: 1,
                    anchor: "terms",
                    range: 0..26,
                    values: &v,
                },
                Chunk {
                    id: 2,
                    anchor: "terms",
                    range: 18..26,
                    values: &v,
                },
            ],
        )
        .unwrap();
    }
    let ids: Vec<_> = (0..100).map(|i| format!("{i:03}")).collect();
    let keyword: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Candidate {
            workspace: "hotel",
            document: id,
            revision: 1,
            chunk: 1,
            score: i as f64,
        })
        .collect();
    let q = [1.; 384];
    c.bench_function("hybrid/384/1000", |b| {
        b.iter(|| {
            s.hybrid_search(black_box(&keyword), black_box(&q), &[], 5)
                .unwrap()
        })
    });
    c.bench_function("evidence/384/1000", |b| {
        b.iter(|| s.search(black_box(&q), 5).unwrap())
    });
}
criterion_group!(benches, evidence);
criterion_main!(benches);
