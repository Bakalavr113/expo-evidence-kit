use std::collections::BTreeMap;

const K: f64 = 60.0;

/// One-based positions after filtering and per-channel deduplication.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FusionTrace {
    pub keyword_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
}

impl FusionTrace {
    pub fn score(self) -> f64 {
        [self.keyword_rank, self.semantic_rank]
            .into_iter()
            .flatten()
            .map(|rank| 1. / (K + rank as f64))
            .sum()
    }
}

/// Combine ordered, already scoped channels. Repeated keys vote once per
/// channel and do not consume a rank. Equal fused scores use key order.
pub fn reciprocal_rank_fusion<K: Ord>(
    keyword: impl IntoIterator<Item = K>,
    semantic: impl IntoIterator<Item = K>,
) -> Vec<(K, FusionTrace)> {
    fn vote<K: Ord>(
        pool: &mut BTreeMap<K, FusionTrace>,
        keys: impl IntoIterator<Item = K>,
        keyword: bool,
    ) {
        let mut rank = 0;
        for key in keys {
            let trace = pool.entry(key).or_default();
            let slot = if keyword {
                &mut trace.keyword_rank
            } else {
                &mut trace.semantic_rank
            };
            if slot.is_none() {
                rank += 1;
                *slot = Some(rank);
            }
        }
    }
    let mut pool = BTreeMap::new();
    vote(&mut pool, keyword, true);
    vote(&mut pool, semantic, false);
    let mut hits: Vec<_> = pool.into_iter().collect();
    hits.sort_by(|a, b| b.1.score().total_cmp(&a.1.score()));
    hits
}
