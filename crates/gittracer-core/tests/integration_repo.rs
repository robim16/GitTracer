mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use gittracer_core::{
    open_repo, repo_status, CoreError, IndexState, LocalRepoWorkspace, WorktreeEntryKind,
    CORE_API_VERSION, WORKSPACE_META_FILENAME,
};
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
fn open_repo_equivalent_non_canonical_paths_share_same_repo_id() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let nested = fixture.repo_path.join("nested");
    fs::create_dir_all(&nested).expect("create nested dir");

    let dotdot_alias = fixture.repo_path.join(".").join("nested").join("..");
    let direct = open_repo(&fixture.repo_path).expect("open direct");
    let via_dotdot = open_repo(&dotdot_alias).expect("open via dotdot alias");

    assert_eq!(direct.repo_id, via_dotdot.repo_id);
    assert_eq!(direct.canonical_root, via_dotdot.canonical_root);
    assert_eq!(direct.data_dir, via_dotdot.data_dir);

    #[cfg(windows)]
    {
        let lowercase_drive = fixture.repo_path.to_string_lossy().to_ascii_lowercase();
        let via_case_alias =
            open_repo(Path::new(&lowercase_drive)).expect("open via lowercase Windows path");
        assert_eq!(direct.repo_id, via_case_alias.repo_id);
        assert_eq!(direct.canonical_root, via_case_alias.canonical_root);
        assert_eq!(direct.data_dir, via_case_alias.data_dir);
    }
}

#[cfg(unix)]
#[test]
fn open_repo_via_unix_symlink_shares_same_repo_id() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let alias_dir = TempDir::new().expect("alias temp");
    let alias_path = alias_dir.path().join("repo-alias");

    std::os::unix::fs::symlink(&fixture.repo_path, &alias_path).expect("create directory symlink");

    let direct = open_repo(&fixture.repo_path).expect("open direct");
    let via_alias = open_repo(&alias_path).expect("open via symlink");

    assert_eq!(direct.repo_id, via_alias.repo_id);
    assert_eq!(direct.canonical_root, via_alias.canonical_root);
    assert_eq!(direct.data_dir, via_alias.data_dir);
}

#[test]
fn repo_status_before_open_is_readonly_and_reports_not_initialized() {
    let data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let git_before = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));

    let status = repo_status(&fixture.repo_path).expect("repo_status before open should succeed");

    assert_eq!(status.api_version, CORE_API_VERSION);
    assert_eq!(status.name, "simple-linear");
    assert!(!status.workspace_initialized);
    assert_eq!(status.index_state, IndexState::NotIndexed);
    assert_eq!(status.head_branch.as_deref(), Some("main"));
    assert!(!status.is_unborn);
    assert!(!status.is_detached);

    let head = status.head_commit.expect("head commit must be present");
    assert_eq!(head.hash, fixture.commit_hashes[2]);
    assert_eq!(head.short_hash, &fixture.commit_hashes[2][..7]);
    assert_eq!(head.commit_time_utc, "2026-01-03T10:00:00Z");

    assert!(status.worktree.is_clean);
    assert_eq!(status.worktree.staged, 0);
    assert_eq!(status.worktree.modified, 0);
    assert_eq!(status.worktree.untracked, 0);
    assert!(status.worktree.entries.is_empty());
    assert!(status.checked_at_utc.ends_with('Z'));

    assert!(
        !Path::new(&status.data_dir).exists(),
        "repo_status must never create workspace directories"
    );
    assert!(!data_dir.root().join("repos").exists());
    assert_eq!(
        git_before,
        support::snapshot_dir_tree(&fixture.repo_path.join(".git"))
    );
}

#[test]
fn repo_status_after_open_reports_workspace_initialized() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    let handle = open_repo(&fixture.repo_path).expect("open_repo");
    let status = repo_status(&fixture.repo_path).expect("repo_status");

    assert!(status.workspace_initialized);
    assert_eq!(status.repo_id, handle.repo_id);
    assert_eq!(status.data_dir, handle.data_dir);
    assert_eq!(status.index_state, IndexState::NotIndexed);
}

#[test]
fn repo_status_unborn_head_succeeds_with_null_head_commit() {
    let _data_dir = ScopedDataDir::new();
    let (_tmp, repo_path) = support::create_unborn_repo("trunk");

    let handle = open_repo(&repo_path).expect("open_repo on unborn repo should succeed");
    assert_eq!(handle.name, "unborn-repo");

    let status = repo_status(&repo_path).expect("unborn status should succeed");

    assert!(status.workspace_initialized);
    assert!(status.is_unborn);
    assert!(!status.is_detached);
    assert_eq!(status.head_branch.as_deref(), Some("trunk"));
    assert!(status.head_commit.is_none());
    assert!(status.worktree.is_clean);
}

