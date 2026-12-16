//! Retrieval over one authorized workspace's active revisions.
mod fusion;
use crate::{
    store::{DocumentId, WorkspaceId},
    vector::{UnitVector, VectorError},
};
pub use fusion::{FusionTrace, reciprocal_rank_fusion};
use std::{collections::BTreeMap, fmt, ops::Range};

/// Offsets are half-open UTF-8 byte positions in the original anchored section.
pub struct Chunk<'a> {
    pub id: u32,
    pub anchor: &'a str,
    pub range: Range<usize>,
    pub values: &'a [f32],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate<'a> {
    pub workspace: &'a str,
    pub document: &'a str,
    pub revision: u64,
    pub chunk: u32,
    pub score: f64,
}

#[derive(Debug, PartialEq)]
pub struct Citation<'a> {
    pub source: Candidate<'a>,
    pub anchor: &'a str,
    pub range: Range<usize>,
    pub fusion: Option<FusionTrace>,
    pub quote: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Outcome<'a> {
    InsufficientEvidence,
    Supported(Vec<Citation<'a>>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum EvidenceError {
    Vector(VectorError),
    DuplicateDocument,
    DuplicateChunk(u32),
    InvalidSource(u32),
    InvalidScore,
    InvalidCode,
    ZeroLimit,
}
impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vector(e) => e.fmt(f),
            Self::DuplicateDocument => f.write_str("snapshot already contains this document"),
            Self::DuplicateChunk(id) => write!(f, "duplicate chunk {id}"),
            Self::InvalidSource(id) => write!(f, "invalid anchor or byte range for chunk {id}"),
            Self::InvalidCode => {
                f.write_str("expected a nonempty canonical code without surrounding whitespace")
            }
            Self::InvalidScore => f.write_str("score must be finite"),
            Self::ZeroLimit => f.write_str("limit must be positive"),
        }
    }
}
impl std::error::Error for EvidenceError {}
impl From<VectorError> for EvidenceError {
    fn from(e: VectorError) -> Self {
        Self::Vector(e)
    }
}

struct Passage<'a> {
    anchor: &'a str,
    range: Range<usize>,
    quote: &'a str,
    values: Option<UnitVector>,
}
struct Document<'a> {
    codes: Vec<&'a str>,
    revision: u64,
    chunks: BTreeMap<u32, Passage<'a>>,
}

/// Build from the host's active documents only. Omit deleted and pending sources.
pub struct Snapshot<'a> {
    workspace: WorkspaceId,
    dimension: usize,
    documents: BTreeMap<String, Document<'a>>,
}

impl<'a> Snapshot<'a> {
    pub fn new(workspace: WorkspaceId, dimension: usize) -> Result<Self, EvidenceError> {
        if dimension == 0 {
            return Err(VectorError::Empty.into());
        }
        Ok(Self {
            workspace,
            dimension,
            documents: BTreeMap::new(),
        })
    }

