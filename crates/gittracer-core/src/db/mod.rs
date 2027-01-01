pub mod migrations;
pub mod module_repo;
pub mod preview_repo;
pub mod queries;
pub mod vector_repo;

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::error::{map_io_error, CoreError};
use crate::model::{IndexJobInfo, IndexJobStatus, IndexMode};
use crate::normalize::{derive_lineage_file_id, host_path_to_string};

use self::migrations::{inspect_schema_version, map_sqlite_corrupt_or_io, migrate_to_latest};

/// Parsed commit record ready for idempotent persistence into `commits`.
#[derive(Debug, Clone)]
pub struct CommitWriteRecord {
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    pub authored_at_utc: String,
    pub message_subject: String,
    pub message_body: String,
    pub parent_hashes: Vec<String>,
    pub is_merge: bool,
    pub files: Vec<CommitFileWriteRecord>,
}

/// Parsed file change record ready for idempotent persistence into `files`, `file_path_history`,
/// and `commit_files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFileWriteRecord {
    pub path: String,
    pub old_path: Option<String>,
    pub change_type: &'static str,
    pub diff_summary: Option<String>,
}

/// Summary read in strictly read-only mode from `index.db`.
#[derive(Debug, Clone)]
pub struct DbIndexSummary {
    pub schema_version: u32,
    pub last_indexed_commit: Option<String>,
    pub indexed_commits_count: u64,
    pub indexed_files_count: u64,
    pub active_job: Option<IndexJobInfo>,
    pub last_job: Option<IndexJobInfo>,
}

/// Opens `index.db` in strictly read-only mode if it exists, without creating directories or files,
/// and without executing `VACUUM` or `ANALYZE`.
pub fn open_read_only_if_exists(db_path: &Path) -> Result<Option<(Connection, u32)>, CoreError> {
    let db_display = host_path_to_string(db_path);
    match fs::symlink_metadata(db_path) {
        Ok(meta) => {
            if !meta.is_file() {
                return Err(CoreError::IndexCorrupted {
                    db_path: db_display,
                    reason: "La ruta de la base del índice existe pero no es un archivo regular."
                        .to_owned(),
                });
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(map_io_error(&err, db_path, "inspect_index_db")),
    }

    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "open_index_db_readonly"))?;

    conn.busy_timeout(Duration::from_millis(2000))
        .map_err(|err| map_sqlite_corrupt_or_io(&err, &db_display, "set_busy_timeout"))?;

    let version = inspect_schema_version(&conn, db_path)?;
    Ok(Some((conn, version)))
}

/// Opens `index.db` for read/write operations, applies forward-only migrations, and configures WAL.
/// Never executes `VACUUM` or `ANALYZE`. When `recreate_if_corrupted` is true (explicit `--full`),
/// a corrupted SQLite file is removed and recreated cleanly; `UnsupportedSchemaVersion` is never overwritten.
pub fn open_read_write_and_migrate(
    db_path: &Path,
    recreate_if_corrupted: bool,
) -> Result<(Connection, u32), CoreError> {
    let db_display = host_path_to_string(db_path);
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| map_io_error(&err, parent, "create_index_db_dir"))?;
    }

    if db_path.exists() {
        match open_connection_rw(db_path, &db_display) {
            Ok(mut conn) => match migrate_to_latest(&mut conn, db_path) {
                Ok(version) => return Ok((conn, version)),
                Err(CoreError::IndexCorrupted { .. }) if recreate_if_corrupted => {
                    drop(conn);
                    remove_sqlite_file_and_sidecars(db_path)?;
                }
                Err(err) => return Err(err),
            },
            Err(CoreError::IndexCorrupted { .. }) if recreate_if_corrupted => {
                remove_sqlite_file_and_sidecars(db_path)?;
            }
            Err(err) => return Err(err),
        }
    }

    let mut conn = open_connection_rw(db_path, &db_display)?;
    let version = migrate_to_latest(&mut conn, db_path)?;
    Ok((conn, version))
}

fn open_connection_rw(db_path: &Path, db_display: &str) -> Result<Connection, CoreError> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| map_sqlite_corrupt_or_io(&err, db_display, "open_index_db_rw"))?;

    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(|err| map_sqlite_corrupt_or_io(&err, db_display, "set_busy_timeout"))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
    )
    .map_err(|err| map_sqlite_corrupt_or_io(&err, db_display, "configure_sqlite_pragmas"))?;

    Ok(conn)
}

