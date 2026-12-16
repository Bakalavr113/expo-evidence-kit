use crate::{
    Analyzer, ApplyOptions, Change, StoreError, Workspace, WorkspaceConfig, database::valid,
};
use evidence_core::{lexical, vector::normalize};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::HashMap;

// Only canonical dates sort chronologically as SQLite TEXT.
pub(crate) fn valid_date(date: &str) -> bool {
    if date.len() != 10
        || !date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = date[..4].parse::<u32>().unwrap();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match &date[5..7] {
        "02" => {
            if leap {
                29
            } else {
                28
            }
        }
        "04" | "06" | "09" | "11" => 30,
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        _ => return false,
    };
    (1..=days).contains(&date[8..].parse::<u32>().unwrap())
}

struct Chunk<'a> {
    anchor: &'a str,
    start: usize,
    quote: &'a str,
    terms: String,
    vector: Option<Vec<u8>>,
}
pub(crate) struct Revision<'a> {
    id: &'a str,
    revision: u64,
    date: Option<&'a str>,
    hash: Option<&'a str>,
    chunks: Vec<Chunk<'a>>,
    codes: &'a [String],
}

impl WorkspaceConfig {
    /// The one text analysis shared by writes, queries and upgrades.
    pub(crate) fn terms(&self, text: &str) -> Vec<String> {
        let analyzer = match self.analyzer {
            Analyzer::Plain => None,
            Analyzer::Ukrainian => Some(lexical::ukrainian_terms as fn(&str) -> &str),
        };
        lexical::tokens(text, analyzer)
    }

    // Deduplicate only queries. Document frequencies still matter for BM25.
    pub(crate) fn query_terms(&self, text: &str) -> Vec<String> {
        let mut terms = self.terms(text);
        terms.sort_unstable();
        terms.dedup();
        terms
    }

    pub(crate) fn validate_vector(&self, v: &[f32]) -> Result<Vec<f32>, StoreError> {
        if self.dimension != Some(v.len()) {
            return Err(StoreError::Invalid("vector dimension".into()));
        }
        normalize(v).map_err(|_| StoreError::Invalid("vector".into()))
    }

    pub(crate) fn prepare<'a>(&self, change: &'a Change) -> Result<Revision<'a>, StoreError> {
        let (id, revision, date) = match change {
            Change::Remove {
                id,
                revision,
                effective_from,
            }
            | Change::Upsert {
                id,
                revision,
                effective_from,
                ..
            } => (id, *revision, effective_from.as_deref()),
        };
        if !valid(id, 96) || revision > i64::MAX as u64 || !date.is_none_or(valid_date) {
            return Err(StoreError::Invalid("revision metadata".into()));
        }
        let mut row = Revision {
            id,
            revision,
            date,
            hash: None,
            chunks: vec![],
            codes: &[],
        };
        if let Change::Upsert {
            hash,
            sections,
            chunks,
            codes,
            ..
        } = change
        {
            if !valid(hash, usize::MAX) || chunks.is_empty() {
                return Err(StoreError::Invalid("hash or chunks".into()));
            }
            if codes.iter().any(|code| {
                !self
                    .code_pattern
                    .as_ref()
                    .is_some_and(|pattern| pattern.matches(code))
            }) {
                return Err(StoreError::Invalid("code".into()));
            }
            row.hash = Some(hash);
            row.codes = codes;
            let mut sources = HashMap::new();
            for section in sections {
                if !valid(&section.anchor, 128)
                    || sources.insert(&section.anchor, &section.text).is_some()
                {
                    return Err(StoreError::Invalid("section anchor".into()));
                }
            }
            let mut ranges = std::collections::HashSet::new();
            for chunk in chunks {
                if !ranges.insert((&chunk.anchor, chunk.start, chunk.end)) {
                    return Err(StoreError::Invalid("duplicate chunk".into()));
                }
                let quote = sources
                    .get(&chunk.anchor)
                    .and_then(|text| text.get(chunk.start..chunk.end))
                    .filter(|q| !q.trim().is_empty())
                    .ok_or_else(|| StoreError::Invalid("chunk range or anchor".into()))?;
                let vector = chunk
                    .vector
                    .as_deref()
                    .map(|v| self.validate_vector(v))
                    .transpose()?
                    .map(|v| v.into_iter().flat_map(f32::to_le_bytes).collect());
                row.chunks.push(Chunk {
                    anchor: &chunk.anchor,
                    start: chunk.start,
                    quote,
                    terms: self.terms(quote).join(" "),
                    vector,
                });
            }
        }
        Ok(row)
    }
}

