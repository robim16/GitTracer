use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

use crate::error::CoreError;
use crate::normalize::host_path_to_string;
use crate::time_utc::now_utc_iso8601;

/// Highest SQLite schema version supported by this build of `gittracer-core`.
pub const CURRENT_SCHEMA_VERSION: u32 = 2;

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
    let (name, sql) = match version {
        1 => ("001_initial_core_tables", MIGRATION_V1_SQL),
        2 => ("002_index_jobs_and_indexes", MIGRATION_V2_SQL),
        _ => {
            return Err(CoreError::UnsupportedSchemaVersion {
                db_path: db_display.to_owned(),
                found_version: version,
                max_supported_version: CURRENT_SCHEMA_VERSION,
            });
        }
    };

    let applied_at = now_utc_iso8601();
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
}

fn verify_required_tables(
    conn: &Connection,
    db_display: &str,
    version: u32,
) -> Result<(), CoreError> {
    let required: &[&str] = if version >= 2 {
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
