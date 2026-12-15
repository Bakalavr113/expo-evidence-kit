use crate::{Answer, Citation, Query, Reason, StoreError, Workspace};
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
    /// The single distinct code mentioned in `text`, if there is exactly one.
    pub fn requested_code<'t>(&self, text: &'t str) -> Option<&'t str> {
        let pattern = self.config.code_pattern.as_ref()?;
        let mut tokens = code_tokens(text).filter(|token| pattern.matches(token));
        let code = tokens.next()?;
        tokens.all(|other| other == code).then_some(code)
    }

    pub fn query(&self, q: &Query) -> Result<Answer, StoreError> {
        self.check_date(q.as_of.as_deref())?;
        if q.limit > i64::MAX as usize {
            return Err(StoreError::Invalid("limit".into()));
        }
        if let Some(v) = &q.vector {
            self.config.validate_vector(v)?;
        }
        let empty = Answer::InsufficientEvidence {
            excluded_deleted: 0,
            excluded_superseded: 0,
            ambiguous: 0,
        };
        let Some(code) = self.requested_code(&q.text) else {
            return Ok(empty);
        };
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
}
