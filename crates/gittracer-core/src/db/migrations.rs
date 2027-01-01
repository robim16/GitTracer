use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

use crate::error::CoreError;
use crate::normalize::host_path_to_string;
use crate::time_utc::now_utc_iso8601;

/// Highest SQLite schema version supported by this build of `gittracer-core`.
pub const CURRENT_SCHEMA_VERSION: u32 = 6;

const MIGRATION_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS repositories (
    id TEXT PRIMARY KEY,
    root_path TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_indexed_commit TEXT NULL,
    index_version INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS commits (
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    hash TEXT PRIMARY KEY,
    author_name TEXT NOT NULL,
    author_email TEXT NOT NULL,
    authored_at TEXT NOT NULL,
    message_subject TEXT NOT NULL,
    message_body TEXT NOT NULL,
    parent_hashes_json TEXT NOT NULL,
    is_merge INTEGER NOT NULL CHECK (is_merge IN (0, 1))
);

CREATE TABLE IF NOT EXISTS files (
    file_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    current_path TEXT NOT NULL,
    first_seen_commit TEXT NOT NULL,
    last_seen_commit TEXT NOT NULL,
    UNIQUE (repo_id, current_path)
);

CREATE TABLE IF NOT EXISTS commit_files (
    commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE,
    path_at_commit TEXT NOT NULL,
    change_type TEXT NOT NULL CHECK (change_type IN ('add', 'mod', 'del')),
    diff_summary TEXT NULL,
    PRIMARY KEY (commit_hash, path_at_commit)
);
"#;

const MIGRATION_V2_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS index_jobs (
    job_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK (mode IN ('full', 'incremental')),
    status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'cancelled')),
    processed_commits INTEGER NOT NULL DEFAULT 0,
    total_commits INTEGER NULL,
    progress REAL NOT NULL DEFAULT 0.0 CHECK (progress >= 0.0 AND progress <= 1.0),
    error TEXT NULL,
    started_at TEXT NOT NULL,
    finished_at TEXT NULL
);

CREATE INDEX IF NOT EXISTS idx_commits_repo_authored_at
    ON commits(repo_id, authored_at);
CREATE INDEX IF NOT EXISTS idx_files_repo_path
    ON files(repo_id, current_path);
CREATE INDEX IF NOT EXISTS idx_commit_files_file_id
    ON commit_files(file_id);
CREATE INDEX IF NOT EXISTS idx_index_jobs_repo_started
    ON index_jobs(repo_id, started_at DESC);

UPDATE repositories SET index_version = 2;
"#;

const MIGRATION_V3_SQL: &str = r#"
CREATE TABLE files_new (
    file_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    current_path TEXT NOT NULL,
    first_seen_commit TEXT NOT NULL,
    last_seen_commit TEXT NOT NULL,
    is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))
);

INSERT INTO files_new (file_id, repo_id, current_path, first_seen_commit, last_seen_commit, is_deleted)
SELECT file_id, repo_id, current_path, first_seen_commit, last_seen_commit, 0
FROM files;

CREATE TABLE commit_files_new (
    commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE,
    path_at_commit TEXT NOT NULL,
    old_path_at_commit TEXT NULL,
    change_type TEXT NOT NULL CHECK (change_type IN ('add', 'mod', 'del', 'rename')),
    diff_summary TEXT NULL,
    PRIMARY KEY (commit_hash, path_at_commit)
);

INSERT INTO commit_files_new (commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary)
SELECT commit_hash, file_id, path_at_commit, NULL, change_type, diff_summary
FROM commit_files;

DROP TABLE commit_files;
DROP TABLE files;

ALTER TABLE files_new RENAME TO files;
ALTER TABLE commit_files_new RENAME TO commit_files;

CREATE UNIQUE INDEX IF NOT EXISTS idx_files_active_path
    ON files(repo_id, current_path)
    WHERE is_deleted = 0;

CREATE INDEX IF NOT EXISTS idx_files_repo_path
    ON files(repo_id, current_path);

CREATE INDEX IF NOT EXISTS idx_commit_files_file_id
    ON commit_files(file_id);