#[test]
fn repo_status_detached_head_reports_commit_without_branch() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    support::detach_head_at(&fixture.repo_path, &fixture.commit_hashes[0]);

    let status = repo_status(&fixture.repo_path).expect("detached status");

    assert!(status.is_detached);
    assert!(!status.is_unborn);
    assert!(status.head_branch.is_none());
    let head = status.head_commit.expect("head commit");
    assert_eq!(head.hash, fixture.commit_hashes[0]);
    assert_eq!(head.commit_time_utc, "2026-01-01T10:00:00Z");
}

#[test]
fn repo_status_dirty_worktree_normalizes_posix_paths_and_sorts_entries() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    // 1. Untracked file in nested directory
    let untracked_dir = fixture.repo_path.join("src").join("z_mod");
    fs::create_dir_all(&untracked_dir).expect("mkdir z_mod");
    fs::write(untracked_dir.join("file.rs"), b"pub fn z() {}\n").expect("write z_mod/file.rs");

    // 2. Staged new file in nested directory
    let staged_dir = fixture.repo_path.join("src").join("a_init");
    fs::create_dir_all(&staged_dir).expect("mkdir a_init");
    fs::write(staged_dir.join("mod.rs"), b"pub fn a() {}\n").expect("write a_init/mod.rs");
    {
        let repo = git2::Repository::open(&fixture.repo_path).expect("open repo");
        let mut idx = repo.index().expect("index");
        idx.add_path(Path::new("src/a_init/mod.rs")).expect("stage");
        idx.write().expect("write idx");
    }

    // 3. Modified tracked file
    fs::write(
        fixture.repo_path.join("notes.txt"),
        b"modified working tree line\n",
    )
    .expect("modify notes.txt");

    let status = repo_status(&fixture.repo_path).expect("dirty worktree status");

    assert!(!status.worktree.is_clean);
    assert_eq!(status.worktree.staged, 1);
    assert_eq!(status.worktree.modified, 1);
    assert_eq!(status.worktree.untracked, 1);
    assert_eq!(status.worktree.entries.len(), 3);

    let paths_and_kinds: Vec<(&str, WorktreeEntryKind)> = status
        .worktree
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e.status))
        .collect();
    assert_eq!(
        paths_and_kinds,
        vec![
            ("notes.txt", WorktreeEntryKind::Modified),
            ("src/a_init/mod.rs", WorktreeEntryKind::Staged),
            ("src/z_mod/file.rs", WorktreeEntryKind::Untracked),
        ]
    );
    for entry in &status.worktree.entries {
        assert!(!entry.path.contains('\\'));
        assert!(!entry.path.starts_with("./"));
    }
}

#[test]
fn repo_status_excludes_submodule_internal_changes() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let sub_path = support::add_local_submodule(&fixture.repo_path);

    // Create an untracked file strictly inside the submodule directory
    fs::write(sub_path.join("internal_untracked.txt"), b"inside sub\n")
        .expect("write inside submodule");

    let status = repo_status(&fixture.repo_path).expect("parent status with submodule");
    assert!(
        !status
            .worktree
            .entries
            .iter()
            .any(|e| e.path.contains("internal_untracked.txt")),
        "parent repo_status must not descend into submodule internal files: {:?}",
        status.worktree.entries
    );
}

#[test]
fn invalid_paths_return_invalid_path_error_without_creating_workspace() {
    let data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let regular_file = fixture.repo_path.join("notes.txt");
    let missing_dir = fixture.repo_path.join("does-not-exist");

    for bad_path in [Path::new(""), Path::new("   "), &regular_file, &missing_dir] {
        let open_err = open_repo(bad_path).expect_err("open_repo must reject invalid path");
        assert!(
            matches!(open_err, CoreError::InvalidPath { .. }),
            "expected InvalidPath for {:?}, got {:?}",
            bad_path,
            open_err
        );

        let status_err = repo_status(bad_path).expect_err("repo_status must reject invalid path");
        assert!(
            matches!(status_err, CoreError::InvalidPath { .. }),
            "expected InvalidPath for {:?}, got {:?}",
            bad_path,
            status_err
        );
    }

    assert!(!data_dir.root().join("repos").exists());
}

