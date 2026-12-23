mod support;

use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use git2::Repository;
use gittracer_core::db::open_read_only_if_exists;
use gittracer_core::{
    get_index_job, index_status, open_repo, reindex, remove_repo_index, repo_status,
    wait_for_index_job, CoreError, IndexJobStatus, IndexMode, IndexState, StaleReason,
};
use serde_json::Value;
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

    fn root(&self) -> &Path {
        self._temp_dir.path()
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
fn full_and_incremental_indexing_on_simple_linear_are_idempotent_and_keep_git_untouched() {
    let data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let git_before = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));

    // Read-only index_status before indexing must not create directories/files
    let initial = index_status(&fixture.repo_path).expect("initial index_status");
    assert!(!initial.db_exists);
    assert_eq!(initial.index_state, IndexState::NotIndexed);
    assert!(!data_dir.root().join("repos").exists());

    // Incremental before any index must fail with NotIndexed
    let not_indexed = reindex(&fixture.repo_path, IndexMode::Incremental)
        .expect_err("incremental before full must return NotIndexed");
    assert!(matches!(not_indexed, CoreError::NotIndexed { .. }));

    // Full index
    let start = Instant::now();
    let handle = reindex(&fixture.repo_path, IndexMode::Full).expect("start full reindex");
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "reindex must return non-blocking handle promptly"
    );
    let finished =
        wait_for_index_job(&fixture.repo_path, &handle.job.job_id, None).expect("wait full job");
    assert_eq!(finished.status, IndexJobStatus::Completed);
    assert_eq!(finished.processed_commits, 3);
    assert_eq!(finished.total_commits, Some(3));
    assert!((finished.progress - 1.0).abs() < f64::EPSILON);

    let after_full = index_status(&fixture.repo_path).expect("status after full");
    assert!(after_full.db_exists);
    assert_eq!(after_full.index_state, IndexState::Indexed);
    assert_eq!(
        after_full.last_indexed_commit.as_deref(),
        Some(fixture.commit_hashes[2].as_str())
    );
    assert_eq!(after_full.indexed_commits_count, 3);
    assert_eq!(after_full.indexed_files_count, 1);

    // Database must be outside .git
    let db_path = Path::new(&after_full.db_path);
    assert!(db_path.starts_with(data_dir.root()));
    assert!(!db_path.starts_with(&fixture.repo_path));

    // Re-running incremental with no changes is a no-op with 0 duplicates
    let noop_handle =
        reindex(&fixture.repo_path, IndexMode::Incremental).expect("noop incremental");
    let noop_done = wait_for_index_job(&fixture.repo_path, &noop_handle.job.job_id, None)
        .expect("wait noop job");
    assert_eq!(noop_done.status, IndexJobStatus::Completed);
    assert_eq!(noop_done.processed_commits, 0);

    let git_after_full = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    assert_eq!(
        git_before, git_after_full,
        "full indexing must leave .git completely untouched"
    );

    // Append 1 commit and run incremental -> only 1 commit processed, total = 4
    let new_hash = support::append_commit(
        &fixture.repo_path,
        "notes.txt",
        "line 1\nline 2\nline 3\nline 4: incremental\n",
        "feat: append incremental note",
        1_767_520_800,
    );
    let git_before_incr = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    let status_behind = index_status(&fixture.repo_path).expect("status behind");
    assert_eq!(status_behind.index_state, IndexState::Behind);

    let incr_handle =
        reindex(&fixture.repo_path, IndexMode::Incremental).expect("start incremental");
    let incr_done = wait_for_index_job(&fixture.repo_path, &incr_handle.job.job_id, None)
        .expect("wait incremental");
    assert_eq!(incr_done.status, IndexJobStatus::Completed);
    assert_eq!(incr_done.processed_commits, 1);

    let status_final = index_status(&fixture.repo_path).expect("status after incremental");
    assert_eq!(status_final.index_state, IndexState::Indexed);
    assert_eq!(status_final.indexed_commits_count, 4);
    assert_eq!(
        status_final.last_indexed_commit.as_deref(),
        Some(new_hash.as_str())
    );

    // Re-running Full again preserves exact counts via idempotent upserts
    let repeat_full = reindex(&fixture.repo_path, IndexMode::Full).expect("repeat full");
    let repeat_done = wait_for_index_job(&fixture.repo_path, &repeat_full.job.job_id, None)
        .expect("wait repeat full");
    assert_eq!(repeat_done.status, IndexJobStatus::Completed);
    assert_eq!(repeat_done.processed_commits, 4);

    let (ro_conn, _) = open_read_only_if_exists(db_path)
        .expect("open db")
        .expect("db exists");
    let commit_files_count: i64 = ro_conn
        .query_row("SELECT COUNT(*) FROM commit_files;", [], |r| r.get(0))
        .expect("count commit_files");
    assert_eq!(commit_files_count, 4);

    let git_after_incr = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    assert_eq!(
        git_before_incr, git_after_incr,
        "incremental and repeated full indexing must leave .git untouched"
    );
    assert!(!fixture.repo_path.join(".git").join("index.db").exists());
}

