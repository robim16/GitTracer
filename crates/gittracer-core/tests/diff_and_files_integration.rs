use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use gittracer_core::{
    commit_diff, list_indexed_files, open_repo, reindex, wait_for_index_job, ChangeType, CoreError,
    IndexJobStatus, IndexMode, CORE_API_VERSION,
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

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/repos")
        .join(name)
}

fn read_manifest(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/repos")
        .join(format!("{name}.manifest.json"));
    let raw = std::fs::read_to_string(path).expect("read manifest");
    serde_json::from_str(&raw).expect("parse manifest")
}

fn index_full(repo: &Path) {
    open_repo(repo).expect("open repo");
    let handle = reindex(repo, IndexMode::Full).expect("start reindex");
    let done = wait_for_index_job(repo, &handle.job.job_id, None).expect("wait reindex");
    assert_eq!(done.status, IndexJobStatus::Completed);
}

#[test]
fn list_indexed_files_returns_not_indexed_when_missing_db() {
    let _data = ScopedDataDir::new();
    let repo = fixture_path("simple-linear");
    let err = list_indexed_files(&repo).expect_err("should fail when not indexed");
    assert!(matches!(err, CoreError::NotIndexed { .. }));
}

#[test]
fn list_indexed_files_returns_deterministic_sorted_entries() {
    let _data = ScopedDataDir::new();
    let repo = fixture_path("multi-module");
    index_full(&repo);

    let files = list_indexed_files(&repo).expect("list indexed files");
    assert!(!files.is_empty());

    let paths: Vec<&str> = files.iter().map(|f| f.current_path.as_str()).collect();
    assert!(
        files.windows(2).all(|w| {
            (w[0].is_deleted, w[0].current_path.as_str())
                <= (w[1].is_deleted, w[1].current_path.as_str())
        }),
        "files must be sorted deterministically: {paths:?}"
    );
}

#[test]
fn commit_diff_handles_root_and_child_commits_on_simple_linear() {
    let _data = ScopedDataDir::new();
    let repo = fixture_path("simple-linear");
    let manifest = read_manifest("simple-linear");
    let commits = manifest["commits"].as_array().expect("commits array");
    let root_hash = commits[0]["hash"].as_str().expect("root hash");
    let second_hash = commits[1]["hash"].as_str().expect("second hash");

    let root_diff = commit_diff(&repo, root_hash).expect("root diff");
    assert_eq!(root_diff.api_version, CORE_API_VERSION);
    assert_eq!(root_diff.commit_hash, root_hash);
    assert!(root_diff.parent_hash.is_none());
    assert!(!root_diff.is_merge);
    assert_eq!(root_diff.files.len(), 1);
    assert_eq!(root_diff.files[0].change_type, ChangeType::Add);
    assert!(root_diff.files[0].old_path.is_none());
    assert_eq!(root_diff.files[0].new_path.as_deref(), Some("notes.txt"));
    assert!(root_diff.total_additions > 0);
    assert_eq!(root_diff.total_deletions, 0);

    // Prefix lookup works identically.
    let short = &second_hash[..8];
    let second_diff = commit_diff(&repo, short).expect("second diff by prefix");
    assert_eq!(second_diff.commit_hash, second_hash);
    assert_eq!(second_diff.parent_hash.as_deref(), Some(root_hash));
    assert_eq!(second_diff.files[0].change_type, ChangeType::Mod);
    assert!(!second_diff.files[0].hunks.is_empty());
    assert!(second_diff.total_lines > 0);
    assert!(second_diff.total_bytes > 0);
}

#[test]
fn commit_diff_detects_rename_with_old_and_new_paths() {
    let _data = ScopedDataDir::new();
    let repo = fixture_path("with-renames");
    let manifest = read_manifest("with-renames");

    let rename_commit = manifest["rename_chain"]["rename_commits"]
        .as_array()
        .expect("rename_commits array")
        .first()
        .expect("first rename commit");
    let hash = rename_commit["commit_hash"].as_str().expect("rename hash");
    let expected_old = rename_commit["old_path"].as_str().expect("old_path");
    let expected_new = rename_commit["new_path"].as_str().expect("new_path");

    let diff = commit_diff(&repo, hash).expect("rename commit diff");
    let renamed = diff
        .files
        .iter()
        .find(|f| f.change_type == ChangeType::Rename)
        .expect("expected a renamed DiffFileEntry");
    assert_eq!(renamed.old_path.as_deref(), Some(expected_old));
    assert_eq!(renamed.new_path.as_deref(), Some(expected_new));
}

#[test]
fn commit_diff_returns_typed_error_for_missing_or_invalid_hash() {
    let _data = ScopedDataDir::new();
    let repo = fixture_path("simple-linear");

    let missing =
        commit_diff(&repo, "0000000000000000000000000000000000000000").expect_err("missing commit");
    assert!(matches!(missing, CoreError::CommitNotFound { .. }));

    let invalid = commit_diff(&repo, "not-hex!").expect_err("invalid hash");
    assert!(matches!(invalid, CoreError::InvalidCommitHash { .. }));
}