#[cfg(unix)]
#[test]
fn broken_unix_symlink_returns_invalid_path() {
    let _data_dir = ScopedDataDir::new();
    let temp = TempDir::new().expect("temp");
    let broken = temp.path().join("broken-link");
    std::os::unix::fs::symlink(temp.path().join("missing-target"), &broken)
        .expect("create broken symlink");

    let err = open_repo(&broken).expect_err("broken symlink must fail");
    assert!(matches!(err, CoreError::InvalidPath { .. }));
}

#[test]
fn non_git_directory_returns_repo_not_found_without_workspace_creation() {
    let data_dir = ScopedDataDir::new();
    let plain_dir = TempDir::new().expect("plain temp dir");

    let open_err = open_repo(plain_dir.path()).expect_err("non-git dir must fail open");
    assert!(matches!(open_err, CoreError::RepoNotFound { .. }));

    let status_err = repo_status(plain_dir.path()).expect_err("non-git dir must fail status");
    assert!(matches!(status_err, CoreError::RepoNotFound { .. }));

    assert!(!data_dir.root().join("repos").exists());
}

#[test]
fn bare_repository_is_rejected_without_creating_workspace() {
    let data_dir = ScopedDataDir::new();
    let (_tmp, bare_path) = support::create_bare_repo();

    let open_err = open_repo(&bare_path).expect_err("bare repo must fail open");
    assert!(matches!(
        open_err,
        CoreError::BareRepositoryUnsupported { .. }
    ));

    let status_err = repo_status(&bare_path).expect_err("bare repo must fail status");
    assert!(matches!(
        status_err,
        CoreError::BareRepositoryUnsupported { .. }
    ));

    assert!(!data_dir.root().join("repos").exists());
}

#[test]
fn corrupted_git_head_returns_git_error_without_panic_or_orphan_workspace() {
    let data_dir = ScopedDataDir::new();
    let (_tmp, corrupted_path) = support::create_corrupted_repo();

    let open_err = open_repo(&corrupted_path).expect_err("corrupt HEAD must fail open");
    assert!(
        matches!(open_err, CoreError::GitError { .. }),
        "expected GitError on open, got {:?}",
        open_err
    );
    assert!(
        !data_dir.root().join("repos").exists(),
        "corrupted repo must not create workspace folder"
    );

    let status_err = repo_status(&corrupted_path).expect_err("corrupt HEAD must fail status");
    assert!(
        matches!(status_err, CoreError::GitError { .. }),
        "expected GitError on status, got {:?}",
        status_err
    );
}

#[test]
fn readonly_or_blocked_data_dir_returns_clean_error_without_partial_files() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    // First open succeeds and creates repo-meta.json
    let handle = open_repo(&fixture.repo_path).expect("initial open");
    let meta_path = PathBuf::from(&handle.data_dir).join(WORKSPACE_META_FILENAME);

    // Mark repo-meta.json read-only so subsequent atomic replace fails cleanly without temp leftovers
    let mut perms = fs::metadata(&meta_path).expect("meta").permissions();
    perms.set_readonly(true);
    fs::set_permissions(&meta_path, perms.clone()).expect("set readonly");

    let err = open_repo(&fixture.repo_path);

    // Restore write bit so TempDir cleanup always succeeds
    restore_writable(&meta_path, perms);

    let err = err.expect_err("open_repo must fail when repo-meta.json is read-only");
    assert!(
        matches!(
            err,
            CoreError::PermissionDenied { .. } | CoreError::IoError { .. }
        ),
        "expected PermissionDenied or IoError, got {:?}",
        err
    );

    let leftover_tmps: Vec<_> = fs::read_dir(&handle.data_dir)
        .expect("read data_dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftover_tmps.is_empty(),
        "must not leave .tmp files after failure"
    );
}

#[cfg(unix)]
fn restore_writable(path: &Path, mut perms: fs::Permissions) {
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o644);
    let _ = fs::set_permissions(path, perms);
}

#[cfg(not(unix))]
#[allow(clippy::permissions_set_readonly_false)]
fn restore_writable(path: &Path, mut perms: fs::Permissions) {
    perms.set_readonly(false);
    let _ = fs::set_permissions(path, perms);
}