impl Revision<'_> {
    /// Attach vectors supplied with an otherwise identical write. The hash vouches for
    /// the text, so a chunk that does not line up with the stored one is a conflict.
    fn fill_vectors(&self, tx: &Transaction<'_>, index: usize) -> Result<(), StoreError> {
        for (ordinal, c) in self.chunks.iter().enumerate() {
            let Some(vector) = &c.vector else { continue };
            let stored = tx
                .prepare_cached(
                    "SELECT rowid,vector,anchor=?4 AND start=?5 AND end=?6 FROM chunks
                     WHERE document=?1 AND revision=?2 AND ordinal=?3",
                )?
                .query_row(
                    params![
                        self.id,
                        self.revision,
                        ordinal,
                        c.anchor,
                        c.start,
                        c.start + c.quote.len()
                    ],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, Option<Vec<u8>>>(1)?,
                            r.get::<_, bool>(2)?,
                        ))
                    },
                )
                .optional()?;
            match stored {
                Some((id, old, true))
                    if old
                        .as_ref()
                        .is_none_or(|b| crate::tiles::malformed(b, vector.len() / 4)) =>
                {
                    tx.prepare_cached("UPDATE chunks SET vector=? WHERE rowid=?")?
                        .execute(params![vector, id])?;
                }
                Some((_, Some(old), true)) if &old == vector => {}
                _ => return Err(StoreError::Conflict { index }),
            }
        }
        Ok(())
    }

    /// `through` is the last compaction date. Changes up to it are already in force.
    pub(crate) fn insert(
        &self,
        tx: &Transaction<'_>,
        index: usize,
        options: ApplyOptions,
        through: Option<&str>,
    ) -> Result<(), StoreError> {
        let current = tx
            .prepare_cached(
                "SELECT revision, hash, effective_from FROM revisions
             WHERE document=? ORDER BY revision DESC LIMIT 1",
            )?
            .query_row([self.id], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .optional()?;
        if let Some((revision, hash, date)) = current {
            if self.revision < revision {
                return Err(StoreError::Stale { index });
            }
            if self.revision == revision {
                return if self.hash == hash.as_deref() && self.date == date.as_deref() {
                    self.fill_vectors(tx, index)
                } else {
                    Err(StoreError::Conflict { index })
                };
            }
        }
        if !options.supersede_scheduled
            && tx
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM revisions WHERE document=?1
                     AND effective_from>coalesce(?2,'') AND effective_from>coalesce(?3,''))",
                )?
                .query_row(params![self.id, self.date, through], |r| r.get(0))?
        {
            return Err(StoreError::ScheduledConflict { index });
        }
        // Text that no date can reach any more leaves the index and the disk now.
        tx.prepare_cached(
            "DELETE FROM chunks WHERE document=?1 AND (?2 IS NULL OR EXISTS(
                SELECT 1 FROM revisions r WHERE r.document=?1 AND r.revision=chunks.revision
                AND r.effective_from>=?2))",
        )?
        .execute(params![self.id, self.date])?;
        tx.prepare_cached(
            "INSERT INTO revisions(document,revision,effective_from,hash) VALUES (?,?,?,?)",
        )?
        .execute(params![self.id, self.revision, self.date, self.hash])?;
        for (ordinal, c) in self.chunks.iter().enumerate() {
            tx.prepare_cached(
                "INSERT INTO chunks(document,revision,ordinal,anchor,start,end,quote,terms,vector)
             VALUES (?,?,?,?,?,?,?,?,?)",
            )?
            .execute(params![
                self.id,
                self.revision,
                ordinal,
                c.anchor,
                c.start,
                c.start + c.quote.len(),
                c.quote,
                c.terms,
                c.vector
            ])?;
        }
        for code in self.codes {
            tx.prepare_cached(
                "INSERT INTO codes(code,document,revision) VALUES (?,?,?) ON CONFLICT DO NOTHING",
            )?
            .execute(params![code, self.id, self.revision])?;
        }
        Ok(())
    }
}

impl Workspace {
    /// Validate before taking the write lock. Dropping an uncommitted transaction rolls it back.
    pub fn apply(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.apply_with(changes, ApplyOptions::default())
    }
    pub fn apply_with(
        &mut self,
        changes: &[Change],
        options: ApplyOptions,
    ) -> Result<(), StoreError> {
        self.apply_indexed(changes, options).map_err(|(_, e)| e)
    }
    /// Preserve the input position for adapters without parsing error messages.
    pub fn apply_indexed(
        &mut self,
        changes: &[Change],
        options: ApplyOptions,
    ) -> Result<(), (Option<usize>, StoreError)> {
        if changes.len() > 100 {
            return Err((
                None,
                StoreError::Invalid("batch exceeds 100 changes".into()),
            ));
        }
        let rows = changes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                self.config
                    .prepare(c)
                    .map_err(|e| (Some(i), StoreError::Invalid(format!("change {i}: {e}"))))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let tx = self
            .writer
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| (None, e.into()))?;
        for (index, row) in rows.iter().enumerate() {
            row.insert(&tx, index, options, self.compacted_through.as_deref())
                .map_err(|e| (Some(index), e))?;
        }
        self.index
            .commit(tx, self.config.dimension)
            .map_err(|e| (None, e))?;
        self.after_commit();
        Ok(())
    }
}
