use crate::{StoreError, Workspace, write::valid_date};
use rusqlite::{Transaction, TransactionBehavior};

/// Delete text that no date can reach. An undated revision is always eligible, so it
/// hides every lower one. A dated revision hides lower ones that start no earlier.
/// Revision numbers, hashes and codes stay for conflict checks and refusal counts.
pub(crate) const PRUNE_ALL: &str = "DELETE FROM chunks WHERE EXISTS(
    SELECT 1 FROM revisions own JOIN revisions newer USING(document)
    WHERE own.document=chunks.document AND own.revision=chunks.revision
    AND newer.revision>own.revision
    AND (newer.effective_from IS NULL OR own.effective_from>=newer.effective_from))";

pub(crate) fn truncate_log(db: &rusqlite::Connection) -> Result<(), StoreError> {
    let busy: bool = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    if busy { Err(StoreError::Busy) } else { Ok(()) }
}

fn remember(tx: &Transaction<'_>, date: &str) -> rusqlite::Result<usize> {
    tx.execute(
        "INSERT INTO meta VALUES ('compacted_through',?)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [date],
    )
}

impl Workspace {
    /// Reject dates whose history may already be gone.
    pub(crate) fn check_date(&self, date: Option<&str>) -> Result<(), StoreError> {
        match date {
            Some(d) if !valid_date(d) => Err(StoreError::Invalid("as_of".into())),
            Some(d) if self.compacted_through.as_deref().is_some_and(|c| d < c) => {
                Err(StoreError::HistoryCompacted)
            }
            _ => Ok(()),
        }
    }

    /// Permanently delete every revision that cannot be eligible on or after `as_of`,
    /// with its text, vectors, codes and index entries. Returns the number deleted.
    /// The revision in force stays, including a deletion marker. Later queries for
    /// earlier dates fail with [`StoreError::HistoryCompacted`].
    pub fn compact(&mut self, as_of: &str) -> Result<usize, StoreError> {
        self.check_date(Some(as_of))?;
        let tx = self
            .writer
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = tx.execute(
            "DELETE FROM revisions WHERE revision<(
                SELECT max(r.revision) FROM revisions r WHERE r.document=revisions.document
                AND (r.effective_from IS NULL OR r.effective_from<=?))",
            [as_of],
        )?;
        remember(&tx, as_of)?;
        self.index.commit(tx, self.config.dimension)?;
        self.invalidate_queries();
        self.compacted_through = Some(as_of.into());
        // Committed pages can still hold the old text until the log is emptied.
        // A pinned reader can delay physical WAL cleanup. Retrying the write
        // would misreport the already committed number of deleted revisions.
        let _ = self.index.checkpoint(&self.writer);
        Ok(removed)
    }

    /// Delete the original files kept after a v1 import. Returns whether any existed.
    pub fn delete_v1_archive(&self) -> Result<bool, StoreError> {
        match std::fs::remove_dir_all(&self.archive) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(StoreError::Io),
        }
    }
}
