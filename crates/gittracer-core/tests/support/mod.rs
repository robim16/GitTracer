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
            "chore: initialize project notes",
            1_767_261_600_i64, // 2026-01-01T10:00:00Z
            "line 1: initialize causal memory\n",
        ),
        (
            "feat: add initial causal note",
            1_767_348_000_i64, // 2026-01-02T10:00:00Z
            "line 1: initialize causal memory\nline 2: track linear evolution\n",
        ),
        (
            "docs: clarify linear milestone",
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
