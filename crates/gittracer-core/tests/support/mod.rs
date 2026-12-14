#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use tempfile::TempDir;

pub const FIXTURE_AUTHOR_NAME: &str = "GitTracer Fixture";
pub const FIXTURE_AUTHOR_EMAIL: &str = "fixture@gittracer.dev";

pub struct SimpleLinearFixture {
    pub _temp_dir: TempDir,
    pub repo_path: PathBuf,
    pub commit_hashes: [String; 3],
}

/// Builds a real-disk `simple-linear` repository using `git2` (never mocking `libgit2`),
/// matching `fixtures/repos/simple-linear.manifest.json`.
pub fn create_simple_linear_fixture() -> SimpleLinearFixture {
    let temp_dir = TempDir::new().expect("create temp dir for simple-linear fixture");
    let repo_path = temp_dir.path().join("simple-linear");
    fs::create_dir_all(&repo_path).expect("create simple-linear dir");

    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &init_opts).expect("init git2 repo");

    {
        let mut cfg = repo.config().expect("open repo config");
        cfg.set_bool("core.autocrlf", false)
            .expect("disable core.autocrlf");
        cfg.set_str("core.eol", "lf").expect("set core.eol=lf");
    }

    let specs = [
        (
            "chore: initialize project notes\n",
            1_767_261_600_i64, // 2026-01-01T10:00:00Z
            "line 1: initialize causal memory\n",
        ),
        (
            "feat: add initial causal note\n",
            1_767_348_000_i64, // 2026-01-02T10:00:00Z
            "line 1: initialize causal memory\nline 2: track linear evolution\n",
        ),
        (
            "docs: clarify linear milestone\n",
            1_767_434_400_i64, // 2026-01-03T10:00:00Z
            "line 1: initialize causal memory\nline 2: track linear evolution\nline 3: milestone verified\n",
        ),
    ];

    let mut hashes: Vec<String> = Vec::with_capacity(3);
    let mut parent_oid = None;

    for (msg, epoch_secs, contents) in specs {
        fs::write(repo_path.join("notes.txt"), contents.as_bytes()).expect("write notes.txt");
        let mut index = repo.index().expect("open index");
        index
            .add_all(["notes.txt"], IndexAddOption::DEFAULT, None)
            .expect("stage notes.txt");
        index.write().expect("write index");
        let tree_oid = index.write_tree().expect("write tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");

        let sig = Signature::new(
            FIXTURE_AUTHOR_NAME,
            FIXTURE_AUTHOR_EMAIL,
            &Time::new(epoch_secs, 0),
        )
        .expect("build signature");

        let commit_oid = match parent_oid {
            None => repo
                .commit(Some("HEAD"), &sig, &sig, msg, &tree, &[])
                .expect("commit root"),
            Some(oid) => {
                let parent = repo.find_commit(oid).expect("find parent commit");
                repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &[&parent])
                    .expect("commit child")
            }
        };
        hashes.push(commit_oid.to_string());
        parent_oid = Some(commit_oid);
    }

    SimpleLinearFixture {
        _temp_dir: temp_dir,
        repo_path,
        commit_hashes: [hashes[0].clone(), hashes[1].clone(), hashes[2].clone()],
    }
}

/// Creates a newly initialized repository with zero commits (`unborn HEAD`).
pub fn create_unborn_repo(initial_branch: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().expect("temp dir");
    let path = temp.path().join("unborn-repo");
    let mut opts = RepositoryInitOptions::new();
    opts.initial_head(initial_branch);
    Repository::init_opts(&path, &opts).expect("init unborn repo");
    (temp, path)
}

/// Creates a bare repository (no working tree).
pub fn create_bare_repo() -> (TempDir, PathBuf) {
    let temp = TempDir::new().expect("temp dir");
    let path = temp.path().join("bare-repo.git");
    Repository::init_bare(&path).expect("init bare repo");
    (temp, path)
}

/// Creates a corrupted repository where `.git/HEAD` is invalid.
pub fn create_corrupted_repo() -> (TempDir, PathBuf) {
    let fixture = create_simple_linear_fixture();
    let repo_path = fixture.repo_path.clone();
    fs::write(
        repo_path.join(".git").join("HEAD"),
        b"not-a-valid-head-ref\n",
    )
    .expect("corrupt HEAD");
    (fixture._temp_dir, repo_path)
}

