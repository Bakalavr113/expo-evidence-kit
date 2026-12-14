use criterion::{Criterion, criterion_group, criterion_main};
use evidence_core::vector::{cosine_similarity, dot_product, magnitude, normalize};
use std::hint::black_box;

fn vector(c: &mut Criterion) {
    let a: Vec<f32> = (0..384).map(|i| (i % 31 - 15) as f32 / 16.0).collect();
    let b: Vec<f32> = a.iter().rev().copied().collect();
    let mut group = c.benchmark_group("vector/384");
    group.bench_function("dot_product", |bench| {
        bench.iter(|| dot_product(black_box(&a), black_box(&b)).unwrap())
    });
    group.bench_function("magnitude", |bench| {
        bench.iter(|| magnitude(black_box(&a)).unwrap())
    });
    group.bench_function("cosine_similarity", |bench| {
        bench.iter(|| cosine_similarity(black_box(&a), black_box(&b)).unwrap())
    });
    group.bench_function("normalize", |bench| {
        bench.iter(|| normalize(black_box(&a)).unwrap())
    });
}
criterion_group!(benches, vector);
criterion_main!(benches);