fn remove_sqlite_file_and_sidecars(db_path: &Path) -> Result<(), CoreError> {
    let raw = db_path.to_string_lossy().into_owned();
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let candidate = Path::new(&format!("{raw}{suffix}")).to_path_buf();
        match fs::remove_file(&candidate) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(map_io_error(&err, &candidate, "remove_corrupted_db")),
        }
    }
    Ok(())
}

/// Ensures a `repositories` row exists for `repo_id` without overwriting `created_at` or `last_indexed_commit`.
pub fn ensure_repository_row(
    conn: &Connection,
    repo_id: &str,
    root_path: &str,
    created_at_utc: &str,
    schema_version: u32,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version)
        VALUES (?1, ?2, ?3, NULL, ?4)
        ON CONFLICT(id) DO UPDATE SET
            root_path = excluded.root_path,
            index_version = excluded.index_version;
        "#,
        params![repo_id, root_path, created_at_utc, schema_version],
    )
    .map_err(|err| CoreError::IoError {
        operation: "upsert_repository".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Reads repository index summary in read-only mode.
pub fn read_db_summary(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
) -> Result<DbIndexSummary, CoreError> {
    let last_indexed_commit: Option<String> = conn
        .query_row(
            "SELECT last_indexed_commit FROM repositories WHERE id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "read_last_indexed_commit".to_owned(),
            message: err.to_string(),
        })?
        .flatten();

    let indexed_commits_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM commits WHERE repo_id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::IoError {
            operation: "count_indexed_commits".to_owned(),
            message: err.to_string(),
        })?;

    let indexed_files_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM files WHERE repo_id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::IoError {
            operation: "count_indexed_files".to_owned(),
            message: err.to_string(),
        })?;

    let (active_job, last_job) = if schema_version >= 2 {
        let active = query_latest_job_with_filter(conn, repo_id, Some("running"))?;
        let latest = query_latest_job_with_filter(conn, repo_id, None)?;
        (active, latest)
    } else {
        (None, None)
    };

    Ok(DbIndexSummary {
        schema_version,
        last_indexed_commit,
        indexed_commits_count: u64::try_from(indexed_commits_count).unwrap_or(0),
        indexed_files_count: u64::try_from(indexed_files_count).unwrap_or(0),
        active_job,
        last_job,
    })
}

