# Migration retirement options

Historical proposal. [Decision 042](DECISIONS.md) retires the v1 import and keeps the schema 2 upgrade. The evidence-v2 storage directory can hold current databases. Its name alone says nothing about the database schema.

## Retiring the v1 JSON import

If support for installations that have never opened a SQLite workspace ends, candidates for removal include the source lock, JSON traversal and skipped-code counting in `evidence-store/src/legacy.rs`. In `database.rs` the associated archive rename, retry after interrupted publication and import rollback would become unnecessary after a transition period. Keep staging and the workspace lock for ordinary database creation.

Decide separately how long to support already migrated users. Existing metadata may contain `migration_skipped_codes`, an interrupted import may need archive recovery, and a user may still need the archive deletion API. Retain the row conversions and keyword lookup used by the current bridge. Never silently replace a legacy-only workspace with an empty database.

## Retiring the schema 2 upgrade

If the minimum supported SQLite schema advances to the current version, remove the schema 2 dispatch and `upgrade` in `database.rs` together. That step rebuilds analyzed terms and FTS, prunes unreachable chunks and adds indexes. Keep current-schema index creation and compaction. Reject unsupported versions explicitly and preserve the original files.

## Original decision request (superseded)

Choose the oldest installation and database schema that must open directly. For each older format, decide whether to retain automatic migration or provide a last compatible upgrade release and recovery instructions. Preserve migration fixtures and crash tests until that policy is approved.