CREATE TABLE IF NOT EXISTS file_path_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    start_commit TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    end_commit TEXT NULL REFERENCES commits(hash) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_file_path_history_repo_path
    ON file_path_history(repo_id, path);

CREATE INDEX IF NOT EXISTS idx_file_path_history_file_start
    ON file_path_history(file_id, start_commit);

INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit)
SELECT f.repo_id, f.file_id, f.current_path, f.first_seen_commit, NULL
FROM files f
WHERE EXISTS (SELECT 1 FROM commits c WHERE c.hash = f.first_seen_commit);

UPDATE repositories SET index_version = 3;
"#;

const MIGRATION_V4_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS vector_index_meta (
    repo_id TEXT PRIMARY KEY REFERENCES repositories(id) ON DELETE CASCADE,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS embeddings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    object_type TEXT NOT NULL CHECK (object_type IN ('commit_message', 'diff_summary', 'module_blob')),
    object_key TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector_blob BLOB NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (repo_id, object_type, object_key, provider_id, model)
);

CREATE INDEX IF NOT EXISTS idx_embeddings_repo_type
    ON embeddings(repo_id, object_type);

CREATE INDEX IF NOT EXISTS idx_embeddings_content_hash
    ON embeddings(content_hash, provider_id, model, dims);

CREATE TABLE IF NOT EXISTS embedding_cache (
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    content_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector_blob BLOB NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (repo_id, content_hash, provider_id, model, dims)
);

UPDATE repositories SET index_version = 4;
"#;

const MIGRATION_V5_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS pending_previews (
    preview_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    operation_kind TEXT NOT NULL CHECK (operation_kind IN ('restore', 'partial_revert')),
    status TEXT NOT NULL CHECK (status IN ('pending', 'consumed')),
    head_commit_hash TEXT NOT NULL,
    target_commit_hash TEXT NOT NULL,
    target_spec TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    preview_json TEXT NOT NULL,
    created_at_utc TEXT NOT NULL,
    expires_at_utc TEXT NOT NULL,
    consumed_at_utc TEXT NULL
);

CREATE INDEX IF NOT EXISTS idx_pending_previews_repo_status
    ON pending_previews(repo_id, status, expires_at_utc);

UPDATE repositories SET index_version = 5;
"#;

