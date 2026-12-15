use criterion::{Criterion, criterion_group, criterion_main};
#[path = "../tests/support/lexical_index.rs"]
mod lexical_index;
use lexical_index::LexicalIndex;
fn bench(c: &mut Criterion) {
    let mut index = LexicalIndex::default();
    let mut previous = 0;
    for size in [1000, 10000, 100000] {
        for i in previous..size {
            index.replace(
                &format!("{i:06}"),
                None,
                Some(("payment due in 14 days", &format!("INV-{i}"))),
            );
        }
        previous = size;
        for (label, code) in [("common", None), ("filtered", Some("INV-418"))] {
            c.bench_function(&format!("lexical/{label}/{size}"), |b| {
                b.iter(|| index.search("payment", code, 5))
            });
        }
    }
}
criterion_group!(benches, bench);
criterion_main!(benches);
