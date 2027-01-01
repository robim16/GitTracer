mod support;

use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use gittracer_core::db::migrations::{inspect_schema_version, CURRENT_SCHEMA_VERSION};
use gittracer_core::db::{open_read_only_if_exists, open_read_write_and_migrate};
use gittracer_core::{
    index_status, open_repo, reindex, wait_for_index_job, CoreError, IndexJobStatus, IndexMode,
    IndexState,
};
use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

static DATA_DIR_ENV_LOCK: Mutex<()> = Mutex::new(());

struct ScopedDataDir {
    _guard: MutexGuard<'static, ()>,
    _temp_dir: TempDir,
    prev: Option<std::ffi::OsString>,
}

impl ScopedDataDir {
    fn new() -> Self {
        let guard = DATA_DIR_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let temp_dir = TempDir::new().expect("create isolated data temp dir");
        let prev = std::env::var_os("GITTRACER_DATA_DIR");
        std::env::set_var("GITTRACER_DATA_DIR", temp_dir.path());
        Self {
            _guard: guard,
            _temp_dir: temp_dir,
            prev,
        }
    }
}

impl Drop for ScopedDataDir {
    fn drop(&mut self) {
        match &self.prev {
            Some(val) => std::env::set_var("GITTRACER_DATA_DIR", val),
            None => std::env::remove_var("GITTRACER_DATA_DIR"),
        }
    }
}

#[test]
fn forward_only_migration_from_v1_preserves_existing_records_and_upgrades_to_v2() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let handle = open_repo(&fixture.repo_path).expect("open fixture");
    let db_path = Path::new(&handle.data_dir).join("index.db");

    // Seed a real v1 SQLite database containing commit[0] and notes.txt
    support::create_legacy_v1_database(
        &db_path,
        &handle.repo_id,
        &handle.canonical_root,
        &fixture.commit_hashes[0],
    );

    // Read-only status must see v1 as behind without mutating or migrating it on disk
    let status_before = index_status(&fixture.repo_path).expect("status on v1 db");
    assert!(status_before.db_exists);
    assert_eq!(status_before.schema_version, Some(1));
    assert_eq!(status_before.index_state, IndexState::Behind);
    assert_eq!(
        status_before.last_indexed_commit.as_deref(),
        Some(fixture.commit_hashes[0].as_str())
    );
    assert_eq!(status_before.indexed_commits_count, 1);

    // Opening RW / running incremental index must upgrade v1 -> v2 forward-only and keep data
    let job_handle = reindex(&fixture.repo_path, IndexMode::Incremental)
        .expect("incremental index should upgrade v1 -> v2");
    let finished = wait_for_index_job(&fixture.repo_path, &job_handle.job.job_id, None)
        .expect("wait for upgrade job");
    assert_eq!(finished.status, IndexJobStatus::Completed);
    // Only commits[1] and commits[2] should be walked incrementally
    assert_eq!(finished.processed_commits, 2);

    let (ro_conn, upgraded_version) = open_read_only_if_exists(&db_path)
        .expect("open upgraded db")
        .expect("db exists");
    assert_eq!(upgraded_version, CURRENT_SCHEMA_VERSION);

    let migration_rows: i64 = ro_conn
        .query_row("SELECT COUNT(*) FROM schema_migrations;", [], |r| r.get(0))
        .expect("count migrations");
    assert_eq!(migration_rows, i64::from(CURRENT_SCHEMA_VERSION));

    let repo_version: u32 = ro_conn
        .query_row(
            "SELECT index_version FROM repositories WHERE id = ?1;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("read repo index_version");
    assert_eq!(repo_version, CURRENT_SCHEMA_VERSION);

    let commit_count: i64 = ro_conn
        .query_row(
            "SELECT COUNT(*) FROM commits WHERE repo_id = ?1;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("count commits after upgrade");
    assert_eq!(commit_count, 3);
}

#[test]
fn corrupted_sqlite_file_fails_with_index_corrupted_without_overwriting_on_status_or_incremental() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let handle = open_repo(&fixture.repo_path).expect("open fixture");
    let db_path = Path::new(&handle.data_dir).join("index.db");

    let garbage = b"not-a-valid-sqlite-database-header-payload";
    fs::write(&db_path, garbage).expect("write corrupt index.db");

    let status_err = index_status(&fixture.repo_path).expect_err("corrupt db must fail");
    assert!(matches!(status_err, CoreError::IndexCorrupted { .. }));
    assert_eq!(
        fs::read(&db_path).expect("read corrupt bytes"),
        garbage,
        "read-only status must not overwrite corrupted file"
    );

    let incr_err =
        reindex(&fixture.repo_path, IndexMode::Incremental).expect_err("incremental must fail");
    assert!(matches!(incr_err, CoreError::IndexCorrupted { .. }));
    assert_eq!(
        fs::read(&db_path).expect("read corrupt bytes after incremental"),
        garbage,
        "incremental index must not overwrite corrupted file"
    );

    // Explicit --full rebuilds cleanly from corruption
    let full_job = reindex(&fixture.repo_path, IndexMode::Full).expect("full rebuild");
    let finished = wait_for_index_job(&fixture.repo_path, &full_job.job.job_id, None)
        .expect("wait full rebuild");
    assert_eq!(finished.status, IndexJobStatus::Completed);
    let status_ok = index_status(&fixture.repo_path).expect("status after full rebuild");
    assert_eq!(status_ok.index_state, IndexState::Indexed);
    assert_eq!(status_ok.indexed_commits_count, 3);
}

#[test]
fn future_schema_version_fails_with_unsupported_schema_version_without_modifying_file() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let handle = open_repo(&fixture.repo_path).expect("open fixture");
    let db_path = Path::new(&handle.data_dir).join("index.db");

    {
        let (conn, _) = open_read_write_and_migrate(&db_path, false).expect("create db");
        conn.pragma_update(None, "user_version", 999_u32)
            .expect("set future user_version");
    }
    let before_bytes = fs::read(&db_path).expect("read future db bytes");

    let status_err = index_status(&fixture.repo_path).expect_err("future schema must fail");
    assert!(matches!(
        status_err,
        CoreError::UnsupportedSchemaVersion {
            found_version: 999,
            ..
        }
    ));

    let full_err = reindex(&fixture.repo_path, IndexMode::Full)
        .expect_err("full reindex must NOT overwrite a newer schema version");
    assert!(matches!(
        full_err,
        CoreError::UnsupportedSchemaVersion {
            found_version: 999,
            ..
        }
    ));

    let after_bytes = fs::read(&db_path).expect("read future db bytes after errors");
    assert_eq!(before_bytes, after_bytes);
}

#[test]
fn opening_db_for_status_does_not_execute_vacuum_or_analyze_and_leaves_db_intact() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full index");
    let finished = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");
    assert_eq!(finished.status, IndexJobStatus::Completed);

    let status = index_status(&fixture.repo_path).expect("index status");
    let db_path = Path::new(&status.db_path);
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .expect("open readonly");
    let version = inspect_schema_version(&conn, db_path).expect("inspect schema");
    assert_eq!(version, CURRENT_SCHEMA_VERSION);

    // sqlite_stat1 is created by ANALYZE; it must NOT exist in normal operation/open
    let has_stat1: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1';",
            [],
            |r| r.get(0),
        )
        .expect("check sqlite_stat1");
    assert!(
        !has_stat1,
        "ANALYZE must not run in repository open/status hot path"
    );
}