#[test]
fn merge_commit_fixture_indexes_all_commits_and_matches_manifest() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_merge_commit_fixture();

    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("fixtures")
        .join("repos")
        .join("merge-commit.manifest.json");
    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path).expect("read merge-commit manifest"),
    )
    .expect("parse manifest");

    assert_eq!(manifest["head"].as_str(), Some(fixture.head_hash.as_str()));

    let handle = reindex(&fixture.repo_path, IndexMode::Full).expect("index merge-commit");
    let finished = wait_for_index_job(&fixture.repo_path, &handle.job.job_id, None)
        .expect("wait merge-commit job");
    assert_eq!(finished.status, IndexJobStatus::Completed);
    assert_eq!(finished.processed_commits, 6);

    let status = index_status(&fixture.repo_path).expect("merge-commit index_status");
    assert_eq!(status.index_state, IndexState::Indexed);
    assert_eq!(status.indexed_commits_count, 6);
    assert_eq!(status.indexed_files_count, 3);
    assert_eq!(
        status.last_indexed_commit.as_deref(),
        Some(fixture.head_hash.as_str())
    );

    let (conn, _) = open_read_only_if_exists(Path::new(&status.db_path))
        .expect("open db")
        .expect("db exists");

    // Verify merge commit metadata (is_merge = 1 and ordered parents JSON)
    let (is_merge, parents_json): (i64, String) = conn
        .query_row(
            "SELECT is_merge, parent_hashes_json FROM commits WHERE hash = ?1;",
            [&fixture.merge_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query merge commit");
    assert_eq!(is_merge, 1);
    let parsed_parents: Vec<String> =
        serde_json::from_str(&parents_json).expect("parse parents json");
    assert_eq!(
        parsed_parents,
        vec![
            fixture.merge_parents[0].clone(),
            fixture.merge_parents[1].clone()
        ]
    );

    // Diff of merge commit against parents[0] records addition of src/payments.txt
    let (path_at_commit, change_type): (String, String) = conn
        .query_row(
            "SELECT path_at_commit, change_type FROM commit_files WHERE commit_hash = ?1;",
            [&fixture.merge_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("query merge commit_files");
    assert_eq!(path_at_commit, "src/payments.txt");
    assert_eq!(change_type, "add");

    // Verify every manifest commit hash is present in SQLite
    let expected_commits = manifest["commits"].as_array().expect("manifest commits");
    for item in expected_commits {
        let hash = item["hash"].as_str().expect("hash");
        let subject: String = conn
            .query_row(
                "SELECT message_subject FROM commits WHERE hash = ?1;",
                [hash],
                |r| r.get(0),
            )
            .expect("commit hash from manifest must exist in SQLite");
        assert_eq!(subject, item["message"].as_str().expect("msg"));
    }
}

#[test]
fn unborn_repository_indexes_cleanly_then_indexes_first_commit_incrementally() {
    let _data_dir = ScopedDataDir::new();
    let (_tmp, repo_path) = support::create_unborn_repo("main");

    let full_job = reindex(&repo_path, IndexMode::Full).expect("index unborn repo");
    let finished =
        wait_for_index_job(&repo_path, &full_job.job.job_id, None).expect("wait unborn job");
    assert_eq!(finished.status, IndexJobStatus::Completed);
    assert_eq!(finished.processed_commits, 0);

    let status_unborn = index_status(&repo_path).expect("status unborn");
    assert_eq!(status_unborn.index_state, IndexState::Indexed);
    assert_eq!(status_unborn.last_indexed_commit, None);
    assert_eq!(status_unborn.indexed_commits_count, 0);

    // Create initial commit directly via git2 on unborn repo
    let repo = Repository::open(&repo_path).expect("open unborn repo");
    fs::write(repo_path.join("init.txt"), b"hello\n").expect("write init");
    let mut index = repo.index().expect("index");
    index
        .add_all(["init.txt"], git2::IndexAddOption::DEFAULT, None)
        .expect("stage init");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("find tree");
    let sig = git2::Signature::new(
        support::FIXTURE_AUTHOR_NAME,
        support::FIXTURE_AUTHOR_EMAIL,
        &git2::Time::new(1_767_261_600, 0),
    )
    .expect("sig");
    let first_oid = repo
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "chore: initial commit",
            &tree,
            &[],
        )
        .expect("first commit");

    let status_behind = index_status(&repo_path).expect("status after first commit");
    assert_eq!(status_behind.index_state, IndexState::Behind);

    let incr_job = reindex(&repo_path, IndexMode::Incremental).expect("incremental first commit");
    let incr_done =
        wait_for_index_job(&repo_path, &incr_job.job.job_id, None).expect("wait incremental");
    assert_eq!(incr_done.status, IndexJobStatus::Completed);
    assert_eq!(incr_done.processed_commits, 1);

    let status_after = index_status(&repo_path).expect("status indexed");
    assert_eq!(status_after.index_state, IndexState::Indexed);
    assert_eq!(
        status_after.last_indexed_commit.as_deref(),
        Some(first_oid.to_string().as_str())
    );
}

#[test]
fn rewritten_history_marks_index_stale_blocks_incremental_and_recovers_on_full() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("initial full");
    let done = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");
    assert_eq!(done.status, IndexJobStatus::Completed);

    // Rewrite HEAD via amend (creates a new tip that is NOT a descendant of commit_hashes[2])
    let repo = Repository::open(&fixture.repo_path).expect("open repo");
    let head_commit = repo
        .head()
        .expect("head")
        .peel_to_commit()
        .expect("peel head");
    let sig = git2::Signature::new(
        support::FIXTURE_AUTHOR_NAME,
        support::FIXTURE_AUTHOR_EMAIL,
        &git2::Time::new(1_767_520_800, 0),
    )
    .expect("sig");
    let amended_oid = head_commit
        .amend(
            Some("HEAD"),
            Some(&sig),
            Some(&sig),
            None,
            Some("docs: amended milestone"),
            None,
        )
        .expect("amend HEAD");
    assert_ne!(amended_oid.to_string(), fixture.commit_hashes[2]);

    let stale_status = index_status(&fixture.repo_path).expect("stale status");
    assert_eq!(stale_status.index_state, IndexState::Stale);
    assert!(stale_status.is_stale);
    assert_eq!(
        stale_status.stale_reason,
        Some(StaleReason::HistoryDivergedOrRewritten)
    );

    let repo_st = repo_status(&fixture.repo_path).expect("repo_status reflects stale");
    assert_eq!(repo_st.index_state, IndexState::Stale);

    // Incremental reindex MUST be rejected
    let rejected = reindex(&fixture.repo_path, IndexMode::Incremental)
        .expect_err("incremental on stale must fail");
    assert!(matches!(rejected, CoreError::StaleIndexRequiresFull { .. }));

    // Full reindex cleans orphaned old commit and indexes the amended history
    let full_job = reindex(&fixture.repo_path, IndexMode::Full).expect("full recover");
    let full_done =
        wait_for_index_job(&fixture.repo_path, &full_job.job.job_id, None).expect("wait recover");
    assert_eq!(full_done.status, IndexJobStatus::Completed);
    assert_eq!(full_done.processed_commits, 3);

    let recovered_status = index_status(&fixture.repo_path).expect("recovered status");
    assert_eq!(recovered_status.index_state, IndexState::Indexed);
    assert!(!recovered_status.is_stale);
    assert_eq!(recovered_status.indexed_commits_count, 3);
    assert_eq!(
        recovered_status.last_indexed_commit.as_deref(),
        Some(amended_oid.to_string().as_str())
    );
}

#[test]
fn missing_last_indexed_commit_object_marks_index_stale() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let handle = open_repo(&fixture.repo_path).expect("open");
    let db_path = Path::new(&handle.data_dir).join("index.db");

    // Seed v1 database pointing to a non-existent commit SHA (simulating gc --prune)
    support::create_legacy_v1_database(
        &db_path,
        &handle.repo_id,
        &handle.canonical_root,
        "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
    );

    let status = index_status(&fixture.repo_path).expect("status with missing commit");
    assert_eq!(status.index_state, IndexState::Stale);
    assert!(status.is_stale);
    assert_eq!(status.stale_reason, Some(StaleReason::LastCommitMissing));
}

