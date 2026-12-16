//! Compatibility with the one-section API and v1 imports.
use crate::{Change, ChunkInput, Section, StoreError, Workspace, WorkspaceConfig, database::valid};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LegacySection {
    pub text: String,
    pub anchor: String,
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub id: String,
    pub revision: u64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub section: Option<LegacySection>,
}

pub(crate) fn hex(value: &str) -> String {
    let mut key = String::new();
    for byte in value.bytes() {
        write!(key, "{byte:02x}").unwrap();
    }
    key
}

impl Row {
    pub fn valid(&self) -> bool {
        valid(&self.id, 96)
            && self.revision <= 9_007_199_254_740_991
            && self.section.as_ref().is_none_or(|s| {
                valid(&s.text, 16384)
                    && valid(&s.anchor, 128)
                    && (s.code.is_empty() || (valid(&s.code, 128) && s.code.trim() == s.code))
            })
    }

    pub fn into_change(self) -> Result<Change, StoreError> {
        self.into_change_at(None)
    }
    pub fn into_change_at(self, effective_from: Option<String>) -> Result<Change, StoreError> {
        if !self.valid() {
            return Err(StoreError::Invalid("document".into()));
        }
        let Row {
            id,
            revision,
            section,
        } = self;
        let Some(section) = section else {
            return Ok(Change::Remove {
                id,
                revision,
                effective_from,
            });
        };
        let hash = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&section).map_err(|_| StoreError::Corrupt)?)
        );
        let LegacySection { text, anchor, code } = section;
        Ok(Change::Upsert {
            id,
            revision,
            hash,
            effective_from,
            chunks: vec![ChunkInput {
                anchor: anchor.clone(),
                start: 0,
                end: text.len(),
                vector: None,
            }],
            sections: vec![Section { anchor, text }],
            codes: if code.is_empty() { vec![] } else { vec![code] },
        })
    }
}

pub(crate) fn lock_source(dir: &Path) -> Result<Option<fs::File>, StoreError> {
    let file = match fs::File::open(dir.join("writer")) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(StoreError::Io),
    };
    file.try_lock().map_err(|_| StoreError::Busy)?;
    Ok(Some(file))
}

pub(crate) fn import(
    tx: &Transaction<'_>,
    dir: &Path,
    config: &WorkspaceConfig,
) -> Result<(), StoreError> {
    let mut skipped = 0usize;
    for (index, entry) in fs::read_dir(dir).map_err(|_| StoreError::Io)?.enumerate() {
        let path = entry.map_err(|_| StoreError::Io)?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let info = fs::symlink_metadata(&path).map_err(|_| StoreError::Io)?;
        if !info.is_file() || info.len() > 110000 {
            return Err(StoreError::Corrupt);
        }
        let mut row: Row = serde_json::from_slice(&fs::read(&path).map_err(|_| StoreError::Io)?)
            .map_err(|_| StoreError::Corrupt)?;
        if path != dir.join(hex(&row.id) + ".json") {
            return Err(StoreError::Corrupt);
        }
        if let Some(s) = &mut row.section
            && !s.code.is_empty()
            && !config
                .code_pattern
                .as_ref()
                .is_some_and(|p| p.matches(&s.code))
        {
            s.code.clear();
            skipped += 1;
        }
        let change = row.into_change().map_err(|_| StoreError::Corrupt)?;
        config
            .prepare(&change)
            .map_err(|_| StoreError::Corrupt)?
            .insert(tx, index, crate::ApplyOptions::default(), None)?;
    }
    tx.execute(
        "INSERT INTO meta VALUES ('migration_skipped_codes',?)",
        [skipped.to_string()],
    )?;
    Ok(())
}

const READ_ROW: &str = "SELECT r.revision,r.hash IS NULL,c.quote,c.anchor,coalesce(k.code,'')
                 FROM revisions r LEFT JOIN chunks c USING(document,revision)
                 LEFT JOIN codes k USING(document,revision)
                 WHERE r.document=? AND (r.effective_from IS NULL OR r.effective_from<=?2)
                 ORDER BY r.revision DESC,c.ordinal,k.code LIMIT 1";

