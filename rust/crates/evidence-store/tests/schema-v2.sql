CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
-- schema_version, embedding_model, embedding_dimension, reranker_model,
-- gate_kind ('score'|'margin'), gate_threshold, code_pattern

CREATE TABLE revisions (
  document       TEXT NOT NULL,
  revision       INTEGER NOT NULL CHECK (revision >= 0),
  effective_from TEXT,               -- ISO date; NULL means effective on write
  hash           TEXT,               -- NULL marks a deletion
  PRIMARY KEY (document, revision)
) STRICT;

CREATE TABLE chunks (
  rowid     INTEGER PRIMARY KEY,
  document  TEXT NOT NULL,
  revision  INTEGER NOT NULL,
  ordinal   INTEGER NOT NULL,
  anchor    TEXT NOT NULL,
  start     INTEGER NOT NULL,    -- UTF-8 byte range in the anchored section
  end       INTEGER NOT NULL CHECK (end > start),
  quote     TEXT NOT NULL,       -- exact bytes [start, end) of the section
  terms     TEXT NOT NULL,       -- Rust analyzer output, space separated
  vector    BLOB,                -- little-endian f32 × embedding_dimension, unit length
  UNIQUE (document, revision, ordinal),
  FOREIGN KEY (document, revision) REFERENCES revisions ON DELETE CASCADE
) STRICT;

CREATE TABLE codes (
  code      TEXT NOT NULL,       -- byte-exact, never normalized
  document  TEXT NOT NULL,
  revision  INTEGER NOT NULL,
  PRIMARY KEY (code, document, revision),
  FOREIGN KEY (document, revision) REFERENCES revisions ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE VIRTUAL TABLE chunk_terms USING fts5(
  terms, content='chunks', content_rowid='rowid', tokenize='unicode61 remove_diacritics 0'
);
CREATE TRIGGER chunks_insert AFTER INSERT ON chunks BEGIN
  INSERT INTO chunk_terms(rowid, terms) VALUES (new.rowid, new.terms);
END;
CREATE TRIGGER chunks_delete AFTER DELETE ON chunks BEGIN
  INSERT INTO chunk_terms(chunk_terms, rowid, terms) VALUES ('delete', old.rowid, old.terms);
END;