#[test]
fn background_reindex_is_non_blocking_rejects_concurrent_jobs_and_cleans_on_remove() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    // Add extra commits to give background thread measurable work and verify fast non-blocking return
    for idx in 0..20 {
        support::append_commit(
            &fixture.repo_path,
            "notes.txt",
            &format!("bulk line {idx}\n"),
            &format!("chore: commit {idx}"),
            1_767_600_000 + i64::from(idx) * 60,
        );
    }

    // Warm workspace/DB first so cold DDL + NTFS creation doesn't skew the non-blocking check
    let warmup = reindex(&fixture.repo_path, IndexMode::Full).expect("warmup reindex");
    let warmup_done =
        wait_for_index_job(&fixture.repo_path, &warmup.job.job_id, None).expect("wait warmup");
    assert_eq!(warmup_done.status, IndexJobStatus::Completed);

    let start = Instant::now();
    let first = reindex(&fixture.repo_path, IndexMode::Full).expect("start first reindex");
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(200),
        "reindex returned in {elapsed:?}, expected non-blocking"
    );

    // Either a concurrent job is still running (rejected with IndexJobInProgress) or already finished quickly
    let second = reindex(&fixture.repo_path, IndexMode::Full);
    match second {
        Err(CoreError::IndexJobInProgress { .. }) => {
            // While running, remove_repo_index must also reject with IndexJobInProgress
            let remove_err = remove_repo_index(&fixture.repo_path);
            if let Err(err) = remove_err {
                assert!(matches!(err, CoreError::IndexJobInProgress { .. }));
            }
        }
        Ok(second_handle) => {
            let done2 = wait_for_index_job(&fixture.repo_path, &second_handle.job.job_id, None)
                .expect("wait second");
            assert_eq!(done2.status, IndexJobStatus::Completed);
        }
        Err(other) => panic!("unexpected concurrent reindex error: {other:?}"),
    }

    let done1 =
        wait_for_index_job(&fixture.repo_path, &first.job.job_id, None).expect("wait first");
    assert_eq!(done1.status, IndexJobStatus::Completed);
    let queried = get_index_job(&fixture.repo_path, &first.job.job_id).expect("get_index_job");
    assert_eq!(queried.status, IndexJobStatus::Completed);

    let git_before_remove = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    let removed = remove_repo_index(&fixture.repo_path).expect("remove repo index");
    assert!(removed.removed);
    assert!(!Path::new(&removed.data_dir).exists());

    // Idempotent second removal
    let removed_again = remove_repo_index(&fixture.repo_path).expect("remove idempotent");
    assert!(!removed_again.removed);

    let after_remove = repo_status(&fixture.repo_path).expect("status after removal");
    assert!(!after_remove.workspace_initialized);
    assert_eq!(after_remove.index_state, IndexState::NotIndexed);
    assert_eq!(
        git_before_remove,
        support::snapshot_dir_tree(&fixture.repo_path.join(".git"))
    );
}