impl Workspace {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Retain tombstones when reading the latest undated revision.
    pub fn read_row(&self, id: &str) -> Result<Option<Row>, StoreError> {
        self.read_row_at(id, None)
    }
    pub fn read_row_at(&self, id: &str, date: Option<&str>) -> Result<Option<Row>, StoreError> {
        self.check_date(date)?;
        Ok(self
            .reader
            .prepare_cached(READ_ROW)?
            .query_row(params![id, date], |r| {
                let section = if r.get::<_, bool>(1)? {
                    None
                } else {
                    Some(LegacySection {
                        text: r.get(2)?,
                        anchor: r.get(3)?,
                        code: r.get(4)?,
                    })
                };
                Ok(Row {
                    id: id.into(),
                    revision: r.get(0)?,
                    section,
                })
            })
            .optional()?)
    }

    /// One code of a revision, for display beside its citation.
    pub fn code(&self, document: &str, revision: u64) -> Result<Option<String>, StoreError> {
        Ok(self
            .reader
            .prepare_cached(
                "SELECT code FROM codes WHERE document=? AND revision=? ORDER BY code LIMIT 1",
            )?
            .query_row(params![document, revision], |r| r.get(0))
            .optional()?)
    }

    /// Legacy AND search. Scope the matching rows before ordering or limiting.
    pub fn keyword_ids(
        &self,
        text: &str,
        code: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>, StoreError> {
        self.keyword_ids_at(text, code, limit, None)
    }
    pub fn keyword_ids_at(
        &self,
        text: &str,
        code: Option<&str>,
        limit: usize,
        date: Option<&str>,
    ) -> Result<Vec<String>, StoreError> {
        let mut document = self
            .reader
            .prepare_cached("SELECT document FROM chunks WHERE rowid=?")?;
        self.keyword_rows(text, code, limit, date)?
            .into_iter()
            .map(|id| Ok(document.query_row([id], |r| r.get(0))?))
            .collect()
    }
    pub(crate) fn keyword_rows(
        &self,
        text: &str,
        code: Option<&str>,
        limit: usize,
        date: Option<&str>,
    ) -> Result<Vec<i64>, StoreError> {
        self.check_date(date)?;
        let terms = self.config.query_terms(text);
        if terms.is_empty() {
            if let Some(code) = code
                && text.trim().is_empty()
            {
                let mut stmt = self.reader.prepare_cached(
                    "SELECT c.rowid FROM codes k JOIN chunks c USING(document,revision)
                    WHERE k.code=? AND c.ordinal=0 AND revision=(
                        SELECT max(revision) FROM revisions
                        WHERE document=k.document AND (effective_from IS NULL OR effective_from<=?3)
                    ) ORDER BY document LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![code, limit, date], |r| r.get(0))?;
                return Ok(rows.collect::<rusqlite::Result<_>>()?);
            }
            return Ok(vec![]);
        }
        let sql = "SELECT c.rowid FROM chunks c
                 JOIN chunk_terms ON chunk_terms.rowid=c.rowid
                 WHERE chunk_terms MATCH ?1 AND c.revision=(
                     SELECT max(revision) FROM revisions
                     WHERE document=c.document AND (effective_from IS NULL OR effective_from<=?4)
                 ) AND (?2 IS NULL OR EXISTS(
                     SELECT 1 FROM codes
                     WHERE code=?2 AND document=c.document AND revision=c.revision
                 )) ORDER BY chunk_terms.rank, c.document LIMIT ?3";
        let query = terms
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut stmt = self.reader.prepare_cached(sql)?;
        let rows = stmt.query_map(params![query, code, limit, date], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
#[test]
fn read_row_uses_persistent_code_index() {
    let dir = tempfile::tempdir().unwrap();
    let store = Workspace::open(crate::OpenOptions {
        root: dir.path().to_owned(),
        workspace: "plan".into(),
        config: WorkspaceConfig::default(),
    })
    .unwrap();
    let mut explain = store
        .reader
        .prepare(&format!("EXPLAIN QUERY PLAN {READ_ROW}"))
        .unwrap();
    let plan = explain
        .query_map(params!["terms", Option::<String>::None], |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join("\n");
    assert!(!plan.contains("AUTOMATIC"), "{plan}");
    assert!(plan.contains("codes_by_revision"), "{plan}");
}
