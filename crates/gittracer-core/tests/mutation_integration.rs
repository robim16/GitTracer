use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use git2::{Repository, RepositoryInitOptions, Signature, Time};
use gittracer_core::db::migrations::{apply_migrations_up_to, CURRENT_SCHEMA_VERSION};
use gittracer_core::db::open_read_write_and_migrate;
use gittracer_core::{
    apply_partial_revert, apply_partial_revert_with_clock, apply_restore, apply_restore_with_clock,
    open_repo, preview_partial_revert, preview_partial_revert_with_clock, preview_restore_file,
    preview_restore_file_with_clock, reindex, wait_for_index_job, ApplyOptions, CoreError,
    IndexJobStatus, IndexMode, PreviewWarningCode, RestoreTarget,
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

fn fixture_manifest(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../fixtures/repos/{name}.manifest.json"));
    let raw = fs::read_to_string(path).expect("read manifest");
    serde_json::from_str(&raw).expect("parse manifest")
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read_dir src") {
        let entry = entry.expect("dir entry");
        let file_type = entry.file_type().expect("file_type");
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            fs::copy(&from, &to).expect("copy file");
        }
    }
}

fn clone_fixture(name: &str) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().expect("temp repo parent");
    let dst = tmp.path().join(name);
    copy_dir_recursive(&fixture_path(name), &dst);
    (tmp, dst)
}

fn index_full(repo: &Path) {
    let _ = open_repo(repo).expect("open_repo");
    let handle = reindex(repo, IndexMode::Full).expect("start reindex");
    let done = wait_for_index_job(repo, &handle.job.job_id, None).expect("wait reindex");
    assert_eq!(done.status, IndexJobStatus::Completed, "{:?}", done.error);
}

fn head_hash(repo_path: &Path) -> String {
    let repo = Repository::open(repo_path).expect("open git repo");
    let hash = repo
        .head()
        .expect("head")
        .target()
        .expect("oid")
        .to_string();
    hash
}

fn make_commit(
    repo_path: &Path,
    repo: &Repository,
    files: &[(&str, &str)],
    msg: &str,
    epoch_secs: i64,
) -> String {
    let mut index = repo.index().expect("index");
    for (rel, content) in files {
        let full = repo_path.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(&full, content).expect("write file");
        index.add_path(Path::new(rel)).expect("add_path");
    }
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("find tree");
    let sig = Signature::new("Test User", "test@gittracer.dev", &Time::new(epoch_secs, 0))
        .expect("signature");
    let parent_opt = repo
        .head()
        .ok()
        .and_then(|h| h.target())
        .and_then(|oid| repo.find_commit(oid).ok());
    let oid = match parent_opt {
        Some(ref parent) => repo
            .commit(Some("HEAD"), &sig, &sig, msg, &tree, &[parent])
            .expect("commit"),
        None => repo
            .commit(Some("HEAD"), &sig, &sig, msg, &tree, &[])
            .expect("initial commit"),
    };
    oid.to_string()
}

fn init_custom_repo() -> (TempDir, PathBuf, Repository) {
    let tmp = TempDir::new().expect("temp custom repo");
    let repo_path = tmp.path().join("custom");
    fs::create_dir_all(&repo_path).expect("mkdir repo");
    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &opts).expect("init repo");
    {
        let mut cfg = repo.config().expect("cfg");
        cfg.set_bool("core.autocrlf", false).expect("autocrlf");
        cfg.set_str("core.eol", "lf").expect("eol");
        cfg.set_str("user.name", "Test User").expect("user.name");
        cfg.set_str("user.email", "test@gittracer.dev")
            .expect("user.email");
    }
    (tmp, repo_path, repo)
}