#[test]
fn mid_job_failure_leaves_last_indexed_commit_untouched_and_marks_job_failed() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let handle = open_repo(&fixture.repo_path).expect("open");
    let db_path = Path::new(&handle.data_dir).join("index.db");

    // First complete a valid full index at commit[2]
    let job1 = reindex(&fixture.repo_path, IndexMode::Full).expect("initial index");
    let done1 = wait_for_index_job(&fixture.repo_path, &job1.job.job_id, None).expect("wait");
    assert_eq!(done1.status, IndexJobStatus::Completed);

    // Append a commit with a broken/invalid internal object reference by corrupting the newly created commit?
    // Instead, make commit[2] -> new_commit, then corrupt the new_commit's tree object file in .git/objects
    let new_hash = support::append_commit(
        &fixture.repo_path,
        "notes.txt",
        "broken object test\n",
        "feat: commit with missing tree",
        1_767_700_000,
    );

    let repo = Repository::open(&fixture.repo_path).expect("open repo");
    let new_commit = repo
        .find_commit(git2::Oid::from_str(&new_hash).expect("oid"))
        .expect("find new commit");
    let tree_hex = new_commit.tree_id().to_string();
    let obj_path = fixture
        .repo_path
        .join(".git")
        .join("objects")
        .join(&tree_hex[..2])
        .join(&tree_hex[2..]);
    if obj_path.exists() {
        let mut perms = fs::metadata(&obj_path).expect("meta").permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o644);
        }
        #[cfg(not(unix))]
        {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
        }
        fs::set_permissions(&obj_path, perms).expect("writable");
        fs::remove_file(&obj_path).expect("remove tree object to force git2 failure mid-walk");
    }

    let job2 = reindex(&fixture.repo_path, IndexMode::Incremental)
        .expect("start incremental before worker fails on missing tree");
    let done2 =
        wait_for_index_job(&fixture.repo_path, &job2.job.job_id, None).expect("wait failed job");
    assert_eq!(done2.status, IndexJobStatus::Failed);
    assert!(done2.error.is_some());

    // last_indexed_commit must remain at commit[2], never advancing to the failed commit
    let (conn, _) = open_read_only_if_exists(&db_path)
        .expect("open db")
        .expect("db exists");
    let last_commit: Option<String> = conn
        .query_row(
            "SELECT last_indexed_commit FROM repositories WHERE id = ?1;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("query last_indexed_commit");
    assert_eq!(
        last_commit.as_deref(),
        Some(fixture.commit_hashes[2].as_str())
    );
}
