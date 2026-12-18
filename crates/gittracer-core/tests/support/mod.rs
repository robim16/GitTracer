#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use git2::{IndexAddOption, Oid, Repository, RepositoryInitOptions, Signature, Time};
use rusqlite::{params, Connection};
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

pub struct MergeCommitFixture {
    pub _temp_dir: TempDir,
    pub repo_path: PathBuf,
    pub commit_hashes: [String; 6],
    pub merge_hash: String,
    pub merge_parents: [String; 2],
    pub head_hash: String,
}

/// Builds a real-disk `merge-commit` repository matching `fixtures/repos/merge-commit.manifest.json`.
pub fn create_merge_commit_fixture() -> MergeCommitFixture {
    let temp_dir = TempDir::new().expect("create temp dir for merge-commit fixture");
    let repo_path = temp_dir.path().join("merge-commit");
    fs::create_dir_all(repo_path.join("src")).expect("create src dir");

    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &init_opts).expect("init merge-commit repo");
    {
        let mut cfg = repo.config().expect("open repo config");
        cfg.set_bool("core.autocrlf", false)
            .expect("disable autocrlf");
        cfg.set_str("core.eol", "lf").expect("set eol=lf");
    }

    let sig_at = |epoch: i64| {
        Signature::new(
            FIXTURE_AUTHOR_NAME,
            FIXTURE_AUTHOR_EMAIL,
            &Time::new(epoch, 0),
        )
        .expect("signature")
    };

    let stage_and_tree = |repo: &Repository, paths: &[&str]| -> Oid {
        let mut index = repo.index().expect("index");
        index
            .add_all(paths.iter().copied(), IndexAddOption::DEFAULT, None)
            .expect("add_all");
        index.write().expect("write index");
        index.write_tree().expect("write tree")
    };

    // C1 (root on main)
    fs::write(repo_path.join("README.md"), b"# merge-commit fixture\n").expect("write README");
    fs::write(repo_path.join("src/core.txt"), b"core v1\n").expect("write core");
    let t1 = stage_and_tree(&repo, &["README.md", "src/core.txt"]);
    let tree1 = repo.find_tree(t1).expect("t1");
    let s1 = sig_at(1_769_940_000); // 2026-02-01T10:00:00Z
    let c1_oid = repo
        .commit(
            Some("HEAD"),
            &s1,
            &s1,
            "chore: initialize base repository\n",
            &tree1,
            &[],
        )
        .expect("c1");
    let c1 = repo.find_commit(c1_oid).expect("find c1");

    // C2 (main)
    fs::write(
        repo_path.join("src/core.txt"),
        b"core v1\ncore v2 baseline\n",
    )
    .expect("write core v2");
    let t2 = stage_and_tree(&repo, &["src/core.txt"]);
    let tree2 = repo.find_tree(t2).expect("t2");
    let s2 = sig_at(1_770_026_400); // 2026-02-02T10:00:00Z
    let c2_oid = repo
        .commit(
            Some("HEAD"),
            &s2,
            &s2,
            "feat: add core module baseline\n",
            &tree2,
            &[&c1],
        )
        .expect("c2");
    let c2 = repo.find_commit(c2_oid).expect("find c2");

    // Branch feature/payments from C1
    repo.branch("feature/payments", &c1, true)
        .expect("create feature/payments");
    repo.set_head("refs/heads/feature/payments")
        .expect("head feature/payments");
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .expect("checkout feature/payments");

    // C3
    fs::write(repo_path.join("src/payments.txt"), b"payments draft v1\n").expect("write payments");
    let t3 = stage_and_tree(&repo, &["src/payments.txt"]);
    let tree3 = repo.find_tree(t3).expect("t3");
    let s3 = sig_at(1_770_112_800); // 2026-02-03T10:00:00Z
    let c3_oid = repo
        .commit(
            Some("HEAD"),
            &s3,
            &s3,
            "feat: add payments draft\n",
            &tree3,
            &[&c1],
        )
        .expect("c3");
    let c3 = repo.find_commit(c3_oid).expect("find c3");

    // C4
    fs::write(
        repo_path.join("src/payments.txt"),
        b"payments draft v1\npayments calculation refined\n",
    )
    .expect("write payments v2");
    let t4 = stage_and_tree(&repo, &["src/payments.txt"]);
    let tree4 = repo.find_tree(t4).expect("t4");
    let s4 = sig_at(1_770_199_200); // 2026-02-04T10:00:00Z
    let c4_oid = repo
        .commit(
            Some("HEAD"),
            &s4,
            &s4,
            "fix: refine payments calculation\n",
            &tree4,
            &[&c3],
        )
        .expect("c4");
    let c4 = repo.find_commit(c4_oid).expect("find c4");

    // Checkout main and create --no-ff merge C5
    repo.set_head("refs/heads/main").expect("head main");
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .expect("checkout main");
    let mut merged_index = repo.merge_commits(&c2, &c4, None).expect("merge commits");
    assert!(!merged_index.has_conflicts());
    let merged_tree_oid = merged_index
        .write_tree_to(&repo)
        .expect("write merged tree");
    let merged_tree = repo.find_tree(merged_tree_oid).expect("find merged tree");
    let s5 = sig_at(1_770_285_600); // 2026-02-05T10:00:00Z
    let c5_oid = repo
        .commit(
            Some("HEAD"),
            &s5,
            &s5,
            "merge: integrate feature/payments into main\n",
            &merged_tree,
            &[&c2, &c4],
        )
        .expect("c5");
    let c5 = repo.find_commit(c5_oid).expect("find c5");
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .expect("checkout merged main");

    // C6
    fs::write(
        repo_path.join("README.md"),
        b"# merge-commit fixture\n\nIntegrated payments module.\n",
    )
    .expect("write README post-merge");
    let t6 = stage_and_tree(&repo, &["README.md"]);
    let tree6 = repo.find_tree(t6).expect("t6");
    let s6 = sig_at(1_770_372_000); // 2026-02-06T10:00:00Z
    let c6_oid = repo
        .commit(
            Some("HEAD"),
            &s6,
            &s6,
            "docs: document merged architecture\n",
            &tree6,
            &[&c5],
        )
        .expect("c6");

    MergeCommitFixture {
        _temp_dir: temp_dir,
        repo_path,
        commit_hashes: [
            c1_oid.to_string(),
            c2_oid.to_string(),
            c3_oid.to_string(),
            c4_oid.to_string(),
            c5_oid.to_string(),
            c6_oid.to_string(),
        ],
        merge_hash: c5_oid.to_string(),
        merge_parents: [c2_oid.to_string(), c4_oid.to_string()],
        head_hash: c6_oid.to_string(),
    }
}

