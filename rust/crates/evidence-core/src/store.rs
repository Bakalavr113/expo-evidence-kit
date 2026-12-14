//! Exact retrieval for one host-selected workspace and embedding model.
use crate::vector::{VectorError, dot_product, normalize};
use std::{collections::BTreeMap, fmt};

#[derive(Debug, PartialEq, Eq)]
pub struct WorkspaceId(pub String);
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DocumentId(pub String);

#[derive(Debug, PartialEq, Eq)]
pub enum StoreError {
    Vector(VectorError),
    ZeroLimit,
    Stale,
    Conflict,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vector(e) => e.fmt(f),
            Self::ZeroLimit => f.write_str("search limit must be positive"),
            Self::Stale => f.write_str("revision is older than the latest write"),
            Self::Conflict => f.write_str("revision already has a different payload"),
        }
    }
}
impl std::error::Error for StoreError {}
impl From<VectorError> for StoreError {
    fn from(error: VectorError) -> Self {
        Self::Vector(error)
    }
}

struct Embedding {
    hash: String,
    values: Vec<f32>,
}
struct Record {
    revision: u64,
    // None retains the high-water mark after deletion.
    active: Option<Embedding>,
}

#[derive(Debug, PartialEq)]
pub struct Hit<'a> {
    pub workspace: &'a WorkspaceId,
    pub document: &'a DocumentId,
    pub revision: u64,
    pub score: f64,
}

pub struct VectorStore {
    workspace: WorkspaceId,
    dimension: usize,
    records: BTreeMap<DocumentId, Record>,
}

impl VectorStore {
    pub fn new(workspace: WorkspaceId, dimension: usize) -> Result<Self, StoreError> {
        if dimension == 0 {
            return Err(VectorError::Empty.into());
        }
        Ok(Self {
            workspace,
            dimension,
            records: BTreeMap::new(),
        })
    }

    fn prepare(&self, values: &[f32]) -> Result<Vec<f32>, StoreError> {
        if values.len() != self.dimension {
            return Err(VectorError::DimensionMismatch {
                left: self.dimension,
                right: values.len(),
            }
            .into());
        }
        Ok(normalize(values)?)
    }

    fn should_write(
        &self,
        id: &DocumentId,
        revision: u64,
        hash: Option<&str>,
    ) -> Result<bool, StoreError> {
        let Some(old) = self.records.get(id) else {
            return Ok(true);
        };
        if revision < old.revision {
            return Err(StoreError::Stale);
        }
        if revision == old.revision {
            if old.active.as_ref().map(|e| e.hash.as_str()) != hash {
                return Err(StoreError::Conflict);
            }
            return Ok(false);
        }
        Ok(true)
    }

    /// The caller supplies a stable content hash. Matching retries are ignored.
    pub fn upsert(
        &mut self,
        id: DocumentId,
        revision: u64,
        hash: &str,
        values: &[f32],
    ) -> Result<(), StoreError> {
        if self.should_write(&id, revision, Some(hash))? {
            let values = self.prepare(values)?;
            self.records.insert(
                id,
                Record {
                    revision,
                    active: Some(Embedding {
                        hash: hash.into(),
                        values,
                    }),
                },
            );
        }
        Ok(())
    }

    /// Remember deletions even if the original import has yet to arrive.
    pub fn remove(&mut self, id: DocumentId, revision: u64) -> Result<(), StoreError> {
        if self.should_write(&id, revision, None)? {
            self.records.insert(
                id,
                Record {
                    revision,
                    active: None,
                },
            );
        }
        Ok(())
    }

    /// Best score first, then ascending document ID. Intended for small limits.
    pub fn search(&self, query: &[f32], limit: usize) -> Result<Vec<Hit<'_>>, StoreError> {
        if limit == 0 {
            return Err(StoreError::ZeroLimit);
        }
        let query = self.prepare(query)?;
        let mut best: Vec<Hit<'_>> = Vec::new();
        for (document, record) in &self.records {
            let Some(active) = &record.active else {
                continue;
            };
            let score = dot_product(&active.values, &query)?.clamp(-1., 1.);
            // BTreeMap visits IDs in order, so earlier equal scores win.
            let pos = best.partition_point(|hit| hit.score >= score);
            if pos < limit {
                if best.len() == limit {
                    best.pop();
                }
                best.insert(
                    pos,
                    Hit {
                        workspace: &self.workspace,
                        document,
                        revision: record.revision,
                        score,
                    },
                );
            }
        }
        Ok(best)
    }
}
