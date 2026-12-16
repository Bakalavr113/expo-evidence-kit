use crate::{Answer, Citation, Query, Reason, StoreError, Workspace, tiles::Best};
use evidence_core::{
    evidence::{FusionTrace, reciprocal_rank_fusion},
    gate::decide,
    lexical::{code_tokens, is_code_char},
};
use rusqlite::params;
use std::collections::HashMap;

// Start with documents carrying the literal, then resolve their current revision
// across ALL codes, including tombstones. Future occurrences do not count.
const MATCHES: &str = "
WITH history AS (
 SELECT c.document, max(c.revision) AS last_match
 FROM codes c JOIN revisions r USING(document,revision)
 WHERE c.code=?1 AND (r.effective_from IS NULL OR r.effective_from<=?2)
 GROUP BY c.document
)
SELECT h.document,h.last_match,r.revision,r.hash IS NULL
FROM history h JOIN revisions r ON r.document=h.document AND r.revision=(
 SELECT max(revision) FROM revisions WHERE document=h.document
 AND (effective_from IS NULL OR effective_from<=?2)
)";

// The one definition of eligibility for both channels. Source order breaks ties.
const SCOPE: &str = "
SELECT c.rowid FROM chunks c WHERE c.revision=(
 SELECT max(revision) FROM revisions WHERE document=c.document
 AND (effective_from IS NULL OR effective_from<=?1))
AND NOT EXISTS(SELECT 1 FROM json_each(?2) f WHERE NOT EXISTS(
 SELECT 1 FROM codes k WHERE k.document=c.document
 AND k.revision=c.revision AND k.code=f.value))
ORDER BY c.document,c.revision,c.ordinal";

/// Chunk row IDs and ranks behind a query ID. Enough for one full request queue.
pub(crate) type Issued = (u64, Vec<(i64, FusionTrace)>);
const ISSUED: usize = 32;

/// Eligible chunks for one date and code filter, with their position in source order.
#[derive(Debug)]
pub(crate) struct Scope {
    as_of: Option<String>,
    codes: Vec<String>,
    order: HashMap<i64, u32>,
}

/// Whether a chunk without spaces holds only `code`, with punctuation around it and
/// perhaps prose after a dash. Anything else could be a longer identifier.
fn stands_alone(chunk: &str, code: &str) -> bool {
    let trim = |part: &str| part.trim_matches(|c| !is_code_char(c)).to_owned();
    // Phones turn two hyphens into a dash, so `INV-418—2` or `INV-418—A` can be a suffix.
    // Only a word of two or more letters that is not an abbreviation counts as prose.
    let prose = |part: &str| {
        part.chars().filter(|c| c.is_alphabetic()).count() > 1
            && !part.chars().any(char::is_numeric)
            && part.chars().any(|c| c.is_alphabetic() && !c.is_uppercase())
    };
    chunk.split(['—', '–']).map(trim).all(|part| {
        let literal = part
            .strip_suffix("'s")
            .or_else(|| part.strip_suffix("’s"))
            .unwrap_or(&part);
        part.is_empty()
            || prose(&part) && !part.contains(code)
            || literal.split([',', ';']).all(|one| one == code)
    })
}

