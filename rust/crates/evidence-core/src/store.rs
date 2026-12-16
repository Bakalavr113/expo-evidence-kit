//! Exact retrieval for one host-selected workspace and embedding model.
use crate::vector::{UnitVector, VectorError};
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
    slot: usize,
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
    // Eight rows per tile, interleaved by component for contiguous SIMD loads.
    tiles: Vec<[f32; 8]>,
    slots: Vec<DocumentId>,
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
            tiles: Vec::new(),
            slots: Vec::new(),
        })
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
            let values = UnitVector::new(values, self.dimension)?;
            let slot = if let Some(old) = self.records.get(&id).and_then(|r| r.active.as_ref()) {
                old.slot
            } else {
                let slot = self.slots.len();
                if slot.is_multiple_of(8) {
                    self.tiles
                        .resize(self.tiles.len() + self.dimension, [0.; 8]);
                }
                self.slots.push(DocumentId(id.0.clone()));
                slot
            };
            let base = slot / 8 * self.dimension;
            for (lane, x) in self.tiles[base..base + self.dimension]
                .iter_mut()
                .zip(values.components())
            {
                lane[slot % 8] = *x;
            }
            self.records.insert(
                id,
                Record {
                    revision,
                    active: Some(Embedding {
                        hash: hash.into(),
                        slot,
                    }),
                },
            );
        }
        Ok(())
    }

    /// Remember deletions even if the original import has yet to arrive.
    pub fn remove(&mut self, id: DocumentId, revision: u64) -> Result<(), StoreError> {
        if self.should_write(&id, revision, None)? {
            if let Some(active) = self.records.get(&id).and_then(|r| r.active.as_ref()) {
                // Move the final lane into the hole, retaining only the revision tombstone.
                let slot = active.slot;
                self.slots.swap_remove(slot);
                let last = self.slots.len();
                if slot != last {
                    let moved = self
                        .records
                        .get_mut(&self.slots[slot])
                        .and_then(|r| r.active.as_mut())
                        .expect("packed rows are active");
                    moved.slot = slot;
                    for i in 0..self.dimension {
                        self.tiles[slot / 8 * self.dimension + i][slot % 8] =
                            self.tiles[last / 8 * self.dimension + i][last % 8];
                    }
                }
                if last.is_multiple_of(8) {
                    self.tiles.truncate(last / 8 * self.dimension);
                    if self.tiles.len() <= self.tiles.capacity() / 4 {
                        self.tiles.shrink_to_fit();
                        self.slots.shrink_to_fit();
                    }
                }
            }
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
        let query = UnitVector::new(query, self.dimension)?;
        let mut best: Vec<Hit<'_>> = Vec::new();
        for (tile, ids) in self
            .tiles
            .chunks_exact(self.dimension)
            .zip(self.slots.chunks(8))
        {
            let scores = tile_scores(tile, query.components());
            for (document, score) in ids.iter().zip(scores) {
                let score = score.clamp(-1., 1.);
                let ahead = |hit: &Hit<'_>| {
                    hit.score > score || (hit.score == score && hit.document < document)
                };
                if best.len() == limit && ahead(&best[limit - 1]) {
                    continue;
                }
                let pos = best.partition_point(ahead);
                if best.len() == limit {
                    best.pop();
                }
                best.insert(
                    pos,
                    Hit {
                        workspace: &self.workspace,
                        document,
                        revision: self.records[document].revision,
                        score,
                    },
                );
            }
        }
        Ok(best)
    }
}

/// Dot products of one interleaved eight-row tile with a query of the same dimension.
/// Independent f64 lanes preserve scalar rounding. LLVM can use NEON on ARM64.
#[inline(never)]
pub fn tile_scores(tile: &[[f32; 8]], query: &[f32]) -> [f64; 8] {
    let mut scores = [0.; 8];
    for (row, &q) in tile.iter().zip(query) {
        for lane in 0..8 {
            scores[lane] += f64::from(row[lane]) * f64::from(q);
        }
    }
    scores
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reused_lanes_preserve_ties_and_release_storage() {
        let mut s = VectorStore::new(WorkspaceId("demo".into()), 2).unwrap();
        for i in (0..16).rev() {
            s.upsert(DocumentId(format!("{i:02}")), 1, "x", &[1., 0.])
                .unwrap();
        }
        for i in 1..1001 {
            let id = || DocumentId("15".into());
            s.remove(id(), i * 2).unwrap();
            s.upsert(id(), i * 2 + 1, "y", &[1., 0.]).unwrap();
        }
        assert_eq!(s.tiles.len(), 4);
        assert_eq!(s.search(&[1., 0.], 1).unwrap()[0].document.0, "00");
        for i in 0..16 {
            s.remove(DocumentId(format!("{i:02}")), 3000).unwrap();
        }
        assert_eq!(s.tiles.capacity(), 0);
    }
}
