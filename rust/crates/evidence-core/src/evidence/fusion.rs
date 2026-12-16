use super::{Candidate, Document, EvidenceError, Outcome, Scored, Snapshot, rank_order, select};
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

pub(super) fn validate_codes(codes: &[&str]) -> Result<(), EvidenceError> {
    if codes.iter().any(|s| s.is_empty() || s.trim() != *s) {
        return Err(EvidenceError::InvalidCode);
    }
    Ok(())
}

impl Document<'_> {
    pub(super) fn matches(&self, required: &[&str]) -> bool {
        required.iter().all(|code| self.codes.contains(code))
    }
}

impl Snapshot<'_> {
    /// Fuse two candidate pools. Both channels use higher-is-better scores.
    /// Supply canonical codes extracted from the query. Every code is mandatory.
    pub fn fuse(
        &self,
        keyword: &[Candidate<'_>],
        semantic: &[Candidate<'_>],
        codes: &[&str],
        limit: usize,
    ) -> Result<Outcome<'_>, EvidenceError> {
        validate(codes, limit)?;
        Ok(combine(
            self.resolve(keyword, codes)?,
            self.resolve(semantic, codes)?,
            limit,
        ))
    }

    /// Fuse external keyword hits with the full scoped vector scan, before top-K.
    pub fn hybrid_search(
        &self,
        keyword: &[Candidate<'_>],
        query: &[f32],
        codes: &[&str],
        limit: usize,
    ) -> Result<Outcome<'_>, EvidenceError> {
        validate(codes, limit)?;
        let mut keywords = self.resolve(keyword, codes)?;
        let mut hits = self.scan(query, codes)?;

        // The scan already contains every eligible chunk exactly once.
        // Only keyword ranks need a lookup table, even for large corpora.
        keywords.sort_unstable_by(rank_order);
        let mut ranks = BTreeMap::new();
        for hit in keywords {
            let next = ranks.len() + 1;
            ranks
                .entry((hit.source.document, hit.source.chunk))
                .or_insert(next);
        }
        hits.sort_unstable_by(rank_order);
        for (index, hit) in hits.iter_mut().enumerate() {
            let trace = FusionTrace {
                keyword_rank: ranks.get(&(hit.source.document, hit.source.chunk)).copied(),
                semantic_rank: Some(index + 1),
            };
            hit.source.score = trace.score();
            hit.fusion = Some(trace);
        }
        Ok(select(hits, limit))
    }
}

fn validate(codes: &[&str], limit: usize) -> Result<(), EvidenceError> {
    if limit == 0 {
        return Err(EvidenceError::ZeroLimit);
    }
    validate_codes(codes)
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

fn combine<'a>(
    mut keyword: Vec<Scored<'a>>,
    mut semantic: Vec<Scored<'a>>,
    limit: usize,
) -> Outcome<'a> {
    keyword.sort_unstable_by(rank_order);
    semantic.sort_unstable_by(rank_order);
    let key = |hit: &Scored<'a>| (hit.source.document, hit.source.chunk);
    let ranked = reciprocal_rank_fusion(keyword.iter().map(key), semantic.iter().map(key));
    let mut sources = BTreeMap::new();
    for hit in keyword.into_iter().chain(semantic) {
        sources.entry(key(&hit)).or_insert(hit);
    }
    let hits = ranked
        .into_iter()
        .map(|(key, trace)| {
            let mut hit = sources.remove(&key).expect("a vote has a source");
            hit.source.score = trace.score();
            hit.fusion = Some(trace);
            hit
        })
        .collect();
    select(hits, limit)
}