#[test]
fn restore_follows_rename_preview_is_readonly_and_apply_creates_attributed_commit() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path) = clone_fixture("with-renames");
    index_full(&repo_path);

    let manifest = fixture_manifest("with-renames");
    let c1 = manifest["commits"][0]["hash"]
        .as_str()
        .expect("c1")
        .to_owned();
    let head_before = head_hash(&repo_path);
    let gamma_before = fs::read_to_string(repo_path.join("pkg/core/gamma.txt")).expect("gamma");

    let preview = preview_restore_file(
        &repo_path,
        "pkg/core/gamma.txt",
        &RestoreTarget::Commit { hash: c1.clone() },
    )
    .expect("preview restore");

    // Preview MUST NOT mutate working tree or HEAD.
    assert_eq!(head_hash(&repo_path), head_before);
    assert_eq!(
        fs::read_to_string(repo_path.join("pkg/core/gamma.txt")).expect("gamma after preview"),
        gamma_before
    );
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::RenameDetected));
    assert_eq!(preview.files.len(), 1);
    assert_eq!(
        preview.files[0].historical_path.as_deref(),
        Some("src/alpha.txt")
    );
    assert_eq!(preview.files[0].current_path, "pkg/core/gamma.txt");

    // Apply creates a new commit scoped strictly to pkg/core/gamma.txt.
    let result = apply_restore(
        &repo_path,
        &preview.preview_id,
        &ApplyOptions {
            create_branch: None,
            message: Some("Recuperar estado inicial de alpha".to_owned()),
        },
    )
    .expect("apply restore");

    assert_ne!(result.commit_hash, head_before);
    assert_eq!(result.applied_paths, vec!["pkg/core/gamma.txt".to_owned()]);
    assert!(result.commit_message.contains("asistido por gitTracer"));
    assert!(result
        .commit_message
        .contains("Recuperar estado inicial de alpha"));
    assert!(!result.created_branch);

    // Content restored at current path WITHOUT reverting the rename.
    let gamma_after =
        fs::read_to_string(repo_path.join("pkg/core/gamma.txt")).expect("gamma after");
    assert!(gamma_after.contains("line 01: alpha lineage header"));
    assert!(!repo_path.join("src/alpha.txt").exists());

    // Reusing consumed preview_id fails with ApplyRejected.
    let err = apply_restore(&repo_path, &preview.preview_id, &ApplyOptions::default())
        .expect_err("reused preview must fail");
    assert!(matches!(err, CoreError::ApplyRejected { .. }));
}

#[test]
fn restore_create_branch_works_and_rejects_existing_branch() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path) = clone_fixture("with-renames");
    index_full(&repo_path);

    let manifest = fixture_manifest("with-renames");
    let c1 = manifest["commits"][0]["hash"]
        .as_str()
        .expect("c1")
        .to_owned();

    let preview = preview_restore_file(
        &repo_path,
        "pkg/core/gamma.txt",
        &RestoreTarget::Commit { hash: c1.clone() },
    )
    .expect("preview");

    // Trying to use existing branch 'main' must fail cleanly.
    let err = apply_restore(
        &repo_path,
        &preview.preview_id,
        &ApplyOptions {
            create_branch: Some("main".to_owned()),
            message: None,
        },
    )
    .expect_err("existing branch must fail");
    assert!(matches!(err, CoreError::ApplyRejected { .. }));

    // Creating a new branch succeeds and leaves preview consumed.
    let ok = apply_restore(
        &repo_path,
        &preview.preview_id,
        &ApplyOptions {
            create_branch: Some("restore/gamma-v1".to_owned()),
            message: Some("Rama de recuperación".to_owned()),
        },
    )
    .expect("create branch apply");
    assert!(ok.created_branch);
    assert_eq!(ok.branch_name, "restore/gamma-v1");
}

#[test]
fn restore_handles_ambiguous_date_and_path_not_found() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path, repo) = init_custom_repo();

    make_commit(
        &repo_path,
        &repo,
        &[("src/mod.txt", "v1\n")],
        "feat: mod v1",
        1_772_359_200, // 2026-03-01T10:00:00Z
    );
    make_commit(
        &repo_path,
        &repo,
        &[("src/mod.txt", "v2\n")],
        "feat: mod v2",
        1_772_366_400, // 2026-03-01T12:00:00Z
    );
    index_full(&repo_path);

    let err = preview_restore_file(
        &repo_path,
        "src/mod.txt",
        &RestoreTarget::Date {
            value: "2026-03-01".to_owned(),
        },
    )
    .expect_err("ambiguous date expected");
    match err {
        CoreError::AmbiguousDate { candidates, .. } => assert_eq!(candidates.len(), 2),
        other => panic!("expected AmbiguousDate, got {other:?}"),
    }

    // Requesting a date before file creation yields PathNotFound.
    let err_missing = preview_restore_file(
        &repo_path,
        "src/mod.txt",
        &RestoreTarget::Date {
            value: "2026-02-01".to_owned(),
        },
    )
    .expect_err("missing date expected");
    assert!(matches!(err_missing, CoreError::PathNotFound { .. }));
}

