//! Typed one-section mobile API. Only the native module supplies the storage root.
use evidence_core::{
    evidence::{Candidate, Outcome, Snapshot},
    store::{DocumentId, WorkspaceId},
};
use evidence_store::{
    self as store, Analyzer, CodeBody, CodePattern, OpenOptions, WorkspaceConfig,
    legacy::{LegacySection, Row},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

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
    pub score: Option<f64>,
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
    },
}
fn query_error(e: store::StoreError) -> StoreError {
    match e {
        store::StoreError::Invalid(_) => StoreError::InvalidQuery,
        other => other.into(),
    }
}
fn insufficient() -> Answer {
    Answer::InsufficientEvidence {
        excluded_deleted: None,
        excluded_superseded: None,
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
                score: None,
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
        } => Answer::InsufficientEvidence {
            excluded_deleted: Some(excluded_deleted as u64),
            excluded_superseded: Some(excluded_superseded as u64),
        },
    }
}
#[derive(uniffi::Object)]
pub struct Workspace(Mutex<Option<store::Workspace>>);
#[uniffi::export]
pub fn open_workspace(
    root: String,
    name: String,
    ukrainian: bool,
    pattern: Pattern,
) -> Result<Arc<Workspace>, StoreError> {
    if !valid(&name, 96) {
        return Err(StoreError::InvalidWorkspace);
    }
    let db = store::Workspace::open(OpenOptions {
        root: root.into(),
        workspace: name,
        config: WorkspaceConfig {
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
    pub fn apply(&self, changes: Vec<Change>) -> Result<(), StoreError> {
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
        self.with(|db| {
            db.apply_indexed(&batch).map_err(|(i, e)| match e {
                store::StoreError::Invalid(_) => StoreError::InvalidDocument {
                    index: i.map(|v| v as _),
                },
                other => other.into(),
            })
        })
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
            let ids = if exact {
                match db
                    .query(&store::Query {
                        text,
                        limit: 1,
                        as_of: as_of.clone(),
                        ..Default::default()
                    })
                    .map_err(query_error)?
                {
                    store::Answer::Supported { citations, .. } => {
                        citations.into_iter().map(|c| c.document).collect()
                    }
                    other => return Ok(convert(other)),
                }
            } else {
                db.keyword_ids_at(&text, code.as_deref(), limit as _, date)
                    .map_err(query_error)?
            };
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
                    score: None,
                    keyword_rank: None,
                    semantic_rank: None,
                });
            }
            Ok(Answer::Supported { hits })
        })
    }
}
#[derive(uniffi::Record)]
pub struct Score {
    pub workspace: String,
    pub id: String,
    pub revision: u64,
    pub score: f64,
}
#[uniffi::export]
pub fn rank_evidence(
    workspace: String,
    rows: Vec<StoredRow>,
    keyword: Vec<Score>,
    semantic: Option<Vec<Score>>,
    limit: u32,
) -> Result<Answer, StoreError> {
    let active = rows.into_iter().map(Row::from).collect::<Vec<_>>();
    let active = &active;
    let keyword = &keyword;
    let semantic = semantic.as_deref();
    let limit = limit as usize;
    if !valid(&workspace, 96)
        || !(1..=25).contains(&limit)
        || active.len() > 64
        || keyword.len() > 128
        || semantic.is_some_and(|s| s.len() > 128)
    {
        return Err(StoreError::InvalidRequest);
    }
    let mut snapshot =
        Snapshot::new(WorkspaceId(workspace), 1).map_err(|_| StoreError::InvalidRequest)?;
    let mut codes = BTreeMap::new();
    for row in active {
        if !row.valid() {
            return Err(StoreError::InvalidDocument { index: None });
        }
        let section = row
            .section
            .as_ref()
            .ok_or(StoreError::InvalidDocument { index: None })?;
        snapshot
            .add_section(
                DocumentId(row.id.clone()),
                row.revision,
                &section.anchor,
                &section.text,
                &section.code,
            )
            .map_err(|_| StoreError::InvalidDocument { index: None })?;
        codes.insert(row.id.as_str(), section.code.as_str());
    }
    fn candidates(scores: &[Score]) -> Vec<Candidate<'_>> {
        scores
            .iter()
            .map(|s| Candidate {
                workspace: &s.workspace,
                document: &s.id,
                revision: s.revision,
                chunk: 0,
                score: s.score,
            })
            .collect()
    }
    let keyword = candidates(keyword);
    let result = match semantic {
        Some(scores) => snapshot.fuse(&keyword, &candidates(scores), &[], limit),
        None => snapshot.rank(&keyword, limit),
    }
    .map_err(|_| StoreError::InvalidRequest)?;
    let Outcome::Supported(hits) = result else {
        return Ok(insufficient());
    };
    let hits = hits
        .into_iter()
        .map(|h| Citation {
            workspace: h.source.workspace.into(),
            id: h.source.document.into(),
            revision: h.source.revision,
            anchor: h.anchor.into(),
            quote: h.quote.into(),
            code: codes[h.source.document].into(),
            start: h.range.start as _,
            end: h.range.end as _,
            score: Some(h.source.score),
            keyword_rank: h.fusion.and_then(|t| t.keyword_rank).map(|v| v as _),
            semantic_rank: h.fusion.and_then(|t| t.semantic_rank).map(|v| v as _),
        })
        .collect();
    Ok(Answer::Supported { hits })
}

#[cfg(test)]
mod tests;
