//! Bounded synthetic benchmark for the Expo playground. No corpus crosses the bridge.
use evidence_core::store::{DocumentId, VectorStore, WorkspaceId};
use std::time::Instant;

fn vector(mut state: u32) -> [f32; 384] {
    std::array::from_fn(|_| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 16) as f32 - 32768.
    })
}

#[derive(uniffi::Record)]
pub struct SearchSample {
    pub milliseconds: f64,
    pub ids: Vec<String>,
    pub scores: Vec<f64>,
}

#[derive(uniffi::Object)]
pub struct BenchmarkBatch(VectorStore);

#[uniffi::export]
impl BenchmarkBatch {
    /// Each batch owns exactly 1,000 immutable rows. The caller validates 0..250.
    #[uniffi::constructor]
    pub fn new(batch: u32) -> Self {
        let mut store =
            VectorStore::new(WorkspaceId("benchmark".into()), 384).expect("fixed dimension");
        let offset = u64::from(batch) * 1000;
        for i in offset + 1..=offset + 1000 {
            store
                .upsert(
                    DocumentId(format!("{i:06}")),
                    1,
                    "synthetic",
                    &vector(i as u32),
                )
                .expect("fixed finite vectors");
        }
        Self(store)
    }

    pub fn run(&self) -> Vec<SearchSample> {
        let mut results = Vec::with_capacity(5);
        for i in 0..6 {
            let query = vector(1_000_000 + i);
            let start = Instant::now();
            let hits = self.0.search(&query, 5).expect("fixed finite query");
            let milliseconds = start.elapsed().as_secs_f64() * 1000.;
            if i > 0 {
                results.push(SearchSample {
                    milliseconds,
                    ids: hits.iter().map(|h| h.document.0.clone()).collect(),
                    scores: hits.iter().map(|h| h.score).collect(),
                });
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disjoint_deterministic_batches() {
        for batch in [0, 1, 249] {
            let store = BenchmarkBatch::new(batch);
            let a = store.run();
            assert_eq!(a.len(), 5);
            for (x, y) in a.iter().zip(store.run()) {
                assert_eq!(x.ids, y.ids);
                assert_eq!(x.scores, y.scores);
                assert_eq!(x.ids.len(), 5);
                assert!(x.scores.windows(2).all(|s| s[0] >= s[1]));
                assert!(
                    x.ids
                        .iter()
                        .all(|id| (id.parse::<u32>().unwrap() - 1) / 1000 == batch)
                );
            }
        }
    }
}
