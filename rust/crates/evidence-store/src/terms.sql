-- Only text that some date can still reach is indexed. Marks (Mn, Mc) belong to words,
-- otherwise vowel signs split them.
CREATE VIRTUAL TABLE chunk_terms USING fts5(
  terms, content='chunks', content_rowid='rowid',
  tokenize="unicode61 remove_diacritics 0 categories 'L* N* Co Mn Mc'"
);
CREATE TRIGGER chunks_insert AFTER INSERT ON chunks BEGIN
  INSERT INTO chunk_terms(rowid, terms) VALUES (new.rowid, new.terms);
END;
CREATE TRIGGER chunks_delete AFTER DELETE ON chunks BEGIN
  INSERT INTO chunk_terms(chunk_terms, rowid, terms) VALUES ('delete', old.rowid, old.terms);
END;
-- Remove deleted terms from the index itself instead of only marking them.
INSERT INTO chunk_terms(chunk_terms, rank) VALUES ('secure-delete', 1);
