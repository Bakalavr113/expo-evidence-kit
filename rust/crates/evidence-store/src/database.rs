use crate::{Analyzer, GateKind, OpenOptions, StoreError, Workspace, WorkspaceConfig};
use rusqlite::{Connection, Error, ErrorCode, OpenFlags};
use std::{collections::BTreeMap, fs, path::Path};

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(
                ErrorCode::DatabaseCorrupt
                | ErrorCode::NotADatabase
                | ErrorCode::SchemaChanged
                | ErrorCode::Unknown,
            )
            | None => Self::Corrupt,
            _ => Self::Io,
        }
    }
}

pub(crate) fn valid(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.contains('\0')
}

impl WorkspaceConfig {
    fn metadata(&self) -> Result<BTreeMap<String, String>, StoreError> {
        let mut meta = BTreeMap::new();
        meta.insert(
            "analyzer".into(),
            match self.analyzer {
                Analyzer::Plain => "plain",
                Analyzer::Ukrainian => "ukrainian",
            }
            .into(),
        );
        match (&self.embedding_model, self.dimension) {
            (None, None) => {}
            (Some(model), Some(n)) if valid(model, usize::MAX) && n > 0 => {
                meta.insert("embedding_model".into(), model.clone());
                meta.insert("embedding_dimension".into(), n.to_string());
            }
            _ => return Err(StoreError::Invalid("embedding configuration".into())),
        }
        if let Some(gate) = &self.gate {
            if !gate.threshold.is_finite() || !valid(&gate.reranker, usize::MAX) {
                return Err(StoreError::Invalid("gate".into()));
            }
            meta.insert("reranker_model".into(), gate.reranker.clone());
            meta.insert(
                "gate_kind".into(),
                match gate.kind {
                    GateKind::Score => "score",
                    GateKind::Margin => "margin",
                }
                .into(),
            );
            meta.insert("gate_threshold".into(), gate.threshold.to_string());
        }
        if let Some(pattern) = &self.code_pattern {
            meta.insert("code_pattern".into(), pattern.encoded()?);
        }
        Ok(meta)
    }
}

impl Workspace {
    /// Hold the sidecar lock for the lifetime of both connections.
    pub fn open(options: OpenOptions) -> Result<Self, StoreError> {
        let OpenOptions {
            root,
            workspace: name,
            config,
        } = options;
        if !valid(&name, 96) {
            return Err(StoreError::Invalid("workspace".into()));
        }
        let meta = config.metadata()?;
        let dir = root.join("evidence-v2");
        fs::create_dir_all(&dir).map_err(|_| StoreError::Io)?;
        let key = crate::legacy::hex(&name);
        let path = dir.join(format!("{key}.sqlite"));
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))
            .map_err(|_| StoreError::Io)?;
        lock.try_lock().map_err(|err| match err {
            fs::TryLockError::WouldBlock => StoreError::Busy,
            fs::TryLockError::Error(_) => StoreError::Io,
        })?;
        // A killed creator can only leave this workspace's private staging
        // directory. The sidecar lock protects both cleanup and publication.
        let stage = path.with_extension("staging");
        clear_stage(&stage)?;
        let creating = match fs::metadata(&path) {
            Ok(info) if info.len() < 100 => return Err(StoreError::Corrupt),
            Ok(_) => false,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => return Err(StoreError::Io),
        };
        let source = root.join("evidence-v1").join(&key);
        let archive = source.with_extension("migrated-v1");
        let importing = creating && source.try_exists().map_err(|_| StoreError::Io)?;
        let _source_lock = if importing {
            if archive.try_exists().map_err(|_| StoreError::Io)? {
                return Err(StoreError::Io);
            }
            crate::legacy::lock_source(&source)?
        } else {
            None
        };
        if creating {
            fs::create_dir(&stage).map_err(|_| StoreError::Io)?;
            let staged = stage.join("workspace.sqlite");
            let result = initialize(&staged, &meta, importing.then_some((&source, &config)))
                .and_then(|()| fs::rename(&staged, &path).map_err(|_| StoreError::Io));
            // Once published, cleanup can be retried on the next open.
            let cleanup = clear_stage(&stage);
            if let Err(error) = result {
                cleanup?;
                return Err(error);
            }
        }

        // Keep v1 authoritative until the published database can be opened.
        let result = connect(&path, &meta, &config).and_then(|opened| {
            // A crash between publishing and archiving leaves a committed marker.
            if opened.skipped_codes.is_some()
                && source.try_exists().map_err(|_| StoreError::Io)?
                && !archive.try_exists().map_err(|_| StoreError::Io)?
            {
                let _retry_lock = if importing {
                    None
                } else {
                    crate::legacy::lock_source(&source)?
                };
                fs::rename(&source, &archive).map_err(|_| StoreError::Io)?;
            }
            Ok(opened)
        });
        if importing && result.is_err() {
            for ext in ["sqlite-wal", "sqlite-shm", "sqlite"] {
                match fs::remove_file(path.with_extension(ext)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(StoreError::Io),
                }
            }
        }
        let opened = result?;
        Ok(Self {
            name,
            generation: Self::next_generation(),
            sequence: Default::default(),
            scope: Default::default(),
            issued: Default::default(),
            index: crate::tiles::Index::start(&path, &opened.writer, config.dimension)?,
            config,
            reader: opened.reader,
            writer: opened.writer,
            skipped_codes: opened.skipped_codes.unwrap_or_default(),
            compacted_through: opened.compacted_through,
            archive,
            _lock: lock,
        })
    }

    /// Number of imported rows whose nonempty code did not match the pattern.
    pub fn migration_skipped_codes(&self) -> usize {
        self.skipped_codes
    }
}

