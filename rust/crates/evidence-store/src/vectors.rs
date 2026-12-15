use crate::{ChunkRef, StoreError, Workspace};
use rusqlite::{TransactionBehavior, params};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct VectorUpdate {
    pub document: String,
    pub revision: u64,
    pub anchor: String,
    pub start: usize,
    pub end: usize,
    pub vector: Vec<f32>,
}

impl Workspace {
    /// Backfill only currently eligible undated chunks, in stable source order.
    pub fn missing_vectors(&self, limit: usize) -> Result<Vec<ChunkRef>, StoreError> {
        let mut stmt = self.reader.prepare_cached(
            "SELECT document,revision,anchor,start,end,quote FROM chunks c
             WHERE vector IS NULL AND revision=(
                 SELECT max(revision) FROM revisions WHERE document=c.document AND effective_from IS NULL)
             ORDER BY document,revision,ordinal LIMIT ?",
        )?;
        let rows = stmt.query_map([i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
            Ok(ChunkRef {
                document: row.get(0)?,
                revision: row.get(1)?,
                anchor: row.get(2)?,
                start: row.get(3)?,
                end: row.get(4)?,
                quote: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Resolve every address before writing. Equal normalized bytes are a retry.
    pub fn set_vectors(&mut self, updates: &[VectorUpdate]) -> Result<(), StoreError> {
        let mut pending = BTreeMap::new();
        let mut lookup = self.reader.prepare_cached(
            "SELECT rowid,vector FROM chunks
             WHERE document=? AND revision=? AND anchor=? AND start=? AND end=?
             ORDER BY ordinal LIMIT 2",
        )?;
        for (index, u) in updates.iter().enumerate() {
            let invalid = || StoreError::Invalid(format!("unknown or ambiguous chunk at {index}"));
            if u.revision > i64::MAX as u64 || u.start >= u.end || u.end > i64::MAX as usize {
                return Err(invalid());
            }
            let bytes: Vec<u8> = self
                .config
                .validate_vector(&u.vector)?
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect();
            let mut rows =
                lookup.query(params![u.document, u.revision, u.anchor, u.start, u.end])?;
            let row = rows.next()?.ok_or_else(invalid)?;
            let id: i64 = row.get(0)?;
            let existing: Option<Vec<u8>> = row.get(1)?;
            if rows.next()?.is_some() {
                return Err(invalid());
            }
            if let Some(old) = existing.as_ref().or_else(|| pending.get(&id)) {
                if old != &bytes {
                    return Err(StoreError::Conflict { index });
                }
            } else {
                pending.insert(id, bytes);
            }
        }
        let tx = self
            .writer
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (id, bytes) in pending {
            if tx
                .prepare_cached("UPDATE chunks SET vector=? WHERE rowid=? AND vector IS NULL")?
                .execute(params![bytes, id])?
                != 1
            {
                return Err(StoreError::Busy);
            }
        }
        tx.commit()?;
        Ok(())
    }
}
