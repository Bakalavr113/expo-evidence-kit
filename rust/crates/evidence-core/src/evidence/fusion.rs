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

fn combine<'a>(keyword: Vec<Scored<'a>>, semantic: Vec<Scored<'a>>, limit: usize) -> Outcome<'a> {
    // Workspace and revision are fixed by the snapshot before either list votes.
    let mut pooled = BTreeMap::new();
    for (channel, mut hits) in [keyword, semantic].into_iter().enumerate() {
        hits.sort_unstable_by(rank_order);
        let mut rank = 0;
        for hit in hits {
            let key = (hit.source.document, hit.source.chunk);
            let entry = pooled.entry(key).or_insert(hit);
            let trace = entry.fusion.get_or_insert_default();
            let slot = if channel == 0 {
                &mut trace.keyword_rank
            } else {
                &mut trace.semantic_rank
            };
            if slot.is_none() {
                rank += 1;
                *slot = Some(rank);
                entry.source.score = trace.score();
            }
        }
    }
    select(pooled.into_values().collect(), limit)
}
