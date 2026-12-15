//! One SQLite database per authorized workspace, with gated hybrid evidence.
//!
//! This crate is an interface skeleton for test-first implementation of R12 and
//! R17. See docs/DESIGN-R12-R17.md and docs/CODEX-TASKS.md. Every operation
//! returns [`StoreError::Unimplemented`] until its task lands. The tests under
//! `tests/` describe the required behaviour and are `#[ignore]`d until then.
//!
//! Dates are ISO 8601 calendar dates (`YYYY-MM-DD`) supplied by the host. The
//! store never reads the system clock, so results stay deterministic.
use std::{fmt, path::PathBuf};

/// Structured identifier format for exact lookups, set per workspace (R14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodePattern {
    /// Literal, case-sensitive prefix such as `INV-`.
    pub prefix: String,
    pub body: CodeBody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeBody {
    /// One or more ASCII digits.
    Digits,
    /// One or more ASCII letters or digits.
    Alphanumeric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateKind {
    /// Top reranker score must reach the threshold.
    Score,
    /// Top score minus second score must reach the threshold.
    Margin,
}

/// Answerability gate (decision 021). Model IDs are recorded with the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct GateConfig {
    pub reranker: String,
    pub kind: GateKind,
    pub threshold: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Analyzer {
    #[default]
    Plain,
    /// Adds the narrow Ukrainian day-form folding from `evidence_core::lexical`.
    Ukrainian,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkspaceConfig {
    pub embedding_model: Option<String>,
    pub dimension: Option<usize>,
    pub code_pattern: Option<CodePattern>,
    pub gate: Option<GateConfig>,
    pub analyzer: Analyzer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenOptions {
    /// Storage root owned by the native wrapper.
    pub root: PathBuf,
    pub workspace: String,
    pub config: WorkspaceConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub anchor: String,
    pub text: String,
}

/// A chunk is a UTF-8 byte range of one section, with an optional embedding.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkInput {
    pub anchor: String,
    pub start: usize,
    pub end: usize,
    pub vector: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Upsert {
        id: String,
        revision: u64,
        /// The revision becomes eligible on this date. `None` means immediately.
        effective_from: Option<String>,
        /// Stable content hash supplied by the host. Equal revision and hash is a no-op.
        hash: String,
        sections: Vec<Section>,
        chunks: Vec<ChunkInput>,
        /// Byte-exact structured identifiers. Each must match the workspace pattern.
        codes: Vec<String>,
    },
    Remove {
        id: String,
        revision: u64,
        effective_from: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    pub text: String,
    pub vector: Option<Vec<f32>>,
    /// Every listed code is mandatory and filters documents before ranking.
    pub codes: Vec<String>,
    pub limit: usize,
    /// Evaluate eligibility on this date. With `None`, a revision that has an
    /// `effective_from` date is never eligible, so a future rule cannot leak in.
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Citation {
    pub workspace: String,
    pub document: String,
    pub revision: u64,
    pub anchor: String,
    pub start: usize,
    pub end: usize,
    pub quote: String,
    pub keyword_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Exactly one eligible document carries the single code found in the query.
    ExactCode,
    /// The answerability gate accepted the top candidate.
    Verified,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Supported {
        reason: Reason,
        citations: Vec<Citation>,
    },
    /// Related text exists but is not verified. The UI must not present it as an answer.
    /// Pass `query_id` and reranker scores, in citation order, to [`Workspace::verify`].
    Candidates {
        query_id: u64,
        citations: Vec<Citation>,
    },
    /// Counts only; never the content of excluded revisions.
    InsufficientEvidence {
        excluded_deleted: usize,
        excluded_superseded: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Invalid(String),
    /// A change in a batch is older than the stored revision. Nothing was committed.
    Stale {
        index: usize,
    },
    /// Same revision, different hash. Nothing was committed.
    Conflict {
        index: usize,
    },
    Busy,
    /// The handle, or a query ID, belongs to a closed or switched workspace.
    Closed,
    Corrupt,
    Io,
    /// Stored models, dimension or code pattern differ from the requested configuration.
    ConfigMismatch,
    Unimplemented,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for StoreError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkRef {
    pub document: String,
    pub revision: u64,
    pub anchor: String,
    pub start: usize,
    pub end: usize,
    pub quote: String,
}

/// An open workspace. Dropping it releases the file lock.
#[derive(Debug)]
pub struct Workspace {
    _private: (),
}

impl Workspace {
    /// Open or create the workspace database, migrating `evidence-v1` JSON once.
    pub fn open(_options: OpenOptions) -> Result<Self, StoreError> {
        Err(StoreError::Unimplemented)
    }

    /// Apply up to 100 changes in one transaction. Any error rolls back the batch.
    pub fn apply(&mut self, _changes: &[Change]) -> Result<(), StoreError> {
        Err(StoreError::Unimplemented)
    }

    pub fn query(&self, _query: &Query) -> Result<Answer, StoreError> {
        Err(StoreError::Unimplemented)
    }

    /// Apply the configured gate to reranker scores for the candidates of `query_id`.
    pub fn verify(&self, _query_id: u64, _scores: &[f32]) -> Result<Answer, StoreError> {
        Err(StoreError::Unimplemented)
    }

    /// Eligible chunks that still need an embedding, for example after migration.
    pub fn missing_vectors(&self, _limit: usize) -> Result<Vec<ChunkRef>, StoreError> {
        Err(StoreError::Unimplemented)
    }
}
