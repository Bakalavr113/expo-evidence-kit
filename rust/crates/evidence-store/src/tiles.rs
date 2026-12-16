use crate::StoreError;
use rusqlite::{Connection, OpenFlags, Transaction};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
    thread::JoinHandle,
};

#[derive(Debug, Default)]
struct Tiles {
    ids: Vec<i64>,
    slots: HashMap<i64, usize>,
    data: Vec<[f32; 8]>,
}

impl Tiles {
    fn push(&mut self, id: i64, bytes: &[u8], dim: usize) -> Result<(), StoreError> {
        if bytes.len() != dim * 4 {
            return Err(StoreError::Corrupt);
        }
        let slot = self.ids.len();
        if slot.is_multiple_of(8) {
            self.data.resize(self.data.len() + dim, [0.; 8]);
        }
        self.ids.push(id);
        self.slots.insert(id, slot);
        for (row, b) in self.data[slot / 8 * dim..]
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0)
        {
            let x = f32::from_le_bytes(*b);
            if !x.is_finite() {
                return Err(StoreError::Corrupt);
            }
            row[slot % 8] = x;
        }
        Ok(())
    }
    fn remove(&mut self, id: i64, dim: usize) {
        let Some(slot) = self.slots.remove(&id) else {
            return;
        };
        self.ids.swap_remove(slot);
        let last = self.ids.len();
        if slot != last {
            self.slots.insert(self.ids[slot], slot);
            for i in 0..dim {
                self.data[slot / 8 * dim + i][slot % 8] = self.data[last / 8 * dim + i][last % 8];
            }
        }
        if last.is_multiple_of(8) {
            self.data.truncate(last / 8 * dim)
        } else {
            for row in &mut self.data[last / 8 * dim..] {
                row[last % 8] = 0.;
            }
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Index {
    worker: RefCell<Option<JoinHandle<Result<Tiles, StoreError>>>>,
    tiles: RefCell<Tiles>,
    failed: std::cell::Cell<bool>,
}
impl Drop for Index {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Index {
    pub fn start(path: &Path, db: &Connection, dim: Option<usize>) -> Result<Self, StoreError> {
        let index = Self::default();
        let Some(dim) = dim else { return Ok(index) };
        // Transaction-local changes include cascades and rowid reuse.
        db.execute_batch("CREATE TEMP TABLE dirty(id INTEGER PRIMARY KEY);
 CREATE TEMP TRIGGER added AFTER INSERT ON chunks WHEN new.vector IS NOT NULL BEGIN INSERT OR IGNORE INTO dirty VALUES(new.rowid); END;
 CREATE TEMP TRIGGER filled AFTER UPDATE OF vector ON chunks BEGIN INSERT OR IGNORE INTO dirty VALUES(new.rowid); END;
 CREATE TEMP TRIGGER removed AFTER DELETE ON chunks WHEN old.vector IS NOT NULL BEGIN INSERT OR IGNORE INTO dirty VALUES(old.rowid); END;")?;
        let path = path.to_owned();
        index.worker.replace(Some(
            std::thread::Builder::new()
                .spawn(move || {
                    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                    let mut tiles = Tiles::default();
                    let mut stmt =
                        db.prepare("SELECT rowid,vector FROM chunks WHERE vector IS NOT NULL")?;
                    let mut rows = stmt.query([])?;
                    while let Some(row) = rows.next()? {
                        tiles.push(
                            row.get(0)?,
                            row.get_ref(1)?.as_blob().map_err(|_| StoreError::Corrupt)?,
                            dim,
                        )?;
                    }
                    Ok(tiles)
                })
                .map_err(|_| StoreError::Io)?,
        ));
        Ok(index)
    }
    pub fn ready(&self, wait: bool) -> Result<(), StoreError> {
        if self.failed.get() {
            return Err(StoreError::Corrupt);
        }
        if !wait
            && self
                .worker
                .borrow()
                .as_ref()
                .is_some_and(|w| !w.is_finished())
        {
            return Err(StoreError::Busy);
        }
        if let Some(worker) = self.worker.take() {
            self.failed.set(true);
            self.tiles
                .replace(worker.join().map_err(|_| StoreError::Io)??);
            self.failed.set(false);
        }
        Ok(())
    }
    pub fn commit(&mut self, tx: Transaction<'_>, dim: Option<usize>) -> Result<(), StoreError> {
        let Some(dim) = dim else {
            return Ok(tx.commit()?);
        };
        self.ready(true)?;
        let changes = tx
            .prepare("SELECT d.id,c.vector FROM dirty d LEFT JOIN chunks c ON c.rowid=d.id")?
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        tx.execute("DELETE FROM dirty", [])?;
        tx.commit()?;
        let tiles = self.tiles.get_mut();
        for (id, bytes) in changes {
            tiles.remove(id, dim);
            if let Some(bytes) = bytes {
                tiles.push(id, &bytes, dim)?;
            }
        }
        Ok(())
    }
    pub fn rank(&self, q: &[f32], eligible: &HashSet<i64>) -> Vec<i64> {
        let tiles = self.tiles.borrow();
        let mut best = Vec::<(f64, i64)>::new();
        for (tile, ids) in tiles.data.chunks_exact(q.len()).zip(tiles.ids.chunks(8)) {
            for (lane, &id) in ids.iter().enumerate() {
                if !eligible.contains(&id) {
                    continue;
                }
                let score: f64 = tile
                    .iter()
                    .zip(q)
                    .map(|(r, x)| f64::from(r[lane]) * f64::from(*x))
                    .sum();
                let pos = best.partition_point(|&(s, i)| s > score || (s == score && i < id));
                if pos < 50 {
                    best.insert(pos, (score, id));
                    best.truncate(50);
                }
            }
        }
        best.into_iter().map(|(_, id)| id).collect()
    }
}

#[test]
fn nonblocking_readiness_and_swap_removal() {
    let index = Index::default();
    let (release, latch) = std::sync::mpsc::channel();
    index.worker.replace(Some(std::thread::spawn(move || {
        latch.recv().unwrap();
        Ok(Tiles::default())
    })));
    assert_eq!(index.ready(false), Err(StoreError::Busy));
    release.send(()).unwrap();
    index.ready(true).unwrap();
    index.ready(false).unwrap();

    let mut tiles = index.tiles.borrow_mut();
    for id in 1..=9 {
        tiles.push(id, &(id as f32).to_le_bytes(), 1).unwrap();
    }
    tiles.remove(2, 1);
    assert_eq!(tiles.data.len(), 1);
    assert_eq!(tiles.slots[&9], 1);
    assert_eq!(tiles.data[0][1], 9.);
    tiles.remove(9, 1);
    assert!(!tiles.slots.contains_key(&9));
    assert_eq!(tiles.data[0][7], 0.);
}