/// Appends a deterministic commit on `HEAD` modifying `rel_path` in any test repository.
pub fn append_commit(
    repo_path: &Path,
    rel_path: &str,
    content: &str,
    message: &str,
    epoch: i64,
) -> String {
    let repo = Repository::open(repo_path).expect("open repo");
    let full = repo_path.join(rel_path);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(&full, content.as_bytes()).expect("write file");
    let mut index = repo.index().expect("index");
    index
        .add_all([rel_path], IndexAddOption::DEFAULT, None)
        .expect("add file");
    index.write().expect("write index");
    let tree_oid = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");
    let sig = Signature::new(
        FIXTURE_AUTHOR_NAME,
        FIXTURE_AUTHOR_EMAIL,
        &Time::new(epoch, 0),
    )
    .expect("signature");
    let parent = repo
        .head()
        .expect("head")
        .peel_to_commit()
        .expect("peel head");
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent])
        .expect("append commit");
    oid.to_string()
}

/// Seeds a real SQLite schema v1 database at `db_path` with sample repository/commit/file rows
/// for testing forward-only `v1 -> v2` migration upgrades.
pub fn create_legacy_v1_database(
    db_path: &Path,
    repo_id: &str,
    root_path: &str,
    last_indexed_commit: &str,
) {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent).expect("create db dir");
    }
    let mut conn = Connection::open(db_path).expect("open v1 db");
    gittracer_core::db::migrations::apply_migrations_up_to(&mut conn, db_path, 1)
        .expect("apply v1 schema");

    conn.execute(
        "INSERT INTO repositories (id, root_path, created_at, last_indexed_commit, index_version) VALUES (?1, ?2, '2026-01-01T10:00:00Z', ?3, 1);",
        params![repo_id, root_path, last_indexed_commit],
    )
    .expect("insert v1 repo");

    conn.execute(
        "INSERT INTO commits (repo_id, hash, author_name, author_email, authored_at, message_subject, message_body, parent_hashes_json, is_merge) VALUES (?1, ?2, 'GitTracer Fixture', 'fixture@gittracer.dev', '2026-01-01T10:00:00Z', 'chore: initialize project notes', '', '[]', 0);",
        params![repo_id, last_indexed_commit],
    )
    .expect("insert v1 commit");

    let file_id = gittracer_core::normalize::derive_provisional_file_id(repo_id, "notes.txt");
    conn.execute(
        "INSERT INTO files (file_id, repo_id, current_path, first_seen_commit, last_seen_commit) VALUES (?1, ?2, 'notes.txt', ?3, ?3);",
        params![file_id, repo_id, last_indexed_commit],
    )
    .expect("insert v1 file");

    conn.execute(
        "INSERT INTO commit_files (commit_hash, file_id, path_at_commit, change_type, diff_summary) VALUES (?1, ?2, 'notes.txt', 'add', NULL);",
        params![last_indexed_commit, file_id],
    )
    .expect("insert v1 commit_file");
}