fn clear_stage(stage: &Path) -> Result<(), StoreError> {
    match fs::remove_dir_all(stage) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(StoreError::Io),
    }
}

fn initialize(
    staged: &Path,
    meta: &BTreeMap<String, String>,
    migration: Option<(&Path, &WorkspaceConfig)>,
) -> Result<(), StoreError> {
    let mut db = Connection::open(staged)?;
    db.execute_batch(
        "PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;
         PRAGMA secure_delete=ON;",
    )?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    tx.execute_batch(TERMS)?;
    tx.execute("INSERT INTO meta VALUES ('schema_version',?)", [VERSION])?;
    for (key, value) in meta {
        tx.execute("INSERT INTO meta VALUES (?,?)", [key, value])?;
    }
    if let Some((source, config)) = migration {
        crate::legacy::import(&tx, source, config)?;
    }
    tx.commit()?;
    db.close().map_err(|(_, err)| StoreError::from(err))
}

/// Bump together with a step in [`upgrade`].
const VERSION: &str = "3";
const TERMS: &str = include_str!("terms.sql");

struct Opened {
    writer: Connection,
    reader: Connection,
    skipped_codes: Option<usize>,
    compacted_through: Option<String>,
}

fn connect(
    path: &Path,
    meta: &BTreeMap<String, String>,
    config: &WorkspaceConfig,
) -> Result<Opened, StoreError> {
    // Only initialize() may create files. Never repair a truncated database here.
    let mut writer = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    writer.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;
         PRAGMA secure_delete=ON;",
    )?;
    let tx = writer.transaction()?;
    let mut stored = tx
        .prepare("SELECT key,value FROM meta")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
    let skipped_codes = stored
        .remove("migration_skipped_codes")
        .map(|s| s.parse::<usize>().map_err(|_| StoreError::Corrupt))
        .transpose()?;
    let compacted_through = stored.remove("compacted_through");
    let upgrading = match stored.remove("schema_version").as_deref() {
        Some(VERSION) => false,
        Some("2") => true,
        Some(_) => return Err(StoreError::ConfigMismatch),
        None => return Err(StoreError::Corrupt),
    };
    // The only permitted configuration transitions enable embeddings or the gate, each
    // once and as a whole. Compare the entire result before persisting any key.
    let mut enabled = Vec::new();
    for keys in [
        &["embedding_model", "embedding_dimension"][..],
        &["reranker_model", "gate_kind", "gate_threshold"],
    ] {
        if keys
            .iter()
            .all(|&key| !stored.contains_key(key) && meta.contains_key(key))
        {
            enabled.extend_from_slice(keys);
        }
    }
    for &key in &enabled {
        stored.insert(key.into(), meta[key].clone());
    }
    if &stored != meta {
        return Err(StoreError::ConfigMismatch);
    }
    for key in enabled {
        tx.execute("INSERT INTO meta VALUES (?,?)", [key, &meta[key]])?;
    }
    if upgrading {
        upgrade(&tx, config)?;
    }
    tx.commit()?;
    if upgrading {
        crate::compact::truncate_log(&writer)?;
    }
    let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    reader.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    Ok(Opened {
        writer,
        reader,
        skipped_codes,
        compacted_through,
    })
}

