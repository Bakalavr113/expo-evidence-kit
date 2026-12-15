use crate::{
    Analyzer, Change, CodeBody, CodePattern, StoreError, Workspace, WorkspaceConfig,
    database::valid,
};
use evidence_core::{lexical, vector::normalize};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::HashMap;

impl CodePattern {
    pub(crate) fn matches(&self, code: &str) -> bool {
        code.strip_prefix(&self.prefix).is_some_and(|body| {
            !body.is_empty()
                && body.bytes().all(|b| match self.body {
                    CodeBody::Digits => b.is_ascii_digit(),
                    CodeBody::Alphanumeric => b.is_ascii_alphanumeric(),
                })
        })
    }
}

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
            let analyzer = match self.analyzer {
                Analyzer::Plain => None,
                Analyzer::Ukrainian => Some(lexical::ukrainian_terms as fn(&str) -> &str),
            };
            for chunk in chunks {
                let quote = sources
                    .get(&chunk.anchor)
                    .and_then(|text| text.get(chunk.start..chunk.end))
                    .filter(|q| !q.is_empty())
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
                    terms: lexical::tokens(quote, analyzer).join(" "),
                    vector,
                });
            }
        }
        Ok(row)
    }
}

impl Revision<'_> {
    pub(crate) fn insert(&self, tx: &Transaction<'_>, index: usize) -> Result<(), StoreError> {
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
                    Ok(())
                } else {
                    Err(StoreError::Conflict { index })
                };
            }
        }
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
        if changes.len() > 100 {
            return Err(StoreError::Invalid("batch exceeds 100 changes".into()));
        }
        let rows = changes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                self.config
                    .prepare(c)
                    .map_err(|e| StoreError::Invalid(format!("change {i}: {e}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let tx = self
            .writer
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (index, row) in rows.iter().enumerate() {
            row.insert(&tx, index)?;
        }
        tx.commit()?;
        Ok(())
    }
}
