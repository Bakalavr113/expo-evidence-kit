//! In-memory AND index with BM25. Not shipped: an independent reference for the
//! SQLite index, and the keyword channel of the examples and benchmarks.
#![allow(dead_code)]
use evidence_core::lexical::tokens;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type Postings = BTreeMap<String, BTreeMap<Arc<str>, usize>>;

#[derive(Default)]
pub struct LexicalIndex {
    pub words: Postings,
    pub codes: Postings,
    pub lengths: BTreeMap<Arc<str>, usize>,
    analyzer: Option<fn(&str) -> &str>,
    total: usize,
}

// The free-text alias preserves the original ASCII case-insensitive lookup.
// Exact metadata always uses the untouched code.
fn section_terms(text: &str, code: &str, analyzer: Option<fn(&str) -> &str>) -> Vec<String> {
    let mut terms = tokens(text, analyzer);
    if !code.is_empty() {
        terms.push(code.to_ascii_lowercase());
    }
    terms
}

fn remove(map: &mut Postings, key: &str, id: &str) {
    if let Some(set) = map.get_mut(key) {
        set.remove(id);
        if set.is_empty() {
            map.remove(key);
        }
    }
}

impl LexicalIndex {
    pub fn with_analyzer(analyze: fn(&str) -> &str) -> Self {
        Self {
            analyzer: Some(analyze),
            ..Self::default()
        }
    }

    /// Admission units for mobile callers. Count postings and keys independently
    /// so a vocabulary of singletons cannot hide behind a small input byte count.
    pub fn projected_units(&self, old: Option<(&str, &str)>, new: Option<(&str, &str)>) -> usize {
        let mut postings = self.total;
        let mut keys = self.words.len();
        let mut removed = BTreeSet::new();
        if let Some((text, code)) = old {
            let terms = section_terms(text, code, self.analyzer);
            postings = postings.saturating_sub(terms.len());
            for term in terms {
                if self.words.get(&term).is_some_and(|ids| ids.len() == 1) {
                    removed.insert(term);
                }
            }
            keys -= removed.len();
        }
        if let Some((text, code)) = new {
            let terms = section_terms(text, code, self.analyzer);
            postings += terms.len();
            keys += terms
                .into_iter()
                .filter(|term| removed.contains(term) || !self.words.contains_key(term))
                .collect::<BTreeSet<_>>()
                .len();
        }
        postings
            .saturating_mul(96)
            .saturating_add(keys.saturating_mul(512))
    }

    /// The caller supplies the previous active section, if any.
    pub fn replace(&mut self, id: &str, old: Option<(&str, &str)>, new: Option<(&str, &str)>) {
        if let Some((text, code)) = old {
            self.total -= self.lengths.remove(id).unwrap_or_default();
            remove(&mut self.codes, code, id);
            for term in section_terms(text, code, self.analyzer) {
                remove(&mut self.words, &term, id);
            }
        }
        if let Some((text, code)) = new {
            let id: Arc<str> = id.into();
            if !code.is_empty() {
                self.codes
                    .entry(code.into())
                    .or_default()
                    .insert(id.clone(), 0);
            }
            let mut len = 0;
            for term in section_terms(text, code, self.analyzer) {
                *self
                    .words
                    .entry(term)
                    .or_default()
                    .entry(id.clone())
                    .or_default() += 1;
                len += 1;
            }
            self.total += len;
            self.lengths.insert(id, len);
        }
    }

    /// Intersect required terms and exact metadata, then rank by BM25.
    pub fn search(&self, query: &str, code: Option<&str>, limit: usize) -> Vec<&str> {
        let words: BTreeSet<_> = tokens(query, self.analyzer).into_iter().collect();
        if limit == 0 || self.lengths.is_empty() {
            return vec![];
        }
        let mut sets = Vec::new();
        if let Some(code) = code {
            let Some(ids) = self.codes.get(code) else {
                return vec![];
            };
            if query.trim().is_empty() {
                return ids.keys().take(limit).map(AsRef::as_ref).collect();
            }
            sets.push((ids, 0.));
        }
        if words.is_empty() {
            return vec![];
        }
        let n = self.lengths.len() as f64;
        for term in words {
            let Some(ids) = self.words.get(&term) else {
                return vec![];
            };
            let idf = ((n + 1.) / (ids.len() as f64 + 0.5)).ln();
            sets.push((ids, idf));
        }
        sets.sort_by_key(|(ids, _)| ids.len());
        let avg = self.total as f64 / n;
        let mut best: Vec<(&str, f64)> = Vec::new();
        for id in sets[0].0.keys() {
            let norm = 1.2 * (0.25 + 0.75 * self.lengths[id] as f64 / avg);
            let Some(score) = sets.iter().try_fold(0., |sum, (ids, idf)| {
                let tf = *ids.get(id)? as f64;
                Some(sum + idf * tf * 2.2 / (tf + norm))
            }) else {
                continue;
            };
            // IDs arrive in ascending order, so equal scores stay stable.
            let pos = best.partition_point(|(_, s)| *s >= score);
            if pos < limit {
                if best.len() == limit {
                    best.pop();
                }
                best.insert(pos, (id, score));
            }
        }
        best.into_iter().map(|(id, _)| id).collect()
    }
}