/// Marks orphaned `running` rows from dead processes as `failed` when no live worker holds this repo.
pub fn recover_orphaned_running_jobs(
    conn: &Connection,
    repo_id: &str,
    finished_at_utc: &str,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        UPDATE index_jobs
        SET status = 'failed',
            error = 'El proceso anterior finalizó antes de completar la indexación.',
            finished_at = ?2
        WHERE repo_id = ?1 AND status = 'running';
        "#,
        params![repo_id, finished_at_utc],
    )
    .map_err(|err| CoreError::IoError {
        operation: "recover_orphaned_jobs".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Inserts a new `running` job row in `index_jobs`.
pub fn insert_job_running(conn: &Connection, job: &IndexJobInfo) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO index_jobs (
            job_id, repo_id, mode, status, processed_commits, total_commits, progress, error, started_at, finished_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10);
        "#,
        params![
            job.job_id,
            job.repo_id,
            mode_to_str(job.mode),
            job_status_to_str(job.status),
            i64::try_from(job.processed_commits).unwrap_or(i64::MAX),
            job.total_commits.map(|v| i64::try_from(v).unwrap_or(i64::MAX)),
            job.progress,
            job.error,
            job.started_at_utc,
            job.finished_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "insert_index_job".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Updates progress counters of a running job in `index_jobs`.
pub fn update_job_progress(
    conn: &Connection,
    job_id: &str,
    processed_commits: u64,
    total_commits: Option<u64>,
) -> Result<(), CoreError> {
    let progress = compute_progress(processed_commits, total_commits, false);
    conn.execute(
        r#"
        UPDATE index_jobs
        SET processed_commits = ?2,
            total_commits = ?3,
            progress = ?4
        WHERE job_id = ?1;
        "#,
        params![
            job_id,
            i64::try_from(processed_commits).unwrap_or(i64::MAX),
            total_commits.map(|v| i64::try_from(v).unwrap_or(i64::MAX)),
            progress,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "update_job_progress".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Marks a job as `failed` or `cancelled` without advancing `last_indexed_commit`.
pub fn finish_job_failed(
    conn: &Connection,
    job_id: &str,
    status: IndexJobStatus,
    processed_commits: u64,
    total_commits: Option<u64>,
    error_message: &str,
    finished_at_utc: &str,
) -> Result<(), CoreError> {
    let progress = compute_progress(processed_commits, total_commits, false);
    conn.execute(
        r#"
        UPDATE index_jobs
        SET status = ?2,
            processed_commits = ?3,
            total_commits = ?4,
            progress = ?5,
            error = ?6,
            finished_at = ?7
        WHERE job_id = ?1;
        "#,
        params![
            job_id,
            job_status_to_str(status),
            i64::try_from(processed_commits).unwrap_or(i64::MAX),
            total_commits.map(|v| i64::try_from(v).unwrap_or(i64::MAX)),
            progress,
            error_message,
            finished_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "finish_job_failed".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Persists a chunk of walked commits idempotently inside a transaction and updates `index_jobs` progress.
/// Does NOT update `repositories.last_indexed_commit`.
pub fn upsert_commit_chunk(
    conn: &mut Connection,
    repo_id: &str,
    job_id: &str,
    chunk: &[CommitWriteRecord],
    processed_so_far: u64,
    total_commits: u64,
) -> Result<(), CoreError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::IoError {
            operation: "begin_commit_chunk".to_owned(),
            message: err.to_string(),
        })?;

    upsert_commits_in_tx(&tx, repo_id, chunk, true)?;

    let progress = compute_progress(processed_so_far, Some(total_commits), false);
    tx.execute(
        r#"
        UPDATE index_jobs
        SET processed_commits = ?2,
            total_commits = ?3,
            progress = ?4
        WHERE job_id = ?1;
        "#,
        params![
            job_id,
            i64::try_from(processed_so_far).unwrap_or(i64::MAX),
            i64::try_from(total_commits).unwrap_or(i64::MAX),
            progress,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "update_chunk_progress".to_owned(),
        message: err.to_string(),
    })?;

    tx.commit().map_err(|err| CoreError::IoError {
        operation: "commit_chunk".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Parameters for atomically finalizing a completed indexing job.
pub struct FinalizeIndexJobParams<'a> {
    pub repo_id: &'a str,
    pub job_id: &'a str,
    pub mode: IndexMode,
    pub valid_hashes_in_full: Option<&'a HashSet<String>>,
    pub target_head_commit: Option<&'a str>,
    pub processed_commits: u64,
    pub total_commits: u64,
    pub finished_at_utc: &'a str,
}

/// Finalizes a successful indexing job atomically: prunes obsolete commits in `Full` mode,
/// advances `repositories.last_indexed_commit`, and marks the job `completed`.
pub fn finalize_index_job_success(
    conn: &mut Connection,
    params: &FinalizeIndexJobParams<'_>,
) -> Result<(), CoreError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::IoError {
            operation: "begin_finalize_job".to_owned(),
            message: err.to_string(),
        })?;

    if params.mode == IndexMode::Full {
        if let Some(valid_set) = params.valid_hashes_in_full {
            prune_stale_commits_in_tx(&tx, params.repo_id, valid_set)?;
        }
    }

    tx.execute(
        "UPDATE repositories SET last_indexed_commit = ?2 WHERE id = ?1;",
        rusqlite::params![params.repo_id, params.target_head_commit],
    )
    .map_err(|err| CoreError::IoError {
        operation: "update_last_indexed_commit".to_owned(),
        message: err.to_string(),
    })?;

    tx.execute(
        r#"
        UPDATE index_jobs
        SET status = 'completed',
            processed_commits = ?2,
            total_commits = ?3,
            progress = 1.0,
            error = NULL,
            finished_at = ?4
        WHERE job_id = ?1;
        "#,
        rusqlite::params![
            params.job_id,
            i64::try_from(params.processed_commits).unwrap_or(i64::MAX),
            i64::try_from(params.total_commits).unwrap_or(i64::MAX),
            params.finished_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "complete_index_job".to_owned(),
        message: err.to_string(),
    })?;

    tx.commit().map_err(|err| CoreError::IoError {
        operation: "commit_finalize_job".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Atomically replaces the repository's indexed commits, files, path intervals, and commit-file
/// entries in a single IMMEDIATE transaction and advances `last_indexed_commit`.
/// When `mark_completed` is `false`, `index_jobs.status` stays `running` so a subsequent resilient
/// embedding phase can finish before the job is marked `completed`.
pub fn replace_full_index_and_complete(
    conn: &mut Connection,
    params: &FinalizeIndexJobParams<'_>,
    commits: &[CommitWriteRecord],
) -> Result<(), CoreError> {
    replace_full_index_with_status(conn, params, commits, true)
}

/// Replaces the relational index atomically while leaving the job `running` until post-phases finish.
pub fn replace_full_index_keep_running(
    conn: &mut Connection,
    params: &FinalizeIndexJobParams<'_>,
    commits: &[CommitWriteRecord],
) -> Result<(), CoreError> {
    replace_full_index_with_status(conn, params, commits, false)
}

fn replace_full_index_with_status(
    conn: &mut Connection,
    params: &FinalizeIndexJobParams<'_>,
    commits: &[CommitWriteRecord],
    mark_completed: bool,
) -> Result<(), CoreError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::IoError {
            operation: "begin_replace_full_index".to_owned(),
            message: err.to_string(),
        })?;

    tx.execute(
        "DELETE FROM file_path_history WHERE repo_id = ?1;",
        [params.repo_id],
    )
    .map_err(|err| CoreError::IoError {
        operation: "clear_file_path_history".to_owned(),
        message: err.to_string(),
    })?;

    tx.execute(
        "DELETE FROM commit_files WHERE commit_hash IN (SELECT hash FROM commits WHERE repo_id = ?1);",
        [params.repo_id],
    )
    .map_err(|err| CoreError::IoError {
        operation: "clear_commit_files".to_owned(),
        message: err.to_string(),
    })?;

    tx.execute("DELETE FROM files WHERE repo_id = ?1;", [params.repo_id])
        .map_err(|err| CoreError::IoError {
            operation: "clear_files".to_owned(),
            message: err.to_string(),
        })?;

    tx.execute("DELETE FROM commits WHERE repo_id = ?1;", [params.repo_id])
        .map_err(|err| CoreError::IoError {
            operation: "clear_commits".to_owned(),
            message: err.to_string(),
        })?;

    upsert_commits_in_tx(&tx, params.repo_id, commits, false)?;

    tx.execute(
        "UPDATE repositories SET last_indexed_commit = ?2 WHERE id = ?1;",
        rusqlite::params![params.repo_id, params.target_head_commit],
    )
    .map_err(|err| CoreError::IoError {
        operation: "update_last_indexed_commit".to_owned(),
        message: err.to_string(),
    })?;

    if mark_completed {
        tx.execute(
            r#"
            UPDATE index_jobs
            SET status = 'completed',
                processed_commits = ?2,
                total_commits = ?3,
                progress = 1.0,
                error = NULL,
                finished_at = ?4
            WHERE job_id = ?1;
            "#,
            rusqlite::params![
                params.job_id,
                i64::try_from(params.processed_commits).unwrap_or(i64::MAX),
                i64::try_from(params.total_commits).unwrap_or(i64::MAX),
                params.finished_at_utc,
            ],
        )
        .map_err(|err| CoreError::IoError {
            operation: "complete_index_job".to_owned(),
            message: err.to_string(),
        })?;
    } else {
        tx.execute(
            r#"
            UPDATE index_jobs
            SET processed_commits = ?2,
                total_commits = ?3,
                progress = 0.9
            WHERE job_id = ?1;
            "#,
            rusqlite::params![
                params.job_id,
                i64::try_from(params.processed_commits).unwrap_or(i64::MAX),
                i64::try_from(params.total_commits).unwrap_or(i64::MAX),
            ],
        )
        .map_err(|err| CoreError::IoError {
            operation: "update_index_job_before_vectors".to_owned(),
            message: err.to_string(),
        })?;
    }

    tx.commit().map_err(|err| CoreError::IoError {
        operation: "commit_replace_full_index".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Marks a running index job as `completed` after post-relational phases (e.g. embeddings) finish.
pub fn mark_job_completed(
    conn: &Connection,
    job_id: &str,
    processed_commits: u64,
    total_commits: u64,
    finished_at_utc: &str,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        UPDATE index_jobs
        SET status = 'completed',
            processed_commits = ?2,
            total_commits = ?3,
            progress = 1.0,
            error = NULL,
            finished_at = ?4
        WHERE job_id = ?1;
        "#,
        rusqlite::params![
            job_id,
            i64::try_from(processed_commits).unwrap_or(i64::MAX),
            i64::try_from(total_commits).unwrap_or(i64::MAX),
            finished_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "mark_job_completed".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Advances `repositories.last_indexed_commit` without changing `index_jobs.status`.
pub fn set_last_indexed_commit(
    conn: &Connection,
    repo_id: &str,
    target_head_commit: Option<&str>,
) -> Result<(), CoreError> {
    conn.execute(
        "UPDATE repositories SET last_indexed_commit = ?2 WHERE id = ?1;",
        rusqlite::params![repo_id, target_head_commit],
    )
    .map_err(|err| CoreError::IoError {
        operation: "set_last_indexed_commit".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

fn upsert_commits_in_tx(
    tx: &rusqlite::Transaction<'_>,
    repo_id: &str,
    chunk: &[CommitWriteRecord],
    skip_existing: bool,
) -> Result<(), CoreError> {
    let mut exists_stmt = tx
        .prepare_cached("SELECT 1 FROM commits WHERE repo_id = ?1 AND hash = ?2;")
        .map_err(|err| CoreError::IoError {
            operation: "prepare_commit_exists".to_owned(),
            message: err.to_string(),
        })?;

    let mut commit_stmt = tx
        .prepare_cached(
            r#"
            INSERT INTO commits (
                repo_id, hash, author_name, author_email, authored_at,
                message_subject, message_body, parent_hashes_json, is_merge
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(hash) DO UPDATE SET
                author_name = excluded.author_name,
                author_email = excluded.author_email,
                authored_at = excluded.authored_at,
                message_subject = excluded.message_subject,
                message_body = excluded.message_body,
                parent_hashes_json = excluded.parent_hashes_json,
                is_merge = excluded.is_merge;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_upsert_commit".to_owned(),
            message: err.to_string(),
        })?;

    let mut find_active_stmt = tx
        .prepare_cached(
            r#"
            SELECT file_id FROM files
            WHERE repo_id = ?1 AND current_path = ?2 AND is_deleted = 0
            LIMIT 1;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_find_active_file".to_owned(),
            message: err.to_string(),
        })?;

    let mut insert_file_stmt = tx
        .prepare_cached(
            r#"
            INSERT INTO files (
                file_id, repo_id, current_path, first_seen_commit, last_seen_commit, is_deleted
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6);
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_insert_file".to_owned(),
            message: err.to_string(),
        })?;

    let mut mark_deleted_stmt = tx
        .prepare_cached(
            r#"
            UPDATE files
            SET is_deleted = 1,
                last_seen_commit = ?2
            WHERE file_id = ?1;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_mark_file_deleted".to_owned(),
            message: err.to_string(),
        })?;

    let mut activate_renamed_stmt = tx
        .prepare_cached(
            r#"
            UPDATE files
            SET current_path = ?2,
                last_seen_commit = ?3,
                is_deleted = 0
            WHERE file_id = ?1;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_activate_renamed_file".to_owned(),
            message: err.to_string(),
        })?;

    let mut touch_file_stmt = tx
        .prepare_cached(
            r#"
            UPDATE files
            SET last_seen_commit = ?2
            WHERE file_id = ?1;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_touch_file".to_owned(),
            message: err.to_string(),
        })?;

    let mut close_interval_stmt = tx
        .prepare_cached(
            r#"
            UPDATE file_path_history
            SET end_commit = ?3
            WHERE file_id = ?1 AND path = ?2 AND end_commit IS NULL;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_close_interval".to_owned(),
            message: err.to_string(),
        })?;

    let mut open_interval_stmt = tx
        .prepare_cached(
            r#"
            INSERT INTO file_path_history (repo_id, file_id, path, start_commit, end_commit)
            VALUES (?1, ?2, ?3, ?4, ?5);
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_open_interval".to_owned(),
            message: err.to_string(),
        })?;

    let mut commit_file_stmt = tx
        .prepare_cached(
            r#"
            INSERT INTO commit_files (
                commit_hash, file_id, path_at_commit, old_path_at_commit, change_type, diff_summary
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(commit_hash, path_at_commit) DO UPDATE SET
                file_id = excluded.file_id,
                old_path_at_commit = excluded.old_path_at_commit,
                change_type = excluded.change_type,
                diff_summary = excluded.diff_summary;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_upsert_commit_file".to_owned(),
            message: err.to_string(),
        })?;

    for commit in chunk {
        if skip_existing {
            let already_exists: Option<i64> = exists_stmt
                .query_row(params![repo_id, commit.hash], |row| row.get(0))
                .optional()
                .map_err(|err| CoreError::IoError {
                    operation: "check_commit_exists".to_owned(),
                    message: err.to_string(),
                })?;
            if already_exists.is_some() {
                continue;
            }
        }

        let parents_json =
            serde_json::to_string(&commit.parent_hashes).map_err(|err| CoreError::IoError {
                operation: "serialize_parent_hashes".to_owned(),
                message: err.to_string(),
            })?;
        let is_merge_int: i64 = i64::from(commit.is_merge);

        commit_stmt
            .execute(params![
                repo_id,
                commit.hash,
                commit.author_name,
                commit.author_email,
                commit.authored_at_utc,
                commit.message_subject,
                commit.message_body,
                parents_json,
                is_merge_int,
            ])
            .map_err(|err| CoreError::IoError {
                operation: "execute_upsert_commit".to_owned(),
                message: err.to_string(),
            })?;

        // Phase 1: snapshot active file_ids before mutating `files` so simultaneous swaps
        // (`A -> B` and `B -> A` in the same commit) never collide or lose identity.
        let mut resolved_ids: Vec<Option<String>> = Vec::with_capacity(commit.files.len());
        for file in &commit.files {
            let lookup_path = if file.change_type == "rename" {
                file.old_path.as_deref().unwrap_or(file.path.as_str())
            } else {
                file.path.as_str()
            };
            let existing: Option<String> = find_active_stmt
                .query_row(params![repo_id, lookup_path], |row| row.get(0))
                .optional()
                .map_err(|err| CoreError::IoError {
                    operation: "find_active_file".to_owned(),
                    message: err.to_string(),
                })?;
            resolved_ids.push(existing);
        }

        // Phase 2: release old paths for `del` and `rename` entries first.
        for (file, resolved) in commit.files.iter().zip(resolved_ids.iter()) {
            if file.change_type == "del" {
                if let Some(ref fid) = resolved {
                    mark_deleted_stmt
                        .execute(params![fid, commit.hash])
                        .map_err(|err| CoreError::IoError {
                            operation: "mark_file_deleted".to_owned(),
                            message: err.to_string(),
                        })?;
                    close_interval_stmt
                        .execute(params![fid, file.path, commit.hash])
                        .map_err(|err| CoreError::IoError {
                            operation: "close_deleted_interval".to_owned(),
                            message: err.to_string(),
                        })?;
                }
            } else if file.change_type == "rename" {
                if let (Some(ref fid), Some(ref old_path)) = (resolved, &file.old_path) {
                    mark_deleted_stmt
                        .execute(params![fid, commit.hash])
                        .map_err(|err| CoreError::IoError {
                            operation: "release_renamed_file_path".to_owned(),
                            message: err.to_string(),
                        })?;
                    close_interval_stmt
                        .execute(params![fid, old_path, commit.hash])
                        .map_err(|err| CoreError::IoError {
                            operation: "close_renamed_interval".to_owned(),
                            message: err.to_string(),
                        })?;
                }
            }
        }

        // Phase 3: apply renames, additions, modifications, and persist `commit_files`.
        for (file, resolved) in commit.files.iter().zip(resolved_ids.iter()) {
            let final_file_id: String = match file.change_type {
                "rename" => {
                    let fid = if let Some(ref existing_fid) = resolved {
                        activate_renamed_stmt
                            .execute(params![existing_fid, file.path, commit.hash])
                            .map_err(|err| CoreError::IoError {
                                operation: "activate_renamed_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        existing_fid.clone()
                    } else {
                        let new_fid = derive_lineage_file_id(repo_id, &commit.hash, &file.path);
                        insert_file_stmt
                            .execute(params![
                                new_fid,
                                repo_id,
                                file.path,
                                commit.hash,
                                commit.hash,
                                0_i64,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "insert_orphan_renamed_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        new_fid
                    };

                    open_interval_stmt
                        .execute(params![
                            repo_id,
                            fid,
                            file.path,
                            commit.hash,
                            Option::<String>::None,
                        ])
                        .map_err(|err| CoreError::IoError {
                            operation: "open_renamed_interval".to_owned(),
                            message: err.to_string(),
                        })?;
                    fid
                }
                "add" => {
                    // On merge commits diffed against parents[0], a file added on the merged side
                    // branch may already be active in `files`; reuse its active lineage when live.
                    if let Some(ref existing_fid) = resolved {
                        touch_file_stmt
                            .execute(params![existing_fid, commit.hash])
                            .map_err(|err| CoreError::IoError {
                                operation: "touch_merged_added_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        existing_fid.clone()
                    } else {
                        let new_fid = derive_lineage_file_id(repo_id, &commit.hash, &file.path);
                        insert_file_stmt
                            .execute(params![
                                new_fid,
                                repo_id,
                                file.path,
                                commit.hash,
                                commit.hash,
                                0_i64,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "insert_added_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        open_interval_stmt
                            .execute(params![
                                repo_id,
                                new_fid,
                                file.path,
                                commit.hash,
                                Option::<String>::None,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "open_added_interval".to_owned(),
                                message: err.to_string(),
                            })?;
                        new_fid
                    }
                }
                "del" => {
                    if let Some(ref existing_fid) = resolved {
                        existing_fid.clone()
                    } else {
                        let new_fid = derive_lineage_file_id(repo_id, &commit.hash, &file.path);
                        insert_file_stmt
                            .execute(params![
                                new_fid,
                                repo_id,
                                file.path,
                                commit.hash,
                                commit.hash,
                                1_i64,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "insert_tombstone_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        open_interval_stmt
                            .execute(params![
                                repo_id,
                                new_fid,
                                file.path,
                                commit.hash,
                                commit.hash,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "open_tombstone_interval".to_owned(),
                                message: err.to_string(),
                            })?;
                        new_fid
                    }
                }
                _ => {
                    if let Some(ref existing_fid) = resolved {
                        touch_file_stmt
                            .execute(params![existing_fid, commit.hash])
                            .map_err(|err| CoreError::IoError {
                                operation: "touch_modified_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        existing_fid.clone()
                    } else {
                        let new_fid = derive_lineage_file_id(repo_id, &commit.hash, &file.path);
                        insert_file_stmt
                            .execute(params![
                                new_fid,
                                repo_id,
                                file.path,
                                commit.hash,
                                commit.hash,
                                0_i64,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "insert_modified_missing_file".to_owned(),
                                message: err.to_string(),
                            })?;
                        open_interval_stmt
                            .execute(params![
                                repo_id,
                                new_fid,
                                file.path,
                                commit.hash,
                                Option::<String>::None,
                            ])
                            .map_err(|err| CoreError::IoError {
                                operation: "open_modified_missing_interval".to_owned(),
                                message: err.to_string(),
                            })?;
                        new_fid
                    }
                }
            };

            let old_path_col = if file.change_type == "rename" {
                file.old_path.as_deref()
            } else {
                None
            };

            commit_file_stmt
                .execute(params![
                    commit.hash,
                    final_file_id,
                    file.path,
                    old_path_col,
                    file.change_type,
                    file.diff_summary
                ])
                .map_err(|err| CoreError::IoError {
                    operation: "execute_upsert_commit_file".to_owned(),
                    message: err.to_string(),
                })?;
        }
    }

    Ok(())
}

fn prune_stale_commits_in_tx(
    tx: &rusqlite::Transaction<'_>,
    repo_id: &str,
    valid_hashes: &HashSet<String>,
) -> Result<(), CoreError> {
    let existing_hashes: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT hash FROM commits WHERE repo_id = ?1;")
            .map_err(|err| CoreError::IoError {
                operation: "list_existing_commits".to_owned(),
                message: err.to_string(),
            })?;
        let rows = stmt
            .query_map([repo_id], |row| row.get::<_, String>(0))
            .map_err(|err| CoreError::IoError {
                operation: "query_existing_commits".to_owned(),
                message: err.to_string(),
            })?;
        let mut collected = Vec::new();
        for row in rows {
            collected.push(row.map_err(|err| CoreError::IoError {
                operation: "read_existing_commit_hash".to_owned(),
                message: err.to_string(),
            })?);
        }
        collected
    };

    for old_hash in existing_hashes {
        if !valid_hashes.contains(&old_hash) {
            tx.execute(
                "DELETE FROM commits WHERE repo_id = ?1 AND hash = ?2;",
                params![repo_id, old_hash],
            )
            .map_err(|err| CoreError::IoError {
                operation: "delete_stale_commit".to_owned(),
                message: err.to_string(),
            })?;
        }
    }

    tx.execute(
        r#"
        DELETE FROM files
        WHERE repo_id = ?1
          AND file_id NOT IN (SELECT DISTINCT file_id FROM commit_files);
        "#,
        [repo_id],
    )
    .map_err(|err| CoreError::IoError {
        operation: "prune_orphan_files".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Queries a single job by `(repo_id, job_id)` from `index_jobs`.
pub fn get_job_by_id(
    conn: &Connection,
    repo_id: &str,
    job_id: &str,
) -> Result<Option<IndexJobInfo>, CoreError> {
    conn.query_row(
        r#"
        SELECT job_id, repo_id, mode, status, processed_commits, total_commits, progress, error, started_at, finished_at
        FROM index_jobs
        WHERE repo_id = ?1 AND job_id = ?2;
        "#,
        params![repo_id, job_id],
        map_job_row,
    )
    .optional()
    .map_err(|err| CoreError::IoError {
        operation: "get_index_job".to_owned(),
        message: err.to_string(),
    })
}

fn query_latest_job_with_filter(
    conn: &Connection,
    repo_id: &str,
    status_filter: Option<&str>,
) -> Result<Option<IndexJobInfo>, CoreError> {
    if let Some(status) = status_filter {
        conn.query_row(
            r#"
            SELECT job_id, repo_id, mode, status, processed_commits, total_commits, progress, error, started_at, finished_at
            FROM index_jobs
            WHERE repo_id = ?1 AND status = ?2
            ORDER BY rowid DESC
            LIMIT 1;
            "#,
            params![repo_id, status],
            map_job_row,
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "query_active_index_job".to_owned(),
            message: err.to_string(),
        })
    } else {
        conn.query_row(
            r#"
            SELECT job_id, repo_id, mode, status, processed_commits, total_commits, progress, error, started_at, finished_at
            FROM index_jobs
            WHERE repo_id = ?1
            ORDER BY rowid DESC
            LIMIT 1;
            "#,
            [repo_id],
            map_job_row,
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "query_latest_index_job".to_owned(),
            message: err.to_string(),
        })
    }
}

fn map_job_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<IndexJobInfo> {
    let mode_raw: String = row.get(2)?;
    let status_raw: String = row.get(3)?;
    let processed_raw: i64 = row.get(4)?;
    let total_raw: Option<i64> = row.get(5)?;
    let progress: f64 = row.get(6)?;

    let mode = match mode_raw.as_str() {
        "full" => IndexMode::Full,
        _ => IndexMode::Incremental,
    };
    let status = match status_raw.as_str() {
        "running" => IndexJobStatus::Running,
        "completed" => IndexJobStatus::Completed,
        "cancelled" => IndexJobStatus::Cancelled,
        _ => IndexJobStatus::Failed,
    };

    Ok(IndexJobInfo {
        job_id: row.get(0)?,
        repo_id: row.get(1)?,
        mode,
        status,
        processed_commits: u64::try_from(processed_raw).unwrap_or(0),
        total_commits: total_raw.and_then(|v| u64::try_from(v).ok()),
        progress,
        error: row.get(7)?,
        started_at_utc: row.get(8)?,
        finished_at_utc: row.get(9)?,
    })
}

fn compute_progress(processed: u64, total: Option<u64>, completed: bool) -> f64 {
    if completed {
        return 1.0;
    }
    match total {
        Some(0) => 1.0,
        Some(t) => ((processed as f64) / (t as f64)).clamp(0.0, 1.0),
        None => 0.0,
    }
}

const fn mode_to_str(mode: IndexMode) -> &'static str {
    match mode {
        IndexMode::Full => "full",
        IndexMode::Incremental => "incremental",
    }
}

const fn job_status_to_str(status: IndexJobStatus) -> &'static str {
    match status {
        IndexJobStatus::Running => "running",
        IndexJobStatus::Completed => "completed",
        IndexJobStatus::Failed => "failed",
        IndexJobStatus::Cancelled => "cancelled",
    }
}
