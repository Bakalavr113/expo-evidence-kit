use crate::StoreError;
use evidence_core::store::tile_scores;
use rusqlite::{Connection, OpenFlags, Transaction};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

#[derive(Debug, Default)]
struct Tiles {
    corrupt: HashSet<i64>,
    ids: Vec<i64>,
    slots: HashMap<i64, usize>,
    data: Vec<[f32; 8]>,
}

pub(crate) fn malformed(bytes: &[u8], dim: usize) -> bool {
    dim.checked_mul(4) != Some(bytes.len())
        || bytes
            .as_chunks::<4>()
            .0
            .iter()
            .any(|b| !f32::from_le_bytes(*b).is_finite())
}

impl Tiles {
    // Keep malformed rows addressable. Replacing or pruning the last bad
    // row restores semantic queries without losing any of the valid rows.
    fn push(&mut self, id: i64, bytes: &[u8], dim: usize) {
        if malformed(bytes, dim) {
            self.corrupt.insert(id);
            return;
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
            row[slot % 8] = f32::from_le_bytes(*b);
        }
    }
    // Shrink only after substantial deletion, never once per removed row.
    fn reclaim(&mut self) {
        if self.data.len() <= self.data.capacity() / 4 {
            self.data.shrink_to_fit();
            self.ids.shrink_to_fit();
            self.slots.shrink_to_fit();
        }
    }

