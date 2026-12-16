use crate::{ChunkRef, StoreError, Workspace};
use rusqlite::{TransactionBehavior, params};
use std::collections::BTreeMap;

const MISSING_VECTORS: &str = "SELECT document,revision,anchor,start,end,quote FROM chunks c
             WHERE vector IS NULL AND revision=(
                 SELECT max(revision) FROM revisions WHERE document=c.document AND (effective_from IS NULL OR effective_from<=?2))
             ORDER BY document,revision,ordinal LIMIT ?1";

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
    /// Backfill only currently eligible chunks, in stable source order.
    pub fn missing_vectors(&self, limit: usize) -> Result<Vec<ChunkRef>, StoreError> {
        self.missing_vectors_at(limit, None)
    }
    pub fn missing_vectors_at(
        &self,
        limit: usize,
        date: Option<&str>,
    ) -> Result<Vec<ChunkRef>, StoreError> {
        self.check_date(date)?;
        let mut stmt = self.reader.prepare_cached(MISSING_VECTORS)?;
        let rows = stmt.query_map(
            params![i64::try_from(limit).unwrap_or(i64::MAX), date],
            |row| {
                Ok(ChunkRef {
                    document: row.get(0)?,
                    revision: row.get(1)?,
                    anchor: row.get(2)?,
                    start: row.get(3)?,
                    end: row.get(4)?,
                    quote: row.get(5)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Resolve every address before writing. Equal normalized bytes are a retry.
    pub fn set_vectors(&mut self, updates: &[VectorUpdate]) -> Result<(), StoreError> {
        self.set_vectors_indexed(updates).map_err(|(_, e)| e)
    }
    /// Preserve the input position for adapters, as `apply_indexed` does.
    pub fn set_vectors_indexed(
        &mut self,
        updates: &[VectorUpdate],
    ) -> Result<(), (Option<usize>, StoreError)> {
        let pending = self.resolve_vectors(updates)?;
        self.write_vectors(pending).map_err(|e| (None, e))
    }

    fn resolve_vectors(
        &self,
        updates: &[VectorUpdate],
    ) -> Result<BTreeMap<i64, Vec<u8>>, (Option<usize>, StoreError)> {
        let mut pending = BTreeMap::new();
        let mut lookup = self
            .reader
            .prepare_cached(
                "SELECT rowid,vector FROM chunks
             WHERE document=? AND revision=? AND anchor=? AND start=? AND end=?
             ORDER BY ordinal LIMIT 2",
            )
            .map_err(|e| (None, e.into()))?;
        for (index, u) in updates.iter().enumerate() {
            let mut resolve = || {
                let invalid =
                    || StoreError::Invalid(format!("unknown or ambiguous chunk at {index}"));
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
                Ok(())
            };
            resolve().map_err(|e| (Some(index), e))?;
        }
        Ok(pending)
    }

    fn write_vectors(&mut self, pending: BTreeMap<i64, Vec<u8>>) -> Result<(), StoreError> {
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
        self.index.commit(tx, self.config.dimension)?;
        self.invalidate_queries();
        Ok(())
    }
}

#[test]
fn missing_vectors_use_the_partial_index() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    let plan: Vec<String> = db
        .prepare(&format!("EXPLAIN QUERY PLAN {MISSING_VECTORS}"))
        .unwrap()
        .query_map(params![1, "2027-01-01"], |r| r.get(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(
        plan[0].contains("chunks_without_vector") && !plan.join(" ").contains("TEMP B-TREE"),
        "{plan:?}"
    );
}
