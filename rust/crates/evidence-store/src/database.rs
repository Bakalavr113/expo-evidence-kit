use crate::{Analyzer, CodeBody, GateKind, OpenOptions, StoreError, Workspace, WorkspaceConfig};
use rusqlite::{Connection, Error, ErrorCode, OpenFlags};
use std::{collections::BTreeMap, fmt::Write, fs};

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
        let mut key = String::new();
        for byte in name.bytes() {
            write!(key, "{byte:02x}").unwrap();
        }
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
        let mut writer = Connection::open(&path)?;
        writer.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
        )?;
        let tx = writer.transaction()?;
        if tx.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
            row.get::<_, usize>(0)
        })? == 0
        {
            tx.execute_batch(include_str!("schema.sql"))?;
            for (key, value) in meta {
                tx.execute("INSERT INTO meta VALUES (?,?)", [key, value])?;
            }
        } else {
            let stored = tx
                .prepare("SELECT key,value FROM meta")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
            if stored != meta {
                return Err(StoreError::ConfigMismatch);
            }
        }
        tx.commit()?;
        let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        reader.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
        Ok(Self {
            name,
            config,
            writer,
            reader,
            _lock: lock,
        })
    }
}
