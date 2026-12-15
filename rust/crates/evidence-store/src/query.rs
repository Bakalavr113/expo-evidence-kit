use crate::{Answer, Citation, Query, Reason, StoreError, Workspace, write::valid_date};
use evidence_core::lexical::code_tokens;
use rusqlite::params;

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

impl Workspace {
    pub fn query(&self, q: &Query) -> Result<Answer, StoreError> {
        if !q.as_of.as_deref().is_none_or(valid_date) || q.limit > i64::MAX as usize {
            return Err(StoreError::Invalid("date or limit".into()));
        }
        if let Some(v) = &q.vector {
            self.config.validate_vector(v)?;
        }
        let empty = Answer::InsufficientEvidence {
            excluded_deleted: 0,
            excluded_superseded: 0,
        };
        let Some(pattern) = &self.config.code_pattern else {
            return Ok(empty);
        };
        let mut tokens = code_tokens(&q.text).filter(|token| pattern.matches(token));
        let Some(code) = tokens.next() else {
            return Ok(empty);
        };
        if tokens.any(|other| other != code) {
            return Ok(empty);
        }
        let mut matches = self.reader.prepare_cached(MATCHES)?;
        let mut rows = matches.query(params![code, q.as_of])?;
        let mut required = self.reader.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM codes WHERE code=? AND document=? AND revision=?)",
        )?;
        let mut selected = None;
        let mut deleted = 0;
        let mut superseded = 0;
        let mut ambiguous = false;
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
            if eligible && selected.replace((document, revision)).is_some() {
                ambiguous = true;
            }
        }
        if let Some((document, revision)) = selected
            && !ambiguous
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
        })
    }
}