#[test]
fn partial_revert_scopes_strictly_detects_related_tests_and_handles_conflicts_atomically() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path, repo) = init_custom_repo();

    make_commit(
        &repo_path,
        &repo,
        &[
            ("src/alpha.txt", "line1\nline2\nline3\n"),
            ("src/beta.txt", "beta1\nbeta2\n"),
            ("tests/alpha_test.txt", "test alpha v1\n"),
        ],
        "chore: baseline",
        1_772_359_200,
    );
    let c2 = make_commit(
        &repo_path,
        &repo,
        &[
            ("src/alpha.txt", "line1\nline2 changed in c2\nline3\n"),
            ("src/beta.txt", "beta1\nbeta2 changed in c2\n"),
        ],
        "feat: update alpha and beta",
        1_772_445_600,
    );
    index_full(&repo_path);

    // 1. Clean partial revert of ONLY src/alpha.txt leaves src/beta.txt untouched.
    let preview = preview_partial_revert(&repo_path, &c2, &["src/alpha.txt".to_owned()])
        .expect("preview partial revert");
    assert!(preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::RelatedTestsLikely));
    assert!(!preview.stats.has_conflicts);

    let applied = apply_partial_revert(
        &repo_path,
        &preview.preview_id,
        &ApplyOptions {
            create_branch: None,
            message: Some("Revertir solo alpha".to_owned()),
        },
    )
    .expect("apply partial revert");
    assert_eq!(applied.applied_paths, vec!["src/alpha.txt".to_owned()]);
    assert!(applied.commit_message.contains("asistido por gitTracer"));
    assert_eq!(
        fs::read_to_string(repo_path.join("src/alpha.txt")).expect("alpha"),
        "line1\nline2\nline3\n"
    );
    assert_eq!(
        fs::read_to_string(repo_path.join("src/beta.txt")).expect("beta"),
        "beta1\nbeta2 changed in c2\n"
    );

    // 2. Introduce conflicting edit on src/beta.txt and verify atomic abort without markers.
    make_commit(
        &repo_path,
        &repo,
        &[("src/beta.txt", "beta1\nbeta2 CONFLICTING in c4\n")],
        "feat: conflicting beta edit",
        1_772_532_000,
    );
    index_full(&repo_path);

    let conflict_preview = preview_partial_revert(&repo_path, &c2, &["src/beta.txt".to_owned()])
        .expect("conflict preview");
    assert!(conflict_preview.stats.has_conflicts);
    assert!(conflict_preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::ConflictDetected));

    let beta_before = fs::read_to_string(repo_path.join("src/beta.txt")).expect("beta before");
    let conflict_err = apply_partial_revert(
        &repo_path,
        &conflict_preview.preview_id,
        &ApplyOptions::default(),
    )
    .expect_err("conflict apply must reject");
    assert!(matches!(conflict_err, CoreError::ApplyRejected { .. }));
    let beta_after = fs::read_to_string(repo_path.join("src/beta.txt")).expect("beta after");
    assert_eq!(beta_before, beta_after);
    assert!(!beta_after.contains("<<<<<<<"));
}

#[test]
fn dirty_worktree_warns_on_preview_blocks_dirty_target_and_preserves_unrelated_files() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path) = clone_fixture("dirty-worktree");
    index_full(&repo_path);

    let manifest = fixture_manifest("dirty-worktree");
    let c1 = manifest["commits"][0]["hash"]
        .as_str()
        .expect("c1")
        .to_owned();

    let dirty_before =
        fs::read_to_string(repo_path.join("src/tracked_dirty.txt")).expect("dirty before");
    let staged_before =
        fs::read_to_string(repo_path.join("src/staged_file.txt")).expect("staged before");
    let untracked_before =
        fs::read_to_string(repo_path.join("untracked_note.txt")).expect("untracked before");

    // 1. Preview on dirty target emits DirtyWorktree warning and never blocks or mutates.
    let dirty_preview = preview_restore_file(
        &repo_path,
        "src/tracked_dirty.txt",
        &RestoreTarget::Commit { hash: c1.clone() },
    )
    .expect("preview on dirty file");
    assert!(dirty_preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::DirtyWorktree));

    // Apply on dirty target MUST reject with DirtyWorktree.
    let dirty_err = apply_restore(
        &repo_path,
        &dirty_preview.preview_id,
        &ApplyOptions::default(),
    )
    .expect_err("apply on dirty target must fail");
    assert!(matches!(dirty_err, CoreError::DirtyWorktree { .. }));

    // Apply on staged target MUST also reject with DirtyWorktree.
    let staged_preview = preview_restore_file(
        &repo_path,
        "src/staged_file.txt",
        &RestoreTarget::Commit { hash: c1.clone() },
    )
    .expect("preview on staged file");
    let staged_err = apply_restore(
        &repo_path,
        &staged_preview.preview_id,
        &ApplyOptions::default(),
    )
    .expect_err("apply on staged target must fail");
    assert!(matches!(staged_err, CoreError::DirtyWorktree { .. }));

    // 2. Apply on unrelated CLEAN file succeeds and preserves ALL unrelated dirty/staged/untracked files.
    let clean_preview = preview_restore_file(
        &repo_path,
        "src/clean.txt",
        &RestoreTarget::Commit { hash: c1 },
    )
    .expect("preview on clean file");
    assert!(clean_preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::DirtyWorktree));

    let applied = apply_restore(
        &repo_path,
        &clean_preview.preview_id,
        &ApplyOptions {
            create_branch: None,
            message: Some("Restaurar solo clean.txt".to_owned()),
        },
    )
    .expect("apply on clean file must succeed");
    assert_eq!(applied.applied_paths, vec!["src/clean.txt".to_owned()]);
    assert_eq!(
        fs::read_to_string(repo_path.join("src/clean.txt")).expect("clean after"),
        "clean line 1\nclean line 2\n"
    );
    assert_eq!(
        fs::read_to_string(repo_path.join("src/tracked_dirty.txt")).expect("dirty after"),
        dirty_before
    );
    assert_eq!(
        fs::read_to_string(repo_path.join("src/staged_file.txt")).expect("staged after"),
        staged_before
    );
    assert_eq!(
        fs::read_to_string(repo_path.join("untracked_note.txt")).expect("untracked after"),
        untracked_before
    );
}

