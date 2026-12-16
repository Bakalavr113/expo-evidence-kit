//! One SQLite database per authorized workspace, with gated hybrid evidence.
//!
#![forbid(unsafe_code)]
//! Dates are ISO 8601 calendar dates (`YYYY-MM-DD`) supplied by the host. The
//! store never reads the system clock, so results stay deterministic.
mod compact;
mod database;
pub mod legacy;
mod pattern;
mod query;
mod tiles;
mod vectors;
mod write;
use std::{fmt, path::PathBuf};
pub use vectors::VectorUpdate;

/// Structured identifier format for exact lookups, set per workspace (R14).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodePattern {
    /// Literal, case-sensitive prefix such as `INV-`.
    pub prefix: String,
    pub body: CodeBody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeBody {
    /// One or more ASCII digits.
    Digits,
    /// One or more ASCII letters or digits.
    #[serde(alias = "alnum")]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApplyOptions {
    /// Let a change cancel lower revisions that are scheduled for a later date.
    pub supersede_scheduled: bool,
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
        /// Active documents sharing the requested code, when there is more than one.
        ambiguous: usize,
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
    /// The change would hide a revision that has not taken effect yet. Nothing was
    /// committed. Date the change, or set [`ApplyOptions::supersede_scheduled`].
    ScheduledConflict {
        index: usize,
    },
    /// The date precedes the last compaction, so the answer could be incomplete.
    HistoryCompacted,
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
    name: String,
    config: WorkspaceConfig,
    skipped_codes: usize,
    compacted_through: Option<String>,
    archive: PathBuf,
    // Fields drop in order. The read-only connection cannot remove the write-ahead
    // log, so the writer must close after it, and the lock after both.
    index: tiles::Index,
    generation: u64,
    sequence: std::cell::Cell<u32>,
    scope: std::cell::RefCell<Option<query::Scope>>,
    reader: rusqlite::Connection,
    writer: rusqlite::Connection,
    _lock: std::fs::File,
}

impl Workspace {
    // Split the 53 bits of a JS-safe integer between generation and sequence.
    fn next_generation() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Call after every commit. Old query IDs and the cached scope no longer apply.
    fn invalidate_queries(&mut self) {
        self.generation = Self::next_generation();
        self.sequence.set(0);
        self.scope.take();
    }

    /// Apply the configured gate to reranker scores for the candidates of `query_id`.
    pub fn verify(&self, query_id: u64, _scores: &[f32]) -> Result<Answer, StoreError> {
        let sequence = query_id & ((1 << 21) - 1);
        if query_id >> 21 != self.generation
            || sequence == 0
            || sequence > u64::from(self.sequence.get())
        {
            return Err(StoreError::Closed);
        }
        Err(StoreError::Unimplemented)
    }
}