    /// Borrow original text and copy only normalized vectors. Validate before insertion.
    pub fn add_document(
        &mut self,
        id: DocumentId,
        revision: u64,
        sections: BTreeMap<&'a str, &'a str>,
        chunks: &[Chunk<'_>],
    ) -> Result<(), EvidenceError> {
        self.add_document_with_codes(id, revision, sections, chunks, &[])
    }

    /// Codes are supplied by the host in canonical form. Equality is byte-exact.
    pub fn add_document_with_codes(
        &mut self,
        id: DocumentId,
        revision: u64,
        sections: BTreeMap<&'a str, &'a str>,
        chunks: &[Chunk<'_>],
        codes: &[&'a str],
    ) -> Result<(), EvidenceError> {
        fusion::validate_codes(codes)?;
        if self.documents.contains_key(&id.0) {
            return Err(EvidenceError::DuplicateDocument);
        }
        let mut indexed = BTreeMap::new();
        for c in chunks {
            let Some((&anchor, text)) = sections.get_key_value(c.anchor) else {
                return Err(EvidenceError::InvalidSource(c.id));
            };
            let quote = text
                .get(c.range.clone())
                .filter(|s| !s.trim().is_empty() && !anchor.trim().is_empty())
                .ok_or(EvidenceError::InvalidSource(c.id))?;
            let passage = Passage {
                anchor,
                quote,
                range: c.range.clone(),
                values: Some(UnitVector::new(c.values, self.dimension)?),
            };
            if indexed.insert(c.id, passage).is_some() {
                return Err(EvidenceError::DuplicateChunk(c.id));
            }
        }
        self.documents.insert(
            id.0,
            Document {
                codes: codes.to_vec(),
                revision,
                chunks: indexed,
            },
        );
        Ok(())
    }

    /// A whole active section for external ranking. No embedding is fabricated.
    /// This document participates in rank/fuse, but is skipped by vector scans.
    pub fn add_section(
        &mut self,
        id: DocumentId,
        revision: u64,
        anchor: &'a str,
        text: &'a str,
        code: &'a str,
    ) -> Result<(), EvidenceError> {
        if anchor.trim().is_empty() || text.trim().is_empty() {
            return Err(EvidenceError::InvalidSource(0));
        }
        if self.documents.contains_key(&id.0) {
            return Err(EvidenceError::DuplicateDocument);
        }
        let codes = if code.is_empty() { vec![] } else { vec![code] };
        fusion::validate_codes(&codes)?;
        let passage = Passage {
            anchor,
            range: 0..text.len(),
            quote: text,
            values: None,
        };
        self.documents.insert(
            id.0,
            Document {
                codes,
                revision,
                chunks: BTreeMap::from([(0, passage)]),
            },
        );
        Ok(())
    }

    /// Resolve external scores against this snapshot. Unknown or inactive keys are skipped.
    pub fn rank(
        &self,
        candidates: &[Candidate<'_>],
        limit: usize,
    ) -> Result<Outcome<'_>, EvidenceError> {
        if limit == 0 {
            return Err(EvidenceError::ZeroLimit);
        }
        Ok(select(self.resolve(candidates, &[])?, limit))
    }

    fn resolve(
        &self,
        candidates: &[Candidate<'_>],
        codes: &[&str],
    ) -> Result<Vec<Scored<'_>>, EvidenceError> {
        let mut hits = Vec::new();
        for c in candidates {
            if c.workspace != self.workspace.0 {
                continue;
            }
            let Some((id, doc)) = self.documents.get_key_value(c.document) else {
                continue;
            };
            if doc.revision != c.revision || !doc.matches(codes) {
                continue;
            }
            let Some(p) = doc.chunks.get(&c.chunk) else {
                continue;
            };
            if !c.score.is_finite() {
                return Err(EvidenceError::InvalidScore);
            }
            hits.push(Scored {
                fusion: None,
                source: Candidate {
                    workspace: &self.workspace.0,
                    document: id,
                    revision: doc.revision,
                    chunk: c.chunk,
                    // total_cmp distinguishes signed zeros. Treat both as ties.
                    score: if c.score == 0.0 { 0.0 } else { c.score },
                },
                passage: p,
            });
        }
        Ok(hits)
    }

    /// Score every active chunk so overlapping passages cannot crowd out later hits.
    pub fn search(&self, query: &[f32], limit: usize) -> Result<Outcome<'_>, EvidenceError> {
        if limit == 0 {
            return Err(EvidenceError::ZeroLimit);
        }
        Ok(select(self.scan(query, &[])?, limit))
    }

    fn scan(&self, query: &[f32], codes: &[&str]) -> Result<Vec<Scored<'_>>, EvidenceError> {
        let q = UnitVector::new(query, self.dimension)?;
        let mut hits = Vec::new();
        let rows = self
            .documents
            .iter()
            .filter(|(_, doc)| doc.matches(codes))
            .flat_map(|(id, doc)| {
                doc.chunks.iter().filter_map(move |(&chunk, p)| {
                    Some((p.values.as_ref()?, (id.as_str(), doc.revision, chunk, p)))
                })
            });
        q.scan(rows, |(document, revision, chunk, passage), score| {
            hits.push(Scored {
                fusion: None,
                source: Candidate {
                    workspace: &self.workspace.0,
                    document,
                    revision,
                    chunk,
                    score,
                },
                passage,
            });
        })?;
        Ok(hits)
    }
}

struct Scored<'a> {
    fusion: Option<FusionTrace>,
    source: Candidate<'a>,
    passage: &'a Passage<'a>,
}

fn rank_order(a: &Scored<'_>, b: &Scored<'_>) -> std::cmp::Ordering {
    b.source
        .score
        .total_cmp(&a.source.score)
        .then_with(|| a.source.document.cmp(b.source.document))
        .then_with(|| a.source.chunk.cmp(&b.source.chunk))
}

fn select(mut hits: Vec<Scored<'_>>, limit: usize) -> Outcome<'_> {
    // Partition off a small prefix, allowing room for overlapping passages.
    // If too many are suppressed, sort the remaining candidates on demand.
    let prefix = limit.saturating_mul(2).min(hits.len());
    if prefix < hits.len() {
        hits.select_nth_unstable_by(prefix, rank_order);
    }
    let (front, rest) = hits.split_at_mut(prefix);
    let ordered = [front, rest].into_iter().flat_map(|group| {
        group.sort_unstable_by(rank_order);
        group.iter()
    });
    let mut best: Vec<Citation<'_>> = Vec::new();
    for &Scored {
        source,
        passage,
        fusion,
    } in ordered
    {
        if best.iter().any(|old| {
            old.source.document == source.document
                && old.anchor == passage.anchor
                && old.range.start < passage.range.end
                && passage.range.start < old.range.end
        }) {
            continue;
        }
        best.push(Citation {
            fusion,
            source,
            anchor: passage.anchor,
            quote: passage.quote,
            range: passage.range.clone(),
        });
        if best.len() == limit {
            break;
        }
    }
    if best.is_empty() {
        Outcome::InsufficientEvidence
    } else {
        Outcome::Supported(best)
    }
}