#[test]
fn preview_expiration_head_change_and_empty_diff_are_rejected_and_v4_migrates_to_v5() {
    let _env = ScopedDataDir::new();
    let (_tmp, repo_path, repo) = init_custom_repo();

    let c1 = make_commit(
        &repo_path,
        &repo,
        &[("src/file.txt", "alpha\n")],
        "c1",
        1_772_359_200,
    );
    make_commit(
        &repo_path,
        &repo,
        &[("src/file.txt", "beta\n")],
        "c2",
        1_772_445_600,
    );
    index_full(&repo_path);

    // 1. Expired preview returns PreviewExpired.
    let exp_preview = preview_restore_file_with_clock(
        &repo_path,
        "src/file.txt",
        &RestoreTarget::Commit { hash: c1.clone() },
        "2026-04-10T10:00:00Z",
        60,
    )
    .expect("preview with clock");
    let exp_err = apply_restore_with_clock(
        &repo_path,
        &exp_preview.preview_id,
        &ApplyOptions::default(),
        "2026-04-10T10:05:00Z",
    )
    .expect_err("expired preview must fail");
    assert!(matches!(exp_err, CoreError::PreviewExpired { .. }));

    // 2. Empty diff preview rejects apply.
    let head_now = head_hash(&repo_path);
    let noop_preview = preview_restore_file(
        &repo_path,
        "src/file.txt",
        &RestoreTarget::Commit { hash: head_now },
    )
    .expect("noop preview");
    assert!(noop_preview
        .warnings
        .iter()
        .any(|w| w.code == PreviewWarningCode::NoChanges));
    let noop_err = apply_restore(
        &repo_path,
        &noop_preview.preview_id,
        &ApplyOptions::default(),
    )
    .expect_err("noop apply must fail");
    assert!(matches!(noop_err, CoreError::ApplyRejected { .. }));

    // 3. HEAD moved between preview and apply returns ApplyRejected.
    let stale_preview = preview_partial_revert_with_clock(
        &repo_path,
        &c1,
        &["src/file.txt".to_owned()],
        "2026-04-10T10:00:00Z",
        900,
    )
    .expect("partial revert preview");
    make_commit(
        &repo_path,
        &repo,
        &[("src/other.txt", "extra\n")],
        "c3 advance HEAD",
        1_772_532_000,
    );
    let moved_err = apply_partial_revert_with_clock(
        &repo_path,
        &stale_preview.preview_id,
        &ApplyOptions::default(),
        "2026-04-10T10:01:00Z",
    )
    .expect_err("moved HEAD must reject");
    assert!(matches!(moved_err, CoreError::ApplyRejected { .. }));

    // 4. Forward-only SQLite migration v4 -> v5 creates pending_previews without losing data.
    let mig_tmp = TempDir::new().expect("mig tmp");
    let db_path = mig_tmp.path().join("legacy_v4.db");
    {
        let mut conn = rusqlite::Connection::open(&db_path).expect("open db");
        let v = apply_migrations_up_to(&mut conn, &db_path, 4).expect("migrate to v4");
        assert_eq!(v, 4);
        conn.execute(
            "INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version) VALUES ('r1', '/tmp/r1', '2026-01-01T00:00:00Z', NULL, 4);",
            [],
        )
        .expect("seed repo");
    }
    let (conn, upgraded) = open_read_write_and_migrate(&db_path, false).expect("upgrade v4->v5");
    assert_eq!(upgraded, CURRENT_SCHEMA_VERSION);
    let table_exists: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'pending_previews';",
            [],
            |row| row.get(0),
        )
        .expect("check pending_previews");
    assert!(table_exists);
    let repo_still_there: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE id = 'r1';",
            [],
            |row| row.get(0),
        )
        .expect("check repo preserved");
    assert_eq!(repo_still_there, 1);
}
