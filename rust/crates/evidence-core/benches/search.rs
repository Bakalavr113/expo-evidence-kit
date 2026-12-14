use criterion::Criterion;
use evidence_core::store::*;
use std::{hint::black_box, time::Instant};

fn vector(mut state: u32) -> Vec<f32> {
    (0..384)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 16) as f32 - 32768.
        })
        .collect()
}

fn main() {
    let scale = std::env::args().any(|arg| arg == "--scale");
    let compare = scale || std::env::args().any(|arg| arg == "--compare-host");
    let mut criterion = Criterion::default();
    let mut store = VectorStore::new(WorkspaceId("hotel".into()), 384).unwrap();
    let query = vector(0);
    let mut previous = 0;
    for count in [1000, 10000, 100000, 250000] {
        if count == 250000 && !scale {
            break;
        }
        for i in previous + 1..=count {
            store
                .upsert(DocumentId(format!("{i:06}")), 1, "synthetic", &vector(i))
                .unwrap();
        }
        previous = count;
        let search = || store.search(black_box(&query), 5).unwrap();
        if compare {
            let mut samples = Vec::new();
            for i in 0..105 {
                let varied;
                let input = if scale {
                    varied = vector(1_000_000 + i);
                    &varied
                } else {
                    &query
                };
                let start = Instant::now();
                let hits = black_box(store.search(black_box(input), 5).unwrap());
                let ms = start.elapsed().as_secs_f64() * 1000.;
                if i >= 5 {
                    samples.push(ms);
                }
                if scale && i >= 5 {
                    println!(
                        "{count} {i} {ms:.6} {:?} {:?}",
                        hits.iter().map(|h| &h.document.0).collect::<Vec<_>>(),
                        hits.iter().map(|h| h.score).collect::<Vec<_>>()
                    );
                } else if !scale && i == 104 {
                    println!(
                        "{count} {:?}",
                        hits.iter().map(|h| &h.document.0).collect::<Vec<_>>()
                    );
                }
            }
            if scale {
                continue;
            }
            samples.sort_by(f64::total_cmp);
            println!("p50 {:.4} p95 {:.4} ms", samples[49], samples[94]);
        } else {
            criterion.bench_function(&format!("search/384/{count}"), |b| b.iter(search));
        }
    }
}