/// Version 2 indexed unreachable text, split words at vowel signs and kept the letter
/// apostrophe. Rebuild the derived index from the quotes in the caller's transaction.
fn upgrade(tx: &rusqlite::Transaction<'_>, config: &WorkspaceConfig) -> Result<(), StoreError> {
    tx.execute_batch(
        "DROP TRIGGER chunks_insert; DROP TRIGGER chunks_delete; DROP TABLE chunk_terms;
         CREATE INDEX IF NOT EXISTS codes_by_revision ON codes(document, revision);
         CREATE INDEX IF NOT EXISTS chunks_without_vector
           ON chunks(document, revision, ordinal) WHERE vector IS NULL;",
    )?;
    tx.execute(crate::compact::PRUNE_ALL, [])?;
    {
        let mut page =
            tx.prepare("SELECT rowid,quote FROM chunks WHERE rowid>? ORDER BY rowid LIMIT 256")?;
        let mut update = tx.prepare("UPDATE chunks SET terms=? WHERE rowid=?")?;
        let mut after = i64::MIN;
        loop {
            let rows = page
                .query_map([after], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let Some((last, _)) = rows.last() else { break };
            after = *last;
            for (id, quote) in &rows {
                update.execute(rusqlite::params![config.terms(quote).join(" "), id])?;
            }
        }
    }
    tx.execute_batch(TERMS)?;
    tx.execute_batch("INSERT INTO chunk_terms(chunk_terms) VALUES ('rebuild');")?;
    tx.execute(
        "UPDATE meta SET value=? WHERE key='schema_version'",
        [VERSION],
    )?;
    Ok(())
}

impl Workspace {
    /// Explicitly replace or disable the answerability gate. Open still checks
    /// the complete stored configuration.
    pub fn change_gate(&mut self, gate: Option<crate::GateConfig>) -> Result<(), StoreError> {
        let config = WorkspaceConfig {
            gate,
            ..self.config.clone()
        };
        let meta = config.metadata()?;
        let tx = self
            .writer
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for key in ["reranker_model", "gate_kind", "gate_threshold"] {
            tx.execute("DELETE FROM meta WHERE key=?", [key])?;
            if let Some(value) = meta.get(key) {
                tx.execute("INSERT INTO meta(key,value) VALUES (?,?)", [key, value])?;
            }
        }
        tx.commit()?;
        self.config = config;
        self.invalidate_queries();
        Ok(())
    }

    /// Discard vectors across all dates. No old embedding may survive a change
    /// of encoder, even if the new dimension is identical.
    pub fn change_embedding_model(
        &mut self,
        model: String,
        dimension: usize,
    ) -> Result<usize, StoreError> {
        let config = WorkspaceConfig {
            embedding_model: Some(model),
            dimension: Some(dimension),
            ..self.config.clone()
        };
        let meta = config.metadata()?;
        if self.config == config {
            return Ok(0);
        }
        let tx = self
            .writer
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if self.config.dimension.is_none() {
            crate::tiles::Index::track_changes(&tx)?;
        }
        let cleared = tx.execute("UPDATE chunks SET vector=NULL WHERE vector IS NOT NULL", [])?;
        tx.execute("DELETE FROM dirty", [])?;
        for key in ["embedding_model", "embedding_dimension"] {
            tx.execute(
                "INSERT OR REPLACE INTO meta(key,value) VALUES (?,?)",
                [key, &meta[key]],
            )?;
        }
        tx.commit()?;
        // Drop the old loader and every pending update, including stale pages.
        self.index = crate::tiles::Index::empty(dimension);
        self.config = config;
        self.invalidate_queries();
        Ok(cleared)
    }
}
