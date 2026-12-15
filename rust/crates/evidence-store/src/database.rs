use crate::{Analyzer, CodeBody, GateKind, OpenOptions, StoreError, Workspace, WorkspaceConfig};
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
        meta.insert("schema_version".into(), "2".into());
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
            if !pattern
                .prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(StoreError::Invalid("code prefix".into()));
            }
            let body = match pattern.body {
                CodeBody::Digits => "digits",
                CodeBody::Alphanumeric => "alphanumeric",
            };
            meta.insert("code_pattern".into(), format!("{body}:{}", pattern.prefix));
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
        let result = connect(&path, &meta).and_then(|(writer, reader, count)| {
            // A crash between publishing and archiving leaves a committed marker.
            if count.is_some()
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
            Ok((writer, reader, count.unwrap_or_default()))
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
        let (writer, reader, skipped_codes) = result?;
        Ok(Self {
            name,
            config,
            writer,
            reader,
            skipped_codes,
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
        "PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
    )?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    for (key, value) in meta {
        tx.execute("INSERT INTO meta VALUES (?,?)", [key, value])?;
    }
    if let Some((source, config)) = migration {
        crate::legacy::import(&tx, source, config)?;
    }
    tx.commit()?;
    db.close().map_err(|(_, err)| StoreError::from(err))
}

fn connect(
    path: &Path,
    meta: &BTreeMap<String, String>,
) -> Result<(Connection, Connection, Option<usize>), StoreError> {
    // Only initialize() may create files. Never repair a truncated database here.
    let mut writer = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    writer.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
    )?;
    let tx = writer.transaction()?;
    let mut stored = tx
        .prepare("SELECT key,value FROM meta")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
    let count = stored
        .remove("migration_skipped_codes")
        .map(|s| s.parse::<usize>().map_err(|_| StoreError::Corrupt))
        .transpose()?;
    // The only permitted configuration transition is enabling embeddings.
    // Compare the entire resulting configuration before persisting either key.
    let keys = ["embedding_model", "embedding_dimension"];
    let enable = keys
        .iter()
        .all(|&key| !stored.contains_key(key) && meta.contains_key(key));
    if enable {
        for key in keys {
            stored.insert(key.into(), meta[key].clone());
        }
    }
    if &stored != meta {
        return Err(StoreError::ConfigMismatch);
    }
    if enable {
        for key in keys {
            tx.execute("INSERT INTO meta VALUES (?,?)", [key, &meta[key]])?;
        }
    }
    // Existing T1 databases only have the forward code index. Read-back
    // of metadata by document must not scan the entire codes table.
    tx.execute_batch("CREATE INDEX IF NOT EXISTS codes_by_revision ON codes(document,revision)")?;
    tx.commit()?;
    let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    reader.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    Ok((writer, reader, count))
}
