use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use gittracer_core::{
    commit_summary, file_history, open_repo, reindex, wait_for_index_job, ChangeType, CoreError,
    IndexJobStatus, IndexMode,
};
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
    let raw = fs::read_to_string(manifest_path).expect("read manifest");
    serde_json::from_str(&raw).expect("parse manifest")
}

fn run_reindex_sync(repo: &Path, mode: IndexMode) {
    let handle = reindex(repo, mode).expect("start reindex");
    let done = wait_for_index_job(repo, &handle.job.job_id, None).expect("wait reindex");
    assert_eq!(done.status, IndexJobStatus::Completed);
}

#[test]
fn file_history_follows_renames_from_current_and_historical_paths() {
    let _data = ScopedDataDir::new();
    let repo_path = fixture_with_renames_path();
    let manifest = manifest_with_renames();
    let expected_hashes: Vec<String> = manifest["rename_chain"]["expected_commit_hashes"]
        .as_array()
        .expect("hashes")
        .iter()
        .map(|v| v.as_str().expect("str").to_owned())
        .collect();

    run_reindex_sync(&repo_path, IndexMode::Full);

    let from_current = file_history(&repo_path, "pkg/core/gamma.txt", true).expect("from current");
    let from_mid = file_history(&repo_path, r".\lib\beta.txt", true).expect("from mid");
    let from_origin = file_history(&repo_path, "src/alpha.txt", true).expect("from origin");

    assert_eq!(from_current.file_id, from_mid.file_id);
    assert_eq!(from_current.file_id, from_origin.file_id);
    assert_eq!(from_current.resolved_current_path, "pkg/core/gamma.txt");
    assert_eq!(from_origin.resolved_current_path, "pkg/core/gamma.txt");
    assert!(!from_current.is_deleted);
    assert!(!from_current.is_stale);
    assert_eq!(from_current.total_entries, 5);

    let actual_hashes: Vec<String> = from_current
        .entries
        .iter()
        .map(|e| e.commit_hash.clone())
        .collect();
    assert_eq!(actual_hashes, expected_hashes);

    // Without follow_renames, src/alpha.txt returns only its exact path commits (C2, C1)
    let no_follow = file_history(&repo_path, "src/alpha.txt", false).expect("no follow");
    assert!(!no_follow.follow_renames);
    assert_eq!(no_follow.total_entries, 2);
    assert!(no_follow
        .entries
        .iter()
        .all(|e| e.path_at_commit == "src/alpha.txt"));

    // Delete + recreate flags multiple lineages and resolves newest
    let eph = file_history(&repo_path, "ephemeral/notes.txt", true).expect("eph");
    assert!(eph.has_multiple_lineages_for_path);
    assert!(!eph.is_deleted);
    assert_eq!(eph.total_entries, 1);
    assert_eq!(
        eph.entries[0].commit_hash,
        manifest["delete_recreate"]["recreate_commit"]
            .as_str()
            .expect("recreate")
    );
}

#[test]
fn commit_summary_and_typed_errors_and_stale_warning() {
    let _data = ScopedDataDir::new();
    let repo_path = fixture_with_renames_path();
    let manifest = manifest_with_renames();
    let head = manifest["head"].as_str().expect("head");

    // NotIndexed before indexing
    assert!(matches!(
        file_history(&repo_path, "pkg/core/gamma.txt", true),
        Err(CoreError::NotIndexed { .. })
    ));
    assert!(matches!(
        commit_summary(&repo_path, head),
        Err(CoreError::NotIndexed { .. })
    ));

    run_reindex_sync(&repo_path, IndexMode::Full);

    // InvalidPath & PathNotFound
    assert!(matches!(
        file_history(&repo_path, "../escape", true),
        Err(CoreError::InvalidPath { .. })
    ));
    assert!(matches!(
        file_history(&repo_path, "does/not/exist.txt", true),
        Err(CoreError::PathNotFound { .. })
    ));

    // commit_summary full & short prefix
    let rename_commit = manifest["rename_chain"]["rename_commits"][0]["commit_hash"]
        .as_str()
        .expect("rename hash");
    let full_sum = commit_summary(&repo_path, rename_commit).expect("full summary");
    let short_sum = commit_summary(&repo_path, &rename_commit[..7]).expect("short summary");
    assert_eq!(full_sum.hash, short_sum.hash);
    assert!(!full_sum.is_stale);
    assert_eq!(full_sum.files.len(), 1);
    assert_eq!(full_sum.files[0].change_type, ChangeType::Rename);
    assert_eq!(
        full_sum.files[0].old_path_at_commit.as_deref(),
        Some("src/alpha.txt")
    );

    // CommitNotFound & InvalidCommitHash
    assert!(matches!(
        commit_summary(&repo_path, "0000000000000000000000000000000000000000"),
        Err(CoreError::CommitNotFound { .. })
    ));
    assert!(matches!(
        commit_summary(&repo_path, "bad!"),
        Err(CoreError::InvalidCommitHash { .. })
    ));

    // Stale index on a temp repo: file_history and commit_summary return data with is_stale = true
    let tmp = TempDir::new().expect("temp repo");
    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head("main");
    let repo = Repository::init_opts(tmp.path(), &init_opts).expect("init");
    let sig = Signature::new("A", "a@example.com", &Time::new(1_767_000_000, 0)).expect("sig");
    fs::write(tmp.path().join("only.txt"), b"hello\n").expect("write");
    let mut idx = repo.index().expect("idx");
    idx.add_all(["only.txt"], IndexAddOption::DEFAULT, None)
        .expect("add");
    idx.write().expect("write idx");
    let tree = repo.find_tree(idx.write_tree().expect("wt")).expect("tree");
    let c1_oid = repo
        .commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .expect("commit");
    let _ = open_repo(tmp.path()).expect("open tmp");
    run_reindex_sync(tmp.path(), IndexMode::Full);

    // Rewrite HEAD (amend) so index becomes stale
    let c1 = repo.find_commit(c1_oid).expect("c1");
    let _ = c1
        .amend(
            Some("HEAD"),
            Some(&sig),
            Some(&sig),
            None,
            Some("amended"),
            Some(&tree),
        )
        .expect("amend");

    let hist_stale = file_history(tmp.path(), "only.txt", true).expect("stale history succeeds");
    assert!(hist_stale.is_stale);
    assert!(hist_stale.stale_reason.is_some());

    let sum_stale = commit_summary(tmp.path(), &c1_oid.to_string()).expect("stale sum succeeds");
    assert!(sum_stale.is_stale);
    assert!(sum_stale.stale_reason.is_some());
}