const MIGRATION_V6_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS module_index_meta (
    repo_id TEXT PRIMARY KEY REFERENCES repositories(id) ON DELETE CASCADE,
    rules_fingerprint TEXT NOT NULL,
    heuristic_version INTEGER NOT NULL CHECK (heuristic_version >= 1),
    config_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS modules (
    module_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    path_prefix TEXT NOT NULL,
    is_root INTEGER NOT NULL DEFAULT 0 CHECK (is_root IN (0, 1)),
    source TEXT NOT NULL CHECK (source IN ('explicit', 'heuristic', 'root')),
    UNIQUE (repo_id, name)
);

CREATE TABLE IF NOT EXISTS commit_modules (
    commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    module_id TEXT NOT NULL REFERENCES modules(module_id) ON DELETE CASCADE,
    PRIMARY KEY (commit_hash, module_id)
);

CREATE TABLE IF NOT EXISTS clusters (
    cluster_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    module_id TEXT NOT NULL REFERENCES modules(module_id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    window_days INTEGER NOT NULL CHECK (window_days >= 1),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cluster_members (
    cluster_id TEXT NOT NULL REFERENCES clusters(cluster_id) ON DELETE CASCADE,
    commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    score REAL NOT NULL CHECK (score >= 0.0 AND score <= 1.0),
    PRIMARY KEY (cluster_id, commit_hash)
);

CREATE INDEX IF NOT EXISTS idx_modules_repo_name
    ON modules(repo_id, name);

CREATE INDEX IF NOT EXISTS idx_commit_modules_module
    ON commit_modules(module_id, commit_hash);

CREATE INDEX IF NOT EXISTS idx_clusters_repo_module
    ON clusters(repo_id, module_id);

CREATE INDEX IF NOT EXISTS idx_cluster_members_commit
    ON cluster_members(commit_hash);

UPDATE repositories SET index_version = 6;
"#;

/// Validates structural integrity (`PRAGMA quick_check(1)` without running `VACUUM` or `ANALYZE`)
/// and returns the detected schema version (`0` for a brand-new empty SQLite database).
pub fn inspect_schema_version(conn: &Connection, db_path: &Path) -> Result<u32, CoreError> {
    let db_display = host_path_to_string(db_path);

    let quick_check: String = conn
        .query_row("PRAGMA quick_check(1);", [], |row| row.get(0))
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "quick_check"))?;
    if !quick_check.eq_ignore_ascii_case("ok") {
        return Err(CoreError::IndexCorrupted {
            db_path: db_display,
            reason: format!("Fallo de integridad SQLite: {quick_check}"),
        });
    }

    let user_version: u32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "read_user_version"))?;

    if user_version > CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion {
            db_path: db_display,
            found_version: user_version,
            max_supported_version: CURRENT_SCHEMA_VERSION,
        });
    }

    let user_table_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%';",
            [],
            |row| row.get(0),
        )
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "count_tables"))?;

    if user_version == 0 {
        if user_table_count == 0 {
            return Ok(0);
        }
        return Err(CoreError::IndexCorrupted {
            db_path: db_display,
            reason: "La base de datos contiene tablas sin versión de esquema registrada."
                .to_owned(),
        });
    }

    let has_migrations_table: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations';",
            [],
            |row| row.get(0),
        )
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "check_schema_migrations"))?;

    if !has_migrations_table {
        return Err(CoreError::IndexCorrupted {
            db_path: db_display,
            reason: "Falta la tabla obligatoria 'schema_migrations'.".to_owned(),
        });
    }

    let max_recorded: Option<u32> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations;", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "read_max_migration"))?
        .flatten();

    match max_recorded {
        Some(recorded) if recorded > CURRENT_SCHEMA_VERSION => {
            return Err(CoreError::UnsupportedSchemaVersion {
                db_path: db_display,
                found_version: recorded,
                max_supported_version: CURRENT_SCHEMA_VERSION,
            });
        }
        Some(recorded) if recorded == user_version => {}
        _ => {
            return Err(CoreError::IndexCorrupted {
                db_path: db_display,
                reason: "Inconsistencia entre 'PRAGMA user_version' y 'schema_migrations'."
                    .to_owned(),
            });
        }
    }

    verify_required_tables(conn, &db_display, user_version)?;
    Ok(user_version)
}

/// Applies forward-only migrations up to [`CURRENT_SCHEMA_VERSION`].
pub fn migrate_to_latest(conn: &mut Connection, db_path: &Path) -> Result<u32, CoreError> {
    apply_migrations_up_to(conn, db_path, CURRENT_SCHEMA_VERSION)
}

/// Applies forward-only migrations up to `target_version` (supporting `1..=CURRENT_SCHEMA_VERSION`).
pub fn apply_migrations_up_to(
    conn: &mut Connection,
    db_path: &Path,
    target_version: u32,
) -> Result<u32, CoreError> {
    let db_display = host_path_to_string(db_path);
    if target_version > CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion {
            db_path: db_display,
            found_version: target_version,
            max_supported_version: CURRENT_SCHEMA_VERSION,
        });
    }

    let mut current = inspect_schema_version(conn, db_path)?;
    if current > target_version {
        return Err(CoreError::UnsupportedSchemaVersion {
            db_path: db_display,
            found_version: current,
            max_supported_version: target_version,
        });
    }

    while current < target_version {
        let next = current + 1;
        apply_single_migration(conn, &db_display, next)?;
        current = next;
    }

    Ok(current)
}