#[test]
fn simple_linear_fixture_matches_canonical_manifest_deterministically() {
    let _data_dir = ScopedDataDir::new();
    let manifest_raw = include_str!("../../../fixtures/repos/simple-linear.manifest.json");
    let manifest: serde_json::Value =
        serde_json::from_str(manifest_raw).expect("parse simple-linear.manifest.json");

    let fixture = support::create_simple_linear_fixture();
    let commits = manifest["commits"]
        .as_array()
        .expect("manifest commits array");
    assert_eq!(commits.len(), 3);

    for (idx, commit_entry) in commits.iter().enumerate() {
        assert_eq!(
            fixture.commit_hashes[idx],
            commit_entry["hash"].as_str().expect("hash string"),
            "commit #{idx} hash must match manifest deterministically"
        );
    }

    let status = repo_status(&fixture.repo_path).expect("status on simple-linear");
    assert_eq!(status.head_branch.as_deref(), manifest["branch"].as_str());
    let head = status.head_commit.expect("head commit");
    assert_eq!(head.hash, manifest["head"].as_str().expect("head hash"));
    assert_eq!(
        head.commit_time_utc,
        commits[2]["timestamp_utc"]
            .as_str()
            .expect("head timestamp")
    );
}

#[test]
fn open_repo_simple_linear_creates_isolated_meta_without_touching_git() {
    let data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let git_before = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    let notes_before = fs::read_to_string(fixture.repo_path.join("notes.txt")).expect("read notes");

    let handle = open_repo(&fixture.repo_path).expect("open_repo should succeed");

    assert_eq!(handle.api_version, CORE_API_VERSION);
    assert_eq!(handle.name, "simple-linear");
    assert!(!handle.is_worktree);
    assert!(handle.opened_at_utc.ends_with('Z'));
    assert!(!handle.feature_flags.multimedia);
    assert!(!handle.feature_flags.ci_diagnostics);
    assert!(!handle.feature_flags.operator_mode);

    let data_path = PathBuf::from(&handle.data_dir);
    assert!(data_path.starts_with(data_dir.root()));
    assert!(data_path.join(WORKSPACE_META_FILENAME).is_file());

    let git_after = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    let notes_after = fs::read_to_string(fixture.repo_path.join("notes.txt")).expect("read notes");
    assert_eq!(git_before, git_after, ".git must remain untouched");
    assert_eq!(notes_before, notes_after, "worktree must remain untouched");
}

#[test]
fn open_repo_from_nested_subdir_resolves_same_identity() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let nested = fixture.repo_path.join("src").join("deep").join("module");
    fs::create_dir_all(&nested).expect("create nested dirs");

    let root_handle = open_repo(&fixture.repo_path).expect("open root");
    let nested_handle = open_repo(&nested).expect("open nested subdir");

    assert_eq!(root_handle.repo_id, nested_handle.repo_id);
    assert_eq!(root_handle.canonical_root, nested_handle.canonical_root);
    assert_eq!(root_handle.git_dir, nested_handle.git_dir);
    assert_eq!(root_handle.data_dir, nested_handle.data_dir);
}

#[test]
fn open_repo_reopen_is_idempotent_and_preserves_created_at() {
    let data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    let first = open_repo(&fixture.repo_path).expect("first open");
    let meta_path = PathBuf::from(&first.data_dir).join(WORKSPACE_META_FILENAME);
    let first_meta: LocalRepoWorkspace =
        serde_json::from_str(&fs::read_to_string(&meta_path).expect("read first meta"))
            .expect("parse first meta");

    std::thread::sleep(std::time::Duration::from_millis(20));
    let second = open_repo(&fixture.repo_path).expect("second open");
    let second_meta: LocalRepoWorkspace =
        serde_json::from_str(&fs::read_to_string(&meta_path).expect("read second meta"))
            .expect("parse second meta");

    assert_eq!(first.repo_id, second.repo_id);
    assert_eq!(first_meta.created_at_utc, second_meta.created_at_utc);
    assert_eq!(second_meta.last_opened_at_utc, second.opened_at_utc);

    let repo_folders: Vec<_> = fs::read_dir(data_dir.root().join("repos"))
        .expect("read repos dir")
        .collect();
    assert_eq!(
        repo_folders.len(),
        1,
        "reopen must not duplicate workspace folders"
    );
}

#[test]
fn open_repo_linked_worktree_sets_is_worktree_and_isolates_workspace() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let wt_path = support::create_linked_worktree(&fixture);

    let main_handle = open_repo(&fixture.repo_path).expect("open main repo");
    let wt_handle = open_repo(&wt_path).expect("open linked worktree");

    assert!(!main_handle.is_worktree);
    assert!(wt_handle.is_worktree);
    assert_ne!(main_handle.repo_id, wt_handle.repo_id);
    assert_ne!(main_handle.data_dir, wt_handle.data_dir);
}
