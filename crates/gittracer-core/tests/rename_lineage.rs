use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use gittracer_core::db::open_read_only_if_exists;
use gittracer_core::{open_repo, reindex, wait_for_index_job, IndexJobStatus, IndexMode};
use serde_json::Value;
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct ScopedDataDir {
    _guard: MutexGuard<'static, ()>,
    _tmp: TempDir,
    prev: Option<std::ffi::OsString>,
}

impl ScopedDataDir {
    fn new() -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = TempDir::new().expect("temp data dir");
        let prev = std::env::var_os("GITTRACER_DATA_DIR");
        std::env::set_var("GITTRACER_DATA_DIR", tmp.path());
        Self {
            _guard: guard,
            _tmp: tmp,
            prev,
        }
    }
}

impl Drop for ScopedDataDir {
    fn drop(&mut self) {
        match &self.prev {
            Some(v) => std::env::set_var("GITTRACER_DATA_DIR", v),
            None => std::env::remove_var("GITTRACER_DATA_DIR"),
        }
    }
}

fn fixture_with_renames_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/with-renames")
}

fn manifest_with_renames() -> Value {
    let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/repos/with-renames.manifest.json");
    let raw = fs::read_to_string(manifest_path).expect("read with-renames manifest");
    serde_json::from_str(&raw).expect("parse manifest json")
}

fn run_reindex_sync(repo: &Path, mode: IndexMode) {
    let handle = reindex(repo, mode).expect("start reindex");
    let done = wait_for_index_job(repo, &handle.job.job_id, None).expect("wait reindex");
    assert_eq!(
        done.status,
        IndexJobStatus::Completed,
        "job error: {:?}",
        done.error
    );
}

fn commit_all(
    repo: &Repository,
    message: &str,
    epoch_secs: i64,
    parents: &[&git2::Commit<'_>],
) -> git2::Oid {
    let sig = Signature::new("Test Author", "test@example.com", &Time::new(epoch_secs, 0))
        .expect("signature");
    let mut index = repo.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index.update_all(["*"], None).expect("update all");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("find tree");
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, parents)
        .expect("commit")
}

fn init_temp_repo() -> (TempDir, Repository) {
    let tmp = TempDir::new().expect("temp repo");
    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = Repository::init_opts(tmp.path(), &opts).expect("init repo");
    (tmp, repo)
}

