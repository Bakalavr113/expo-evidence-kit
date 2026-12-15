//! Model-free AND retrieval. One document represents one anchored section.
use std::collections::{BTreeMap, BTreeSet};

use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

type Postings = BTreeMap<String, BTreeMap<Arc<str>, usize>>;

/// Optional, deliberately narrow Ukrainian day inflection handling.
pub fn ukrainian_terms(word: &str) -> &str {
    match word {
        "день" | "дня" | "дні" | "днів" | "днями" | "дням" | "днях" => {
            "день"
        }
        _ => word,
    }
}

/// Keep combining marks attached to prevent partial literal matches.
pub fn code_tokens(query: &str) -> impl Iterator<Item = &str> {
    query.split(|c: char| {
        !(c.is_alphanumeric()
            || matches!(c, '-' | '_')
            || unicode_normalization::char::is_combining_mark(c))
    })
}

#[derive(Default)]
pub struct LexicalIndex {
    words: Postings,
    codes: Postings,
    lengths: BTreeMap<Arc<str>, usize>,
    analyzer: Option<fn(&str) -> &str>,
    total: usize,
}

/// Analyze text for both the in-memory and SQLite indexes.
pub fn tokens(input: &str, analyzer: Option<fn(&str) -> &str>) -> Vec<String> {
    input
        .nfkc()
        .collect::<String>()
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .map(|s| {
            let lower = s.to_lowercase();
            if let Some(analyze) = analyzer {
                analyze(&lower).to_owned()
            } else {
                lower
            }
        })
        .collect()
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

    /// Resolve one distinct literal invoice code against current metadata only.
    /// Keep code boundaries independent of free-text normalization and stemming.
    pub fn invoice(&self, query: &str) -> Option<&str> {
        let mut selected = None;
        for token in code_tokens(query) {
            let Some(number) = token.strip_prefix("INV-") else {
                continue;
            };
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if selected.is_some_and(|code| code != token) {
                return None;
            }
            selected = Some(token);
        }
        let matches = self.codes.get(selected?)?;
        if matches.len() != 1 {
            return None;
        }
        matches.keys().next().map(AsRef::as_ref)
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

#[test]
fn filter_before_limit_and_clean_postings() {
    let mut index = LexicalIndex::default();
    index.replace("a", None, Some(("Оплата Київ", "INV-4180")));
    index.replace("b", None, Some(("оплата Київ", "INV-418")));
    assert_eq!(index.search("ОПЛАТА Київ", Some("INV-418"), 1), ["b"]);
    assert_eq!(index.search("inv-418", None, 1), ["b"]);
    assert!(index.search("!!!", Some("INV-418"), 1).is_empty());
    index.replace("b", Some(("оплата Київ", "INV-418")), None);
    index.replace("a", Some(("Оплата Київ", "INV-4180")), None);
    assert!(index.words.is_empty() && index.codes.is_empty());
}

#[test]
fn relevance_before_limit_and_updates() {
    let mut index = LexicalIndex::default();
    let long = ("pay later with a valid receipt", "X");
    let short = ("pay pay", "X");
    index.replace("a", None, Some(long));
    index.replace("b", None, Some(("pay later", "Y")));
    index.replace("z", None, Some(short));
    assert_eq!(index.search("pay", None, 1), ["z"]);
    assert_eq!(index.search("pay", Some("X"), 2), ["z", "a"]);
    index.replace("z", Some(short), Some(long));
    assert_eq!(index.search("pay", Some("X"), 2), ["a", "z"]);
    assert_eq!(index.search("", Some("X"), 1), ["a"]);
}

#[test]
fn normalization_and_opt_in_ukrainian_keep_codes_exact() {
    let mut plain = LexicalIndex::default();
    let mut uk = LexicalIndex::with_analyzer(ukrainian_terms);
    for index in [&mut plain, &mut uk] {
        index.replace("a", None, Some(("краи\u{306} дні １２", "INV-4180")));
        assert_eq!(index.search("КРАЙ 12", None, 1), ["a"]);
        for code in ["INV-418", "inv-4180", "INV-４１８０"] {
            assert!(index.search("край", Some(code), 1).is_empty());
        }
    }
    assert!(plain.search("днів", None, 1).is_empty());
    assert_eq!(uk.search("днів", Some("INV-4180"), 1), ["a"]);
}

#[test]
fn shared_ids_release_and_budget_tracks_unique_terms() {
    let mut index = LexicalIndex::default();
    let original = ("one two three", "X");
    let repeat = ("one one one", "X");
    assert!(
        index.projected_units(None, Some(original)) > index.projected_units(None, Some(repeat))
    );
    index.replace("item", None, Some(original));
    let id = Arc::downgrade(index.lengths.keys().next().unwrap());
    assert!(Arc::ptr_eq(
        index.lengths.keys().next().unwrap(),
        index.words["one"].keys().next().unwrap()
    ));
    let estimate = index.projected_units(Some(original), Some(repeat));
    index.replace("item", Some(original), Some(repeat));
    assert!(id.upgrade().is_none());
    assert_eq!(estimate, index.projected_units(None, None));
    index.replace("other", None, Some(repeat));
    let remaining = index.projected_units(Some(repeat), None);
    index.replace("item", Some(repeat), None);
    assert_eq!(remaining, index.projected_units(None, None));
    index.replace("other", Some(repeat), None);
    assert_eq!(index.projected_units(None, None), 0);
}

#[test]
fn exact_invoice_rejects_mentions_conflicts_and_malformed_boundaries() {
    let mut index = LexicalIndex::default();
    let source = ("14 days", "INV-418");
    index.replace("a", None, Some(("mentions INV-418", "INV-4180")));
    assert_eq!(index.invoice("INV-418"), None);
    index.replace("z", None, Some(source));
    assert_eq!(index.invoice("INV-418, INV-418?"), Some("z"));
    for query in [
        "INV-418 INV-4180",
        "INV-0418",
        "XINV-418",
        "INV-418-A",
        "INV-418_2",
        "INV-418\u{301}",
        "INV-４１８",
        "inv-418",
        "INV-",
    ] {
        assert_eq!(index.invoice(query), None, "{query}");
    }
    index.replace("b", None, Some(source));
    assert_eq!(index.invoice("INV-418"), None);
    index.replace("b", Some(source), None);
    assert_eq!(index.invoice("INV-418"), Some("z"));
}
