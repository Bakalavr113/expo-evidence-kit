//! Typed one-section mobile API. Only the native module supplies the storage root.
use evidence_store::{
    self as store, Analyzer, CodeBody, CodePattern, OpenOptions, WorkspaceConfig,
    legacy::{LegacySection, Row},
};
use std::sync::{Arc, Mutex};

#[derive(Debug, PartialEq, uniffi::Error)]
pub enum StoreError {
    Busy,
    Closed,
    Corrupt,
    Io,
    ConfigMismatch,
    Unimplemented,
    InvalidWorkspace,
    InvalidCodePrefix,
    InvalidRequest,
    InvalidQuery,
    InvalidDocument { index: Option<u32> },
    Stale { index: u32 },
    Conflict { index: u32 },
    ScheduledConflict { index: u32 },
    HistoryCompacted,
}
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for StoreError {}
impl From<store::StoreError> for StoreError {
    fn from(e: store::StoreError) -> Self {
        use store::StoreError as E;
        match e {
            E::Busy => Self::Busy,
            E::Closed => Self::Closed,
            E::Corrupt => Self::Corrupt,
            E::Io => Self::Io,
            E::ConfigMismatch => Self::ConfigMismatch,
            E::Unimplemented => Self::Unimplemented,
            E::Invalid(_) => Self::InvalidDocument { index: None },
            E::Stale { index } => Self::Stale { index: index as _ },
            E::Conflict { index } => Self::Conflict { index: index as _ },
            E::ScheduledConflict { index } => Self::ScheduledConflict { index: index as _ },
            E::HistoryCompacted => Self::HistoryCompacted,
        }
    }
}
fn valid(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.contains('\0')
}
#[derive(uniffi::Record)]
pub struct Pattern {
    pub prefix: String,
    pub alphanumeric: bool,
}
impl Pattern {
    fn checked(self) -> Result<CodePattern, StoreError> {
        if self.prefix.is_empty()
            || !self
                .prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(StoreError::InvalidCodePrefix);
        }
        Ok(CodePattern {
            prefix: self.prefix,
            body: if self.alphanumeric {
                CodeBody::Alphanumeric
            } else {
                CodeBody::Digits
            },
        })
    }
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Section {
    pub text: String,
    pub anchor: String,
    pub code: String,
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct StoredRow {
    pub id: String,
    pub revision: u64,
    pub section: Option<Section>,
}
impl From<StoredRow> for Row {
    fn from(r: StoredRow) -> Self {
        Self {
            id: r.id,
            revision: r.revision,
            section: r.section.map(|s| LegacySection {
                text: s.text,
                anchor: s.anchor,
                code: s.code,
            }),
        }
    }
}
impl From<Row> for StoredRow {
    fn from(r: Row) -> Self {
        Self {
            id: r.id,
            revision: r.revision,
            section: r.section.map(|s| Section {
                text: s.text,
                anchor: s.anchor,
                code: s.code,
            }),
        }
    }
}
#[derive(uniffi::Record)]
pub struct Change {
    pub row: StoredRow,
    pub effective_from: Option<String>,
}
#[derive(Default, uniffi::Record)]
pub struct Query {
    pub text: String,
    pub code: Option<String>,
    pub limit: u32,
    pub as_of: Option<String>,
    pub exact: bool,
}
#[derive(Debug, PartialEq, uniffi::Record)]
pub struct Citation {
    pub workspace: String,
    pub id: String,
    pub revision: u64,
    pub anchor: String,
    pub code: String,
    pub quote: String,
    pub start: u64,
    pub end: u64,
    pub keyword_rank: Option<u32>,
    pub semantic_rank: Option<u32>,
}
#[derive(Debug, PartialEq, uniffi::Enum)]
pub enum Answer {
    Supported {
        hits: Vec<Citation>,
    },
    Candidates {
        query_id: u64,
        hits: Vec<Citation>,
    },
    InsufficientEvidence {
        excluded_deleted: Option<u64>,
        excluded_superseded: Option<u64>,
        ambiguous: Option<u64>,
    },
}
fn query_error(e: store::StoreError) -> StoreError {
    match e {
        store::StoreError::Invalid(_) => StoreError::InvalidQuery,
        other => other.into(),
    }
}
fn batch_error((index, e): (Option<usize>, store::StoreError)) -> StoreError {
    match e {
        store::StoreError::Invalid(_) => StoreError::InvalidDocument {
            index: index.map(|i| i as _),
        },
        other => other.into(),
    }
}
fn insufficient() -> Answer {
    Answer::InsufficientEvidence {
        excluded_deleted: None,
        excluded_superseded: None,
        ambiguous: None,
    }
}
fn convert(a: store::Answer) -> Answer {
    let hits = |cs: Vec<store::Citation>| {
        cs.into_iter()
            .map(|c| Citation {
                workspace: c.workspace,
                id: c.document,
                revision: c.revision,
                anchor: c.anchor,
                quote: c.quote,
                start: c.start as _,
                end: c.end as _,
                keyword_rank: c.keyword_rank.map(|x| x as _),
                semantic_rank: c.semantic_rank.map(|x| x as _),
                code: String::new(),
            })
            .collect()
    };
    match a {
        store::Answer::Supported { citations, .. } => Answer::Supported {
            hits: hits(citations),
        },
        store::Answer::Candidates {
            query_id,
            citations,
        } => Answer::Candidates {
            query_id,
            hits: hits(citations),
        },
        store::Answer::InsufficientEvidence {
            excluded_deleted,
            excluded_superseded,
            ambiguous,
        } => Answer::InsufficientEvidence {
            excluded_deleted: Some(excluded_deleted as u64),
            excluded_superseded: Some(excluded_superseded as u64),
            ambiguous: Some(ambiguous as u64),
        },
    }
}
#[derive(uniffi::Object)]
pub struct Workspace(Mutex<Option<store::Workspace>>);
#[derive(uniffi::Record)]
pub struct VectorChunk {
    pub id: String,
    pub revision: u64,
    pub anchor: String,
    pub start: u64,
    pub end: u64,
    pub quote: String,
    pub vector: Vec<f32>,
}
#[uniffi::export]
pub fn open_workspace(
    root: String,
    name: String,
    ukrainian: bool,
    pattern: Pattern,
    model: Option<String>,
    dimension: Option<u32>,
) -> Result<Arc<Workspace>, StoreError> {
    if !valid(&name, 96) {
        return Err(StoreError::InvalidWorkspace);
    }
    let db = store::Workspace::open(OpenOptions {
        root: root.into(),
        workspace: name,
        config: WorkspaceConfig {
            embedding_model: model,
            dimension: dimension.map(|d| d as usize),
            analyzer: if ukrainian {
                Analyzer::Ukrainian
            } else {
                Analyzer::Plain
            },
            code_pattern: Some(pattern.checked()?),
            ..Default::default()
        },
    })?;
    Ok(Arc::new(Workspace(Mutex::new(Some(db)))))
}
impl Workspace {
    fn with<T>(
        &self,
        f: impl FnOnce(&mut store::Workspace) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut guard = self.0.lock().map_err(|_| StoreError::Io)?;
        f(guard.as_mut().ok_or(StoreError::Closed)?)
    }
}
#[uniffi::export]
impl Workspace {
    pub fn missing_vectors(
        &self,
        limit: u32,
        as_of: Option<String>,
    ) -> Result<Vec<VectorChunk>, StoreError> {
        if limit > 100 {
            return Err(StoreError::InvalidRequest);
        }
        self.with(|db| {
            Ok(db
                .missing_vectors_at(limit as _, as_of.as_deref())
                .map_err(query_error)?
                .into_iter()
                .map(|c| VectorChunk {
                    id: c.document,
                    revision: c.revision,
                    anchor: c.anchor,
                    start: c.start as _,
                    end: c.end as _,
                    quote: c.quote,
                    vector: vec![],
                })
                .collect())
        })
    }
    pub fn set_vectors(&self, updates: Vec<VectorChunk>) -> Result<(), StoreError> {
        if updates.len() > 100 {
            return Err(StoreError::InvalidRequest);
        }
        let updates = updates
            .into_iter()
            .map(|u| {
                Ok(store::VectorUpdate {
                    document: u.id,
                    revision: u.revision,
                    anchor: u.anchor,
                    start: u.start.try_into().map_err(|_| StoreError::InvalidRequest)?,
                    end: u.end.try_into().map_err(|_| StoreError::InvalidRequest)?,
                    vector: u.vector,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        self.with(|db| db.set_vectors_indexed(&updates).map_err(batch_error))
    }
    pub fn hybrid(
        &self,
        query: Query,
        vector: Option<Vec<f32>>,
        wait: bool,
    ) -> Result<Answer, StoreError> {
        if !(1..=25).contains(&query.limit)
            || query.text.len() > 1024
            || query.text.contains('\0')
            || query
                .code
                .as_ref()
                .is_some_and(|s| !valid(s, 128) || s.trim() != s)
        {
            return Err(StoreError::InvalidQuery);
        }
        let q = store::Query {
            text: query.text,
            vector,
            codes: query.code.into_iter().collect(),
            limit: query.limit as _,
            as_of: query.as_of,
        };
        loop {
            let result = self.with(|db| {
                db.query_with_wait(&q, false)
                    .map(convert)
                    .map_err(query_error)
            });
            if !wait || q.vector.is_none() || result != Err(StoreError::Busy) {
                return result;
            }
            // Direct UniFFI callers may wait. Expo always requests one attempt.
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    pub fn shutdown(&self) -> Result<(), StoreError> {
        self.0.lock().map_err(|_| StoreError::Io)?.take();
        Ok(())
    }
    pub fn migration_skipped_codes(&self) -> Result<u64, StoreError> {
        self.with(|db| Ok(db.migration_skipped_codes() as _))
    }
    pub fn change_code_pattern(&self, pattern: Pattern) -> Result<u64, StoreError> {
        self.with(|db| Ok(db.change_code_pattern(pattern.checked()?)? as _))
    }
    pub fn read(&self, id: String, as_of: Option<String>) -> Result<Option<StoredRow>, StoreError> {
        if !valid(&id, 96) {
            return Err(StoreError::InvalidDocument { index: None });
        }
        self.with(|db| {
            db.read_row_at(&id, as_of.as_deref())
                .map(|r| r.map(Into::into))
                .map_err(query_error)
        })
    }
    /// Erase history that cannot be eligible on or after the date. Returns revisions deleted.
    pub fn compact(&self, as_of: String) -> Result<u64, StoreError> {
        self.with(|db| Ok(db.compact(&as_of).map_err(query_error)? as _))
    }
    pub fn delete_v1_archive(&self) -> Result<bool, StoreError> {
        self.with(|db| Ok(db.delete_v1_archive()?))
    }
    pub fn apply(&self, changes: Vec<Change>, supersede_scheduled: bool) -> Result<(), StoreError> {
        if changes.len() > 100 {
            return Err(StoreError::InvalidRequest);
        }
        let batch = changes
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                Row::from(c.row)
                    .into_change_at(c.effective_from)
                    .map_err(|_| StoreError::InvalidDocument {
                        index: Some(i as _),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let options = store::ApplyOptions {
            supersede_scheduled,
        };
        self.with(|db| db.apply_indexed(&batch, options).map_err(batch_error))
    }
    pub fn verify(&self, query_id: u64, scores: Vec<f32>) -> Result<Answer, StoreError> {
        self.with(|db| Ok(convert(db.verify(query_id, &scores)?)))
    }
    pub fn query(&self, query: Query) -> Result<Answer, StoreError> {
        let Query {
            text,
            code,
            limit,
            as_of,
            exact,
        } = query;
        if !(1..=25).contains(&limit)
            || text.len() > 1024
            || text.contains('\0')
            || code
                .as_ref()
                .is_some_and(|s| !valid(s, 128) || s.trim() != s)
        {
            return Err(StoreError::InvalidQuery);
        }
        self.with(|db| {
            let date = as_of.as_deref();
            if exact {
                let code = db.requested_code(&text).unwrap_or_default().to_owned();
                let mut answer = convert(
                    db.lookup_code(&store::Query {
                        text,
                        limit: 1,
                        as_of,
                        ..Default::default()
                    })
                    .map_err(query_error)?,
                );
                if let Answer::Supported { hits } = &mut answer {
                    for hit in hits {
                        hit.code.clone_from(&code);
                    }
                }
                return Ok(answer);
            }
            let ids = db
                .keyword_ids_at(&text, code.as_deref(), limit as _, date)
                .map_err(query_error)?;
            if ids.is_empty() {
                return Ok(insufficient());
            }
            let mut hits = Vec::new();
            for id in ids {
                let row = db.read_row_at(&id, date)?.ok_or(StoreError::Corrupt)?;
                let s = row.section.ok_or(StoreError::Corrupt)?;
                hits.push(Citation {
                    workspace: db.name().into(),
                    id,
                    revision: row.revision,
                    anchor: s.anchor,
                    code: s.code,
                    start: 0,
                    end: s.text.len() as _,
                    quote: s.text,
                    keyword_rank: None,
                    semantic_rank: None,
                });
            }
            Ok(Answer::Supported { hits })
        })
    }
}
#[cfg(test)]
mod tests;
