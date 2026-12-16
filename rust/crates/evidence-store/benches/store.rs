#[path = "../tests/common/mod.rs"]
mod common;
use common::{Root, invoices, open, whole};
use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use evidence_store::{Answer, Change, Query, WorkspaceConfig};
use std::time::Duration;

fn batch(start: usize, revision: u64) -> Vec<Change> {
    (start..start + 100)
        .map(|id| {
            whole(
                &id.to_string(),
                revision,
                &format!("Payment is due in {revision} days."),
                &[&format!("INV-{id}")],
                None,
                None,
            )
        })
        .collect()
}

fn store(c: &mut Criterion) {
    let mut group = c.benchmark_group("store");
    group
        .sample_size(20)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3));
    for n in [1000, 10000, 100000] {
        let root = Root::new("bench");
        let mut ws = open(
            &root,
            "hotel",
            WorkspaceConfig {
                code_pattern: Some(invoices()),
                ..Default::default()
            },
        );
        for start in (0..n).step_by(100) {
            ws.apply(&batch(start, 1)).unwrap();
        }
        let q = Query {
            text: format!("When is INV-{} due?", n / 2),
            limit: 5,
            ..Default::default()
        };
        assert!(matches!(ws.query(&q).unwrap(), Answer::Supported { .. }));
        group.bench_function(BenchmarkId::new("exact", n), |b| {
            b.iter(|| ws.query(&q).unwrap())
        });
        let id = (n / 2).to_string();
        assert!(ws.read_row(&id).unwrap().is_some());
        group.bench_function(BenchmarkId::new("read_row", n), |b| {
            b.iter(|| ws.read_row(&id).unwrap())
        });
        let mut iteration = 0;
        group.bench_function(BenchmarkId::new("apply100", n), |b| {
            b.iter_batched(
                || {
                    let changes = batch(iteration * 100 % n, iteration as u64 + 2);
                    iteration += 1;
                    changes
                },
                |changes| {
                    ws.apply(&changes).unwrap();
                    changes
                },
                BatchSize::SmallInput,
            )
        });
    }
    // Replaced revisions must not slow down a common word.
    for revisions in [1, 10, 100] {
        let root = Root::new("bench-history");
        let mut ws = open(
            &root,
            "hotel",
            WorkspaceConfig {
                code_pattern: Some(invoices()),
                ..Default::default()
            },
        );
        for revision in 1..=revisions {
            for start in (0..1000).step_by(100) {
                ws.apply(&batch(start, revision)).unwrap();
            }
        }
        group.bench_function(
            BenchmarkId::new("common_word_1k_docs_revisions", revisions),
            |b| b.iter(|| ws.keyword_ids("payment", None, 5).unwrap()),
        );
    }
    group.finish();
}
fn fused(c: &mut Criterion) {
    let mut group = c.benchmark_group("fused");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3));
    let root = Root::new("fused");
    let mut ws = open(
        &root,
        "hotel",
        WorkspaceConfig {
            embedding_model: Some("bench".into()),
            dimension: Some(384),
            ..Default::default()
        },
    );
    let mut seed = 42_u32;
    let mut vector = || -> Vec<f32> {
        (0..384)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 16) as f32 - 32768.
            })
            .collect()
    };
    let question = vector();
    let mut start = 0;
    for n in [1000, 10000, 100000] {
        while start < n {
            ws.apply(
                &(start..start + 100)
                    .map(|id| {
                        // One chunk in a hundred holds the rare term, all hold the common one.
                        let text = if id % 100 == 0 {
                            "Payment due, rare clause"
                        } else {
                            "Payment due"
                        };
                        whole(&id.to_string(), 1, text, &[], None, Some(vector()))
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            start += 100;
        }
        let query = |text: &str, date: &str| Query {
            text: text.into(),
            vector: Some(question.clone()),
            limit: 5,
            as_of: Some(date.into()),
            ..Default::default()
        };
        let common = query("payment absent", "2026-01-01");
        let rare = query("rare absent", "2026-01-01");
        // Another date each time, as after a write: eligibility cannot be reused.
        let other = query("rare absent", "2026-01-02");
        assert!(matches!(
            ws.query(&common).unwrap(),
            Answer::Candidates { .. }
        ));
        group.bench_function(BenchmarkId::new("common", n), |b| {
            b.iter(|| ws.query(&common).unwrap())
        });
        group.bench_function(BenchmarkId::new("rare", n), |b| {
            b.iter(|| ws.query(&rare).unwrap())
        });
        let mut turn = false;
        group.bench_function(BenchmarkId::new("rare_new_scope", n), |b| {
            b.iter(|| {
                turn = !turn;
                ws.query(if turn { &other } else { &rare }).unwrap()
            })
        });
    }
    group.finish();
}
criterion_group!(benches, fused, store);
criterion_main!(benches);