/// Creates a linked worktree alongside `simple-linear` on branch `wt-feature`.
pub fn create_linked_worktree(fixture: &SimpleLinearFixture) -> PathBuf {
    let repo = Repository::open(&fixture.repo_path).expect("open fixture repo");
    let wt_path = fixture
        .repo_path
        .parent()
        .expect("temp parent")
        .join("linked-wt");
    repo.worktree("wt-feature", &wt_path, None)
        .expect("create linked worktree");
    wt_path
}

/// Detaches `HEAD` of the given repository onto the specified commit hash string.
pub fn detach_head_at(repo_path: &Path, commit_hash: &str) {
    let repo = Repository::open(repo_path).expect("open repo for detach");
    let oid = git2::Oid::from_str(commit_hash).expect("valid oid");
    repo.set_head_detached(oid).expect("detach HEAD");
}

/// Adds a real local submodule repository under `vendor/sub` inside `parent_repo_path`.
pub fn add_local_submodule(parent_repo_path: &Path) -> PathBuf {
    let sub_origin = parent_repo_path
        .parent()
        .expect("parent temp")
        .join("sub-origin");
    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let sub_origin_repo = Repository::init_opts(&sub_origin, &opts).expect("init sub origin");
    fs::write(sub_origin.join("sub.txt"), b"submodule v1\n").expect("write sub.txt");
    let mut sub_index = sub_origin_repo.index().expect("sub index");
    sub_index
        .add_all(["sub.txt"], IndexAddOption::DEFAULT, None)
        .expect("stage sub.txt");
    sub_index.write().expect("write sub index");
    let tree_id = sub_index.write_tree().expect("sub tree");
    let tree = sub_origin_repo.find_tree(tree_id).expect("find sub tree");
    let sig = Signature::new(
        FIXTURE_AUTHOR_NAME,
        FIXTURE_AUTHOR_EMAIL,
        &Time::new(1_767_261_600, 0),
    )
    .expect("sig");
    sub_origin_repo
        .commit(Some("HEAD"), &sig, &sig, "chore: init sub", &tree, &[])
        .expect("commit sub");

    let parent = Repository::open(parent_repo_path).expect("open parent");
    let sub_url = format!(
        "file:///{}",
        sub_origin.to_string_lossy().replace('\\', "/")
    );
    let mut submodule = parent
        .submodule(&sub_url, Path::new("vendor/sub"), true)
        .expect("create submodule");
    let sub_repo = submodule.open().expect("open submodule repo");
    let sub_head = sub_origin_repo
        .head()
        .expect("origin head")
        .target()
        .expect("origin oid");
    {
        let mut fetch_cfg = sub_repo.config().expect("sub cfg");
        fetch_cfg
            .set_bool("core.autocrlf", false)
            .expect("disable autocrlf");
    }
    // Populate submodule worktree directly from local origin commit without network access.
    fs::write(
        parent_repo_path.join("vendor").join("sub").join("sub.txt"),
        b"submodule v1\n",
    )
    .expect("write sub worktree");
    let mut s_idx = sub_repo.index().expect("s_idx");
    s_idx
        .add_all(["sub.txt"], IndexAddOption::DEFAULT, None)
        .expect("s_idx add");
    s_idx.write().expect("s_idx write");
    let s_tree_id = s_idx.write_tree().expect("s_tree");
    let s_tree = sub_repo.find_tree(s_tree_id).expect("find s_tree");
    let _ = sub_head;
    sub_repo
        .commit(Some("HEAD"), &sig, &sig, "chore: init sub", &s_tree, &[])
        .expect("commit in sub_repo");

    submodule.add_finalize().expect("finalize submodule");

    let mut parent_index = parent.index().expect("parent index");
    let parent_tree_id = parent_index.write_tree().expect("parent write tree");
    let parent_tree = parent.find_tree(parent_tree_id).expect("find parent tree");
    let parent_head = parent
        .head()
        .expect("parent head")
        .peel_to_commit()
        .expect("peel head");
    parent
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "chore: add vendor/sub submodule",
            &parent_tree,
            &[&parent_head],
        )
        .expect("commit submodule addition");

    parent_repo_path.join("vendor").join("sub")
}

/// Reads relative file modification inventory inside a directory to assert zero unwanted writes.
pub fn snapshot_dir_tree(root: &Path) -> Vec<String> {
    fn walk(base: &Path, current: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(current)
            .expect("read dir")
            .map(|e| e.expect("dir entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let rel = path
                .strip_prefix(base)
                .expect("strip prefix")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                out.push(format!("{rel}/"));
                walk(base, &path, out);
            } else {
                let len = fs::metadata(&path).expect("meta").len();
                out.push(format!("{rel}:{len}"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}