impl Workspace {
    /// The single distinct code mentioned in `text`, if there is exactly one. A match
    /// inside a longer identifier or beside a malformed code gives `None`.
    pub fn requested_code<'t>(&self, text: &'t str) -> Option<&'t str> {
        let pattern = self.config.code_pattern.as_ref()?;
        let mut found = None;
        for chunk in text.split_whitespace() {
            for token in code_tokens(chunk) {
                if pattern.matches(token) {
                    if found.is_some_and(|code| code != token) || !stands_alone(chunk, token) {
                        return None;
                    }
                    found = Some(token);
                } else if pattern.resembles(token) {
                    return None;
                }
            }
        }
        found
    }

    pub fn query(&self, q: &Query) -> Result<Answer, StoreError> {
        self.query_with_wait(q, true)
    }
    pub fn wait_for_vectors(&self) -> Result<(), StoreError> {
        self.index.ready(true)
    }
    pub fn query_with_wait(&self, q: &Query, wait: bool) -> Result<Answer, StoreError> {
        self.check_date(q.as_of.as_deref())?;
        if q.limit > i64::MAX as usize {
            return Err(StoreError::Invalid("limit".into()));
        }
        let vector = q
            .vector
            .as_deref()
            .map(|v| self.config.validate_vector(v))
            .transpose()?;
        let empty = Answer::InsufficientEvidence {
            excluded_deleted: 0,
            excluded_superseded: 0,
            ambiguous: 0,
        };
        let Some(code) = self.requested_code(&q.text) else {
            let malformed = self.config.code_pattern.as_ref().is_some_and(|pattern| {
                code_tokens(&q.text).any(|t| pattern.matches(t) || pattern.resembles(t))
            });
            // Several codes or a mistyped one must not become a partial text match.
            if malformed {
                return Ok(empty);
            }
            return self.hybrid(q, vector.as_deref(), wait, empty);
        };
        self.exact(q, code)
    }

    /// Literal lookup never falls back to either candidate channel.
    pub fn lookup_code(&self, q: &Query) -> Result<Answer, StoreError> {
        self.check_date(q.as_of.as_deref())?;
        match self.requested_code(&q.text) {
            Some(code) => self.exact(q, code),
            None => Ok(Answer::InsufficientEvidence {
                excluded_deleted: 0,
                excluded_superseded: 0,
                ambiguous: 0,
            }),
        }
    }

    fn exact(&self, q: &Query, code: &str) -> Result<Answer, StoreError> {
        let mut matches = self.reader.prepare_cached(MATCHES)?;
        let mut rows = matches.query(params![code, q.as_of])?;
        let mut required = self.reader.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM codes WHERE code=? AND document=? AND revision=?)",
        )?;
        let mut selected = None;
        let mut deleted = 0;
        let mut superseded = 0;
        let mut matching = 0;
        while let Some(row) = rows.next()? {
            let document: String = row.get(0)?;
            let revision: u64 = row.get(2)?;
            if row.get::<_, bool>(3)? {
                deleted += 1;
                continue;
            }
            if row.get::<_, u64>(1)? != revision {
                superseded += 1;
                continue;
            }
            let mut eligible = true;
            for filter in &q.codes {
                if !required
                    .query_row(params![filter, document, revision], |r| r.get::<_, bool>(0))?
                {
                    eligible = false;
                    break;
                }
            }
            if eligible {
                matching += 1;
                selected = Some((document, revision));
            }
        }
        if let Some((document, revision)) = selected
            && matching == 1
            && q.limit > 0
        {
            let citations = self
                .reader
                .prepare_cached(
                    "SELECT anchor,start,end,quote FROM chunks
             WHERE document=? AND revision=? ORDER BY ordinal LIMIT ?",
                )?
                .query_map(params![document, revision, q.limit], |row| {
                    Ok(Citation {
                        workspace: self.name.clone(),
                        document: document.clone(),
                        revision,
                        anchor: row.get(0)?,
                        start: row.get(1)?,
                        end: row.get(2)?,
                        quote: row.get(3)?,
                        keyword_rank: None,
                        semantic_rank: None,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if citations.is_empty() {
                return Err(StoreError::Corrupt);
            }
            return Ok(Answer::Supported {
                reason: Reason::ExactCode,
                citations,
            });
        }
        Ok(Answer::InsufficientEvidence {
            excluded_deleted: deleted,
            excluded_superseded: superseded,
            ambiguous: if matching > 1 { matching } else { 0 },
        })
    }

    /// Keep the latest scope until a write. Repeated questions usually share it.
    fn load_scope(&self, q: &Query) -> Result<(), StoreError> {
        if matches!(&*self.scope.borrow(), Some(s) if s.as_of == q.as_of && s.codes == q.codes) {
            return Ok(());
        }
        let codes =
            serde_json::to_string(&q.codes).map_err(|_| StoreError::Invalid("codes".into()))?;
        let mut order = HashMap::new();
        let mut stmt = self.reader.prepare_cached(SCOPE)?;
        let mut rows = stmt.query(params![q.as_of, codes])?;
        while let Some(row) = rows.next()? {
            let next = u32::try_from(order.len())
                .map_err(|_| StoreError::Invalid("workspace size".into()))?;
            order.insert(row.get(0)?, next);
        }
        self.scope.replace(Some(Scope {
            as_of: q.as_of.clone(),
            codes: q.codes.clone(),
            order,
        }));
        Ok(())
    }

    fn hybrid(
        &self,
        q: &Query,
        vector: Option<&[f32]>,
        wait: bool,
        empty: Answer,
    ) -> Result<Answer, StoreError> {
        if q.limit == 0 {
            return Ok(empty);
        }
        if vector.is_some() {
            self.index.ready(wait)?;
        }
        self.load_scope(q)?;
        let cached = self.scope.borrow();
        let order = &cached.as_ref().ok_or(StoreError::Corrupt)?.order;
        let mut keyword = Best::default();
        let terms = self
            .config
            .query_terms(&q.text)
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(" OR ");
        if !terms.is_empty() {
            let mut stmt = self.reader.prepare_cached(
                "SELECT rowid,bm25(chunk_terms) FROM chunk_terms WHERE chunk_terms MATCH ?",
            )?;
            let mut rows = stmt.query([terms])?;
            while let Some(row) = rows.next()? {
                let id = row.get(0)?;
                if let Some(&order) = order.get(&id) {
                    // FTS5 scores are negative for better matches.
                    keyword.offer(-row.get::<_, f64>(1)?, (order, id));
                }
            }
        }
        let semantic = vector.map_or_else(Best::default, |v| self.index.rank(v, order));
        let hits = reciprocal_rank_fusion(keyword.keys(), semantic.keys());
        if hits.is_empty() {
            return Ok(empty);
        }
        // One eligible revision per document. Suppress overlap only after both channels vote.
        let mut selected = Vec::new();
        let mut ranges = Vec::new();
        let mut stmt = self
            .reader
            .prepare_cached("SELECT document,anchor,start,end FROM chunks WHERE rowid=?")?;
        for ((_, id), trace) in hits {
            let range: (String, String, usize, usize) =
                stmt.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            if ranges.iter().any(|(doc, anchor, start, end)| {
                doc == &range.0 && anchor == &range.1 && *start < range.3 && range.2 < *end
            }) {
                continue;
            }
            ranges.push(range);
            selected.push((id, trace));
            if selected.len() == q.limit.min(5) {
                break;
            }
        }
        self.candidates(selected)
    }

    /// AND keyword search. A match is related text and not a verified answer.
    pub fn keyword(
        &self,
        text: &str,
        code: Option<&str>,
        limit: usize,
        date: Option<&str>,
    ) -> Result<Answer, StoreError> {
        let rows = self.keyword_rows(text, code, limit, date)?;
        if rows.is_empty() {
            return Ok(Answer::InsufficientEvidence {
                excluded_deleted: 0,
                excluded_superseded: 0,
                ambiguous: 0,
            });
        }
        self.candidates(
            rows.into_iter()
                .map(|id| (id, Default::default()))
                .collect(),
        )
    }

    fn cite(&self, hits: &[(i64, FusionTrace)]) -> Result<Vec<Citation>, StoreError> {
        let mut stmt = self.reader.prepare_cached(
            "SELECT document,revision,anchor,start,end,quote FROM chunks WHERE rowid=?",
        )?;
        hits.iter()
            .map(|(id, t)| {
                Ok(stmt.query_row([id], |r| {
                    Ok(Citation {
                        workspace: self.name.clone(),
                        document: r.get(0)?,
                        revision: r.get(1)?,
                        anchor: r.get(2)?,
                        start: r.get(3)?,
                        end: r.get(4)?,
                        quote: r.get(5)?,
                        keyword_rank: t.keyword_rank,
                        semantic_rank: t.semantic_rank,
                    })
                })?)
            })
            .collect()
    }

    fn candidates(&self, hits: Vec<(i64, FusionTrace)>) -> Result<Answer, StoreError> {
        let citations = self.cite(&hits)?;
        // Split the 53 bits of a JS-safe integer between generation and sequence.
        let next = self.sequence.get() + 1;
        if next >= 1 << 21 || self.generation > u32::MAX as u64 {
            return Err(StoreError::Closed);
        }
        self.sequence.set(next);
        let query_id = (self.generation << 21) | u64::from(next);
        let mut issued = self.issued.borrow_mut();
        if issued.len() == ISSUED {
            issued.pop_front();
        }
        issued.push_back((query_id, hits));
        Ok(Answer::Candidates {
            query_id,
            citations,
        })
    }

    /// Apply the configured gate to one score per candidate of `query_id`, in citation
    /// order. Only the top candidate can become supported. Without a gate the candidates
    /// stay unverified. Any write, another workspace or 32 newer queries retire the ID.
    pub fn verify(&self, query_id: u64, scores: &[f32]) -> Result<Answer, StoreError> {
        let issued = self.issued.borrow();
        let (_, hits) = issued
            .iter()
            .find(|(id, _)| *id == query_id)
            .ok_or(StoreError::Closed)?;
        if scores.len() != hits.len() || scores.iter().any(|s| !s.is_finite()) {
            return Err(StoreError::Invalid("scores".into()));
        }
        let Some(gate) = &self.config.gate else {
            return Ok(Answer::Candidates {
                query_id,
                citations: self.cite(hits)?,
            });
        };
        Ok(match decide(scores, gate.kind, gate.threshold) {
            Some(top) => Answer::Supported {
                reason: Reason::Verified,
                citations: self.cite(&hits[top..=top])?,
            },
            None => Answer::InsufficientEvidence {
                excluded_deleted: 0,
                excluded_superseded: 0,
                ambiguous: 0,
            },
        })
    }
}

#[test]
fn scope_reads_only_indexes_in_source_order() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    let plan = db
        .prepare(&format!("EXPLAIN QUERY PLAN {SCOPE}"))
        .unwrap()
        .query_map(params!["2027-01-01", "[]"], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        plan[0].contains("COVERING INDEX") && !plan.join(" ").contains("TEMP B-TREE"),
        "{plan:?}"
    );
}
