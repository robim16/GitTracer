mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use gittracer_core::{open_repo, LocalRepoWorkspace, CORE_API_VERSION, WORKSPACE_META_FILENAME};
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