    fn remove(&mut self, id: i64, dim: usize) {
        self.corrupt.remove(&id);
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

// A short SQLite read per page lets compact checkpoint the WAL and close
// revoke access without joining the loader. Packing runs outside this lock.
type LoaderReader = Arc<Mutex<Option<Connection>>>;

fn load(reader: LoaderReader, dim: usize) -> Result<Tiles, StoreError> {
    let mut tiles = Tiles::default();
    // The count is only a reservation hint. Concurrent commits still replay.
    let rows: usize = reader
        .lock()
        .map_err(|_| StoreError::Io)?
        .as_ref()
        .ok_or(StoreError::Closed)?
        .query_row(
            "SELECT count(*) FROM chunks WHERE vector IS NOT NULL",
            [],
            |row| row.get(0),
        )?;
    let components = rows
        .div_ceil(8)
        .checked_mul(dim)
        .ok_or(StoreError::Corrupt)?;
    tiles
        .data
        .try_reserve_exact(components)
        .map_err(|_| StoreError::Io)?;
    tiles.ids.reserve_exact(rows);
    tiles.slots.reserve(rows);
    let mut after = i64::MIN;
    loop {
        let page = {
            let mut guard = reader.lock().map_err(|_| StoreError::Io)?;
            let db = guard.as_ref().ok_or(StoreError::Closed)?;
            let page = db
                .prepare_cached(
                    "SELECT rowid,vector FROM chunks WHERE rowid>?
                 ORDER BY rowid LIMIT 128",
                )?
                .query_map([after], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            if page.is_empty() {
                guard.take();
                return Ok(tiles);
            }
            page
        };
        for (id, bytes) in page {
            if let Some(bytes) = bytes {
                tiles.push(id, &bytes, dim);
            }
            after = id;
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Index {
    worker: RefCell<Option<JoinHandle<Result<Tiles, StoreError>>>>,
    reader: LoaderReader,
    // Last committed value wins even when SQLite reuses a deleted rowid.
    pending: RefCell<HashMap<i64, Option<Vec<u8>>>>,
    dim: usize,
    tiles: RefCell<Tiles>,
    failed: std::cell::Cell<bool>,
}
impl Drop for Index {
    fn drop(&mut self) {
        if let Ok(mut reader) = self.reader.lock() {
            reader.take();
        }
    }
}
impl Index {
    pub fn empty(dim: usize) -> Self {
        let mut index = Self::default();
        index.dim = dim;
        index
    }

    pub fn track_changes(db: &Connection) -> Result<(), StoreError> {
        // Transaction-local changes include cascades and rowid reuse.
        db.execute_batch("CREATE TEMP TABLE dirty(id INTEGER PRIMARY KEY);
 CREATE TEMP TRIGGER added AFTER INSERT ON chunks WHEN new.vector IS NOT NULL BEGIN INSERT OR IGNORE INTO dirty VALUES(new.rowid); END;
 CREATE TEMP TRIGGER filled AFTER UPDATE OF vector ON chunks BEGIN INSERT OR IGNORE INTO dirty VALUES(new.rowid); END;
 CREATE TEMP TRIGGER removed AFTER DELETE ON chunks WHEN old.vector IS NOT NULL BEGIN INSERT OR IGNORE INTO dirty VALUES(old.rowid); END;")?;
        Ok(())
    }

    pub fn start(path: &Path, db: &Connection, dim: Option<usize>) -> Result<Self, StoreError> {
        let mut index = Self::default();
        let Some(dim) = dim else { return Ok(index) };
        Self::track_changes(db)?;
        let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        *index.reader.lock().map_err(|_| StoreError::Io)? = Some(reader);
        let source = index.reader.clone();
        index.worker.replace(Some(
            std::thread::Builder::new()
                .spawn(move || load(source, dim))
                .map_err(|_| StoreError::Io)?,
        ));
        index.dim = dim;
        Ok(index)
    }
    pub fn checkpoint(&self, db: &Connection) -> Result<(), StoreError> {
        let _page = self.reader.lock().map_err(|_| StoreError::Io)?;
        crate::compact::truncate_log(db)
    }

    pub fn corrupt_rows(&self, wait: bool) -> Result<Vec<i64>, StoreError> {
        self.finish_load(wait)?;
        Ok(self.tiles.borrow().corrupt.iter().copied().collect())
    }

    pub fn ready(&self, wait: bool) -> Result<(), StoreError> {
        self.finish_load(wait)?;
        if self.tiles.borrow().corrupt.is_empty() {
            Ok(())
        } else {
            Err(StoreError::Corrupt)
        }
    }
    fn finish_load(&self, wait: bool) -> Result<(), StoreError> {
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
            let mut tiles = self.tiles.borrow_mut();
            for (id, bytes) in self.pending.take() {
                tiles.remove(id, self.dim);
                if let Some(bytes) = bytes {
                    tiles.push(id, &bytes, self.dim);
                }
            }
            tiles.reclaim();
            self.failed.set(false);
        }
        Ok(())
    }
    pub fn commit(&mut self, tx: Transaction<'_>, dim: Option<usize>) -> Result<(), StoreError> {
        let Some(dim) = dim else {
            return Ok(tx.commit()?);
        };
        // Never block a writer on a cold index. A write may race any page.
        let loading = match self.finish_load(false) {
            Ok(()) => false,
            Err(StoreError::Busy) => true,
            Err(e) => return Err(e),
        };
        let changes = tx
            .prepare("SELECT d.id,c.vector FROM dirty d LEFT JOIN chunks c ON c.rowid=d.id")?
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        tx.execute("DELETE FROM dirty", [])?;
        tx.commit()?;
        if loading {
            self.pending.get_mut().extend(changes);
            return Ok(());
        }
        let tiles = self.tiles.get_mut();
        for (id, bytes) in changes {
            tiles.remove(id, dim);
            if let Some(bytes) = bytes {
                tiles.push(id, &bytes, dim);
            }
        }
        tiles.reclaim();
        Ok(())
    }
    /// The best fifty eligible chunks. `scope` maps each one to its source order.
    pub fn rank(&self, q: &[f32], scope: &HashMap<i64, u32>) -> Best {
        let tiles = self.tiles.borrow();
        let mut best = Best::default();
        for (tile, ids) in tiles.data.chunks_exact(q.len()).zip(tiles.ids.chunks(8)) {
            let order = std::array::from_fn::<_, 8, _>(|i| ids.get(i).and_then(|id| scope.get(id)));
            if order.iter().all(Option::is_none) {
                continue;
            }
            for ((&id, order), score) in ids.iter().zip(order).zip(tile_scores(tile, q)) {
                if let Some(&order) = order {
                    best.offer(score.clamp(-1., 1.), (order, id));
                }
            }
        }
        best
    }
}

/// A channel's top fifty. Equal scores keep source order, never insertion order.
#[derive(Default)]
pub(crate) struct Best(Vec<(f64, (u32, i64))>);

impl Best {
    pub fn offer(&mut self, score: f64, key: (u32, i64)) {
        let at = self
            .0
            .partition_point(|&(s, k)| s > score || (s == score && k < key));
        if at < 50 {
            self.0.truncate(49);
            self.0.insert(at, (score, key));
        }
    }
    pub fn keys(self) -> impl Iterator<Item = (u32, i64)> {
        self.0.into_iter().map(|(_, key)| key)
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
        tiles.push(id, &(id as f32).to_le_bytes(), 1);
    }
    tiles.remove(2, 1);
    assert_eq!(tiles.data.len(), 1);
    assert_eq!(tiles.slots[&9], 1);
    assert_eq!(tiles.data[0][1], 9.);
    tiles.remove(9, 1);
    assert!(!tiles.slots.contains_key(&9));
    assert_eq!(tiles.data[0][7], 0.);
}

#[test]
fn commits_during_load_override_stale_pages_and_invalidate_queries() {
    use crate::{
        Answer, Change, ChunkInput, CodeBody, CodePattern, OpenOptions, Query, Section,
        VectorUpdate, Workspace, WorkspaceConfig,
    };
    let root = tempfile::tempdir().unwrap();
    let options = OpenOptions {
        root: root.path().into(),
        workspace: "tiles".into(),
        config: WorkspaceConfig {
            embedding_model: Some("fixture".into()),
            dimension: Some(2),
            code_pattern: Some(CodePattern {
                prefix: "INV-".into(),
                body: CodeBody::Digits,
            }),
            ..Default::default()
        },
    };
    let mut ws = Workspace::open(options.clone()).unwrap();
    let date = "2027-01-01";
    let change = |id: &str, revision, dated: bool, vector| Change::Upsert {
        id: id.into(),
        revision,
        effective_from: dated.then(|| date.to_owned()),
        hash: format!("{id}-{revision}"),
        sections: vec![Section {
            anchor: "body".into(),
            text: "due".into(),
        }],
        chunks: vec![ChunkInput {
            anchor: "body".into(),
            start: 0,
            end: 3,
            vector,
        }],
        codes: if id == "a" {
            vec!["INV-1".into()]
        } else {
            vec![]
        },
    };
    ws.apply(&[
        change("a", 1, false, Some(vec![1., 0.])),
        change("b", 1, false, None),
        change("c", 1, false, None),
        change("d", 1, false, Some(vec![0., 1.])),
    ])
    .unwrap();
    ws.wait_for_vectors().unwrap();
    // Hold a real pre-write snapshot until all four mutation paths finish.
    let stale = ws.index.tiles.take();
    let (release, latch) = std::sync::mpsc::channel();
    ws.index.worker.replace(Some(std::thread::spawn(move || {
        latch
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| StoreError::Io)?;
        Ok(stale)
    })));
    let keyword = Query {
        text: "due".into(),
        limit: 5,
        as_of: Some(date.into()),
        ..Default::default()
    };
    let semantic = Query {
        vector: Some(vec![1., 0.]),
        text: String::new(),
        ..keyword.clone()
    };
    let issued = |db: &Workspace| {
        let Answer::Candidates { query_id, .. } = db.query(&keyword).unwrap() else {
            panic!()
        };
        assert_eq!(
            db.verify(query_id, &[]),
            Err(StoreError::Invalid("scores".into()))
        );
        query_id
    };
    let old = issued(&ws);
    ws.apply(&[
        change("a", 2, false, Some(vec![-1., 0.])),
        change("b", 1, false, Some(vec![1., 0.])),
        change("d", 2, true, Some(vec![0., -1.])),
    ])
    .unwrap();
    assert_eq!(ws.verify(old, &[]), Err(StoreError::Closed));
    let old = issued(&ws);
    ws.set_vectors(&[VectorUpdate {
        document: "c".into(),
        revision: 1,
        anchor: "body".into(),
        start: 0,
        end: 3,
        vector: vec![0.5, 1.],
    }])
    .unwrap();
    assert_eq!(ws.verify(old, &[]), Err(StoreError::Closed));
    let old = issued(&ws);
    ws.compact(date).unwrap();
    assert_eq!(ws.verify(old, &[]), Err(StoreError::Closed));
    assert_eq!(ws.query_with_wait(&semantic, false), Err(StoreError::Busy));
    assert!(matches!(
        ws.query_with_wait(
            &Query {
                text: "INV-1".into(),
                ..semantic.clone()
            },
            false
        ),
        Ok(Answer::Supported { .. })
    ));
    release.send(()).unwrap();
    let read = |db: &Workspace| {
        let Answer::Candidates { citations, .. } = db.query(&semantic).unwrap() else {
            panic!()
        };
        assert_eq!(db.index.tiles.borrow().ids.len(), 4);
        assert_eq!(
            citations
                .iter()
                .map(|c| c.document.as_str())
                .collect::<Vec<_>>(),
            ["b", "c", "d", "a"]
        );
        citations
    };
    let live = read(&ws);
    let old = issued(&ws);
    drop(ws);
    let reopened = Workspace::open(options).unwrap();
    assert_eq!(reopened.verify(old, &[]), Err(StoreError::Closed));
    assert_eq!(live, read(&reopened));
}

#[test]
fn load_reserves_exact_tiles_and_pruning_reclaims_capacity() {
    let n = if std::env::var_os("EVIDENCE_LARGE_TILES").is_some() {
        100_000usize
    } else {
        1_000
    };
    let dim = 384;
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE chunks(rowid INTEGER PRIMARY KEY,vector BLOB);")
        .unwrap();
    let blob: Vec<_> = (0..dim)
        .flat_map(|i| if i == 0 { 1f32 } else { 0f32 }.to_le_bytes())
        .collect();
    db.execute(
        "WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<?1)
 INSERT INTO chunks SELECT i,?2 FROM seq",
        rusqlite::params![n, blob],
    )
    .unwrap();
    let start = std::time::Instant::now();
    let mut tiles = load(Arc::new(Mutex::new(Some(db))), dim).unwrap();
    let elapsed = start.elapsed();
    let capacity = tiles.data.capacity() * size_of::<[f32; 8]>();
    let needed = tiles.data.len() * size_of::<[f32; 8]>();
    let mut index = Index::empty(dim);
    std::mem::swap(index.tiles.get_mut(), &mut tiles);
    let mut writer = Connection::open_in_memory().unwrap();
    writer.execute_batch("CREATE TEMP TABLE dirty(id INTEGER PRIMARY KEY);CREATE TABLE chunks(rowid INTEGER PRIMARY KEY,vector BLOB);").unwrap();
    writer.execute("WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<?1) INSERT INTO dirty SELECT i FROM seq",[n*9/10]).unwrap();
    index
        .commit(writer.transaction().unwrap(), Some(dim))
        .unwrap();
    let remaining = index.tiles.borrow();
    let after = remaining.data.capacity() * size_of::<[f32; 8]>();
    eprintln!("rows={n} load={elapsed:?} capacity={capacity} data={needed} after={after}");
    assert_eq!(capacity, needed);
    assert_eq!(remaining.ids.len(), n / 10);
    assert!(after <= needed / 4);
}

#[test]
fn signed_zero_ties_use_chunk_id() {
    let mut best = Best::default();
    best.offer(0., (4, 4));
    best.offer(-0., (3, 3));
    assert_eq!(best.keys().next(), Some((3, 3)));
}

#[test]
fn inactive_nan_cannot_break_active_results() {
    let index = Index::default();
    let scope = HashMap::from([(1, 0)]);
    index.tiles.borrow_mut().push(1, &(-1_f32).to_le_bytes(), 1);
    let expected = index.rank(&[1.], &scope).0;
    assert_eq!(expected, vec![(-1., (0, 1))]);
    let mut tiles = index.tiles.borrow_mut();
    tiles.push(3, &1_f32.to_le_bytes(), 1);
    tiles.data[0][1] = f32::NAN;
    drop(tiles);
    assert_eq!(index.rank(&[1.], &scope).0, expected);
}