fn apply_single_migration(
    conn: &mut Connection,
    db_display: &str,
    version: u32,
) -> Result<(), CoreError> {
    let (name, sql, rebuilds_fk_parents) = match version {
        1 => ("001_initial_core_tables", MIGRATION_V1_SQL, false),
        2 => ("002_index_jobs_and_indexes", MIGRATION_V2_SQL, false),
        3 => ("003_file_lineage_and_renames", MIGRATION_V3_SQL, true),
        4 => ("004_embeddings_and_vector_cache", MIGRATION_V4_SQL, false),
        5 => ("005_pending_previews", MIGRATION_V5_SQL, false),
        6 => ("006_modules_and_clusters", MIGRATION_V6_SQL, false),
        _ => {
            return Err(CoreError::UnsupportedSchemaVersion {
                db_path: db_display.to_owned(),
                found_version: version,
                max_supported_version: CURRENT_SCHEMA_VERSION,
            });
        }
    };

    let prev_fk_enabled: i64 = if rebuilds_fk_parents {
        let enabled = conn
            .query_row("PRAGMA foreign_keys;", [], |row| row.get(0))
            .unwrap_or(0);
        if enabled != 0 {
            conn.execute_batch("PRAGMA foreign_keys = OFF;")
                .map_err(|err| CoreError::IoError {
                    operation: format!("disable_fk_migration_v{version}"),
                    message: err.to_string(),
                })?;
        }
        enabled
    } else {
        0
    };

    let applied_at = now_utc_iso8601();
    let result = (|| -> Result<(), CoreError> {
        let tx = conn.transaction().map_err(|err| CoreError::IoError {
            operation: format!("begin_migration_v{version}"),
            message: err.to_string(),
        })?;

        tx.execute_batch(sql).map_err(|err| CoreError::IoError {
            operation: format!("execute_migration_v{version}"),
            message: err.to_string(),
        })?;

        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3);",
            rusqlite::params![version, name, applied_at],
        )
        .map_err(|err| CoreError::IoError {
            operation: format!("record_migration_v{version}"),
            message: err.to_string(),
        })?;

        tx.pragma_update(None, "user_version", version)
            .map_err(|err| CoreError::IoError {
                operation: format!("bump_user_version_v{version}"),
                message: err.to_string(),
            })?;

        tx.commit().map_err(|err| CoreError::IoError {
            operation: format!("commit_migration_v{version}"),
            message: err.to_string(),
        })?;
        Ok(())
    })();

    if rebuilds_fk_parents && prev_fk_enabled != 0 {
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    }

    result
}

fn verify_required_tables(
    conn: &Connection,
    db_display: &str,
    version: u32,
) -> Result<(), CoreError> {
    let required: &[&str] = if version >= 6 {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
            "index_jobs",
            "file_path_history",
            "vector_index_meta",
            "embeddings",
            "embedding_cache",
            "pending_previews",
            "module_index_meta",
            "modules",
            "commit_modules",
            "clusters",
            "cluster_members",
        ]
    } else if version >= 5 {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
            "index_jobs",
            "file_path_history",
            "vector_index_meta",
            "embeddings",
            "embedding_cache",
            "pending_previews",
        ]
    } else if version >= 4 {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
            "index_jobs",
            "file_path_history",
            "vector_index_meta",
            "embeddings",
            "embedding_cache",
        ]
    } else if version >= 3 {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
            "index_jobs",
            "file_path_history",
        ]
    } else if version >= 2 {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
            "index_jobs",
        ]
    } else {
        &[
            "schema_migrations",
            "repositories",
            "commits",
            "files",
            "commit_files",
        ]
    };

    for table in required {
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1;",
                [table],
                |row| row.get(0),
            )
            .map_err(|err| map_sqlite_corrupt_or_io(&err, db_display, "verify_table"))?;
        if !exists {
            return Err(CoreError::IndexCorrupted {
                db_path: db_display.to_owned(),
                reason: format!("Falta la tabla esperada '{table}' para esquema v{version}."),
            });
        }
    }

    Ok(())
}

/// Maps SQLite header/file corruption errors to [`CoreError::IndexCorrupted`].
#[must_use]
pub fn map_sqlite_corrupt_or_io(
    err: &rusqlite::Error,
    db_display: &str,
    operation: &str,
) -> CoreError {
    if is_corruption_sqlite_error(err) {
        return CoreError::IndexCorrupted {
            db_path: db_display.to_owned(),
            reason: err.to_string(),
        };
    }

    CoreError::IoError {
        operation: operation.to_owned(),
        message: err.to_string(),
    }
}

fn is_corruption_sqlite_error(err: &rusqlite::Error) -> bool {
    match err {
        rusqlite::Error::SqliteFailure(ffi_err, _) => matches!(
            ffi_err.code,
            rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
        ),
        _ => false,
    }
}