#[test]
fn with_renames_tracks_chain_delete_recreate_copy_and_is_deterministic() {
    let _data = ScopedDataDir::new();
    let repo_path = fixture_with_renames_path();
    let manifest = manifest_with_renames();
    let handle = open_repo(&repo_path).expect("open with-renames");
    run_reindex_sync(&repo_path, IndexMode::Full);

    let db_path = Path::new(&handle.data_dir).join("index.db");
    let (conn, version) = open_read_only_if_exists(&db_path)
        .expect("open db")
        .expect("db exists");
    assert_eq!(version, gittracer_core::CURRENT_SCHEMA_VERSION);

    // 1. Rename chain A -> B -> C shares a single file_id and 3 intervals in file_path_history
    let mut chain_ids: Vec<String> = Vec::new();
    for path in ["src/alpha.txt", "lib/beta.txt", "pkg/core/gamma.txt"] {
        let fid: String = conn
            .query_row(
                "SELECT DISTINCT file_id FROM file_path_history WHERE repo_id = ?1 AND path = ?2;",
                rusqlite::params![handle.repo_id, path],
                |r| r.get(0),
            )
            .expect("interval exists for chain path");
        chain_ids.push(fid);
    }
    assert_eq!(chain_ids[0], chain_ids[1]);
    assert_eq!(chain_ids[1], chain_ids[2]);
    let alpha_fid = chain_ids[0].clone();

    let intervals_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM file_path_history WHERE file_id = ?1;",
            [&alpha_fid],
            |r| r.get(0),
        )
        .expect("count intervals");
    assert_eq!(intervals_count, 3);

    // Active interval is pkg/core/gamma.txt with end_commit IS NULL
    let open_path: String = conn
        .query_row(
            "SELECT path FROM file_path_history WHERE file_id = ?1 AND end_commit IS NULL;",
            [&alpha_fid],
            |r| r.get(0),
        )
        .expect("open interval");
    assert_eq!(open_path, "pkg/core/gamma.txt");

    // Verify rename events in commit_files match manifest
    let rename_commits = manifest["rename_chain"]["rename_commits"]
        .as_array()
        .expect("rename_commits array");
    for rc in rename_commits {
        let hash = rc["commit_hash"].as_str().expect("hash");
        let old_p = rc["old_path"].as_str().expect("old_path");
        let new_p = rc["new_path"].as_str().expect("new_path");
        let (ct, stored_old, fid): (String, Option<String>, String) = conn
            .query_row(
                "SELECT change_type, old_path_at_commit, file_id FROM commit_files WHERE commit_hash = ?1 AND path_at_commit = ?2;",
                rusqlite::params![hash, new_p],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("rename row");
        assert_eq!(ct, "rename");
        assert_eq!(stored_old.as_deref(), Some(old_p));
        assert_eq!(fid, alpha_fid);
    }

    // 2. Delete + recreate produces 2 distinct file_ids at ephemeral/notes.txt
    let mut eph_stmt = conn
        .prepare("SELECT file_id, is_deleted FROM files WHERE repo_id = ?1 AND current_path = 'ephemeral/notes.txt' ORDER BY is_deleted ASC;")
        .expect("prep eph");
    let eph_rows: Vec<(String, i64)> = eph_stmt
        .query_map([&handle.repo_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("query eph")
        .map(|r| r.expect("row"))
        .collect();
    assert_eq!(eph_rows.len(), 2);
    assert_eq!(eph_rows[0].1, 0);
    assert_eq!(eph_rows[1].1, 1);
    assert_ne!(eph_rows[0].0, eph_rows[1].0);

    // 3. Copy is recorded as `add` with a new distinct file_id
    let copy_commit = manifest["copy_case"]["copy_commit"]
        .as_str()
        .expect("copy commit");
    let (copy_ct, copy_old, copy_fid): (String, Option<String>, String) = conn
        .query_row(
            "SELECT change_type, old_path_at_commit, file_id FROM commit_files WHERE commit_hash = ?1 AND path_at_commit = 'copy/template_copy.txt';",
            [copy_commit],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("copy row");
    assert_eq!(copy_ct, "add");
    assert!(copy_old.is_none());
    let orig_fid: String = conn
        .query_row(
            "SELECT file_id FROM files WHERE repo_id = ?1 AND current_path = 'orig/template.txt' AND is_deleted = 0;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("orig fid");
    assert_ne!(copy_fid, orig_fid);

    drop(eph_stmt);
    drop(conn);

    // 4. Double full reindex produces identical file_ids and interval count
    run_reindex_sync(&repo_path, IndexMode::Full);
    let (conn2, _) = open_read_only_if_exists(&db_path)
        .expect("reopen db")
        .expect("db exists");
    let alpha_fid_2: String = conn2
        .query_row(
            "SELECT file_id FROM files WHERE repo_id = ?1 AND current_path = 'pkg/core/gamma.txt' AND is_deleted = 0;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("alpha fid 2");
    assert_eq!(alpha_fid, alpha_fid_2);
    let total_intervals: i64 = conn2
        .query_row(
            "SELECT COUNT(*) FROM file_path_history WHERE file_id = ?1;",
            [&alpha_fid_2],
            |r| r.get(0),
        )
        .expect("count intervals 2");
    assert_eq!(total_intervals, 3);
}

#[test]
fn incremental_rename_extends_existing_lineage_and_handles_cycle_and_swap() {
    let _data = ScopedDataDir::new();
    let (tmp, repo) = init_temp_repo();
    let root = tmp.path();

    let content_a = "alpha line 1\nalpha line 2\nalpha line 3\nalpha line 4\nalpha line 5\n";
    let content_b = "beta line 1\nbeta line 2\nbeta line 3\nbeta line 4\nbeta line 5\n";

    // C1: add a.txt and b.txt
    fs::write(root.join("a.txt"), content_a).expect("write a");
    fs::write(root.join("b.txt"), content_b).expect("write b");
    let c1_oid = commit_all(&repo, "init a and b", 1_767_000_000, &[]);
    let handle = open_repo(root).expect("open");
    run_reindex_sync(root, IndexMode::Full);

    // C2: swap a.txt <-> b.txt in a single commit
    fs::write(root.join("a.txt"), content_b).expect("swap a");
    fs::write(root.join("b.txt"), content_a).expect("swap b");
    let c1 = repo.find_commit(c1_oid).expect("c1");
    let c2_oid = commit_all(&repo, "swap a and b", 1_767_000_100, &[&c1]);
    run_reindex_sync(root, IndexMode::Incremental);

    let db_path = Path::new(&handle.data_dir).join("index.db");
    let (conn, _) = open_read_only_if_exists(&db_path)
        .expect("open")
        .expect("db");
    let a_initial_fid: String = conn
        .query_row(
            "SELECT file_id FROM commit_files WHERE commit_hash = ?1 AND path_at_commit = 'a.txt';",
            [c1_oid.to_string()],
            |r| r.get(0),
        )
        .expect("a init");
    let b_initial_fid: String = conn
        .query_row(
            "SELECT file_id FROM commit_files WHERE commit_hash = ?1 AND path_at_commit = 'b.txt';",
            [c1_oid.to_string()],
            |r| r.get(0),
        )
        .expect("b init");
    let a_after_swap_fid: String = conn
        .query_row(
            "SELECT file_id FROM files WHERE repo_id = ?1 AND current_path = 'b.txt' AND is_deleted = 0;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("a after swap");
    let b_after_swap_fid: String = conn
        .query_row(
            "SELECT file_id FROM files WHERE repo_id = ?1 AND current_path = 'a.txt' AND is_deleted = 0;",
            [&handle.repo_id],
            |r| r.get(0),
        )
        .expect("b after swap");
    assert_eq!(a_initial_fid, a_after_swap_fid);
    assert_eq!(b_initial_fid, b_after_swap_fid);
    drop(conn);

    // C3: cycle back (b.txt -> a.txt and a.txt -> b.txt)
    fs::write(root.join("a.txt"), content_a).expect("restore a");
    fs::write(root.join("b.txt"), content_b).expect("restore b");
    let c2 = repo.find_commit(c2_oid).expect("c2");
    let _c3_oid = commit_all(&repo, "swap back cycle", 1_767_000_200, &[&c2]);
    run_reindex_sync(root, IndexMode::Incremental);

    let (conn2, _) = open_read_only_if_exists(&db_path)
        .expect("open2")
        .expect("db2");
    let a_intervals: i64 = conn2
        .query_row(
            "SELECT COUNT(*) FROM file_path_history WHERE file_id = ?1;",
            [&a_initial_fid],
            |r| r.get(0),
        )
        .expect("a intervals");
    assert_eq!(
        a_intervals, 3,
        "cycle A -> B -> A must produce 3 separate intervals"
    );
    let a_final_path: String = conn2
        .query_row(
            "SELECT current_path FROM files WHERE file_id = ?1;",
            [&a_initial_fid],
            |r| r.get(0),
        )
        .expect("a final");
    assert_eq!(a_final_path, "a.txt");
}
