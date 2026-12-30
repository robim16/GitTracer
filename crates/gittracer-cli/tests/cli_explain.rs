use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use serde_json::Value;
use tempfile::TempDir;

fn gittracer_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gittracer"))
}

fn create_explain_repo() -> (TempDir, PathBuf) {
    let temp = TempDir::new().expect("temp dir");
    let repo_path = temp.path().join("explain-fixture");
    fs::create_dir_all(repo_path.join("src")).expect("mkdir src");
    fs::create_dir_all(repo_path.join("docs")).expect("mkdir docs");

    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &opts).expect("init repo");
    {
        let mut cfg = repo.config().expect("cfg");
        cfg.set_bool("core.autocrlf", false).expect("autocrlf");
        cfg.set_str("core.eol", "lf").expect("eol");
    }

    let make_commit = |repo: &Repository,
                       path: &str,
                       content: &str,
                       author: &str,
                       email: &str,
                       epoch: i64,
                       msg: &str,
                       parents: &[&git2::Commit<'_>]| {
        fs::write(repo_path.join(path), content).expect("write");
        let mut idx = repo.index().expect("idx");
        idx.add_all([path], IndexAddOption::DEFAULT, None)
            .expect("add");
        idx.write().expect("write idx");
        let tree = repo.find_tree(idx.write_tree().expect("wt")).expect("tree");
        let sig = Signature::new(author, email, &Time::new(epoch, 0)).expect("sig");
        repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, parents)
            .expect("commit")
    };

    let c1_oid = make_commit(
        &repo,
        "src/auth.rs",
        "pub fn verify_token() -> bool { true }\n",
        "Alice Dev",
        "alice@gittracer.dev",
        1_767_261_600, // 2026-01-01T10:00:00Z
        "feat: add auth token verification",
        &[],
    );
    let c1 = repo.find_commit(c1_oid).expect("c1");

    let _c2_oid = make_commit(
        &repo,
        "docs/notes.md",
        "auth token guide for operators\n",
        "Bob Ops",
        "bob@gittracer.dev",
        1_767_693_600, // 2026-01-06T10:00:00Z
        "docs: auth token guide",
        &[&c1],
    );

    (temp, repo_path)
}

#[test]
fn cli_explain_human_json_verbose_filters_and_errors() {
    let (_repo_tmp, repo_path) = create_explain_repo();
    let data_tmp = TempDir::new().expect("data tmp");

    // 1. NotIndexed -> exit 2
    let unindexed = Command::new(gittracer_bin())
        .args(["explain", "auth token", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("explain unindexed");
    assert_eq!(unindexed.status.code(), Some(2));
    assert!(unindexed.stdout.is_empty());
    let err_json: Value = serde_json::from_slice(&unindexed.stderr).expect("err json");
    assert_eq!(err_json["error"]["code"], "NotIndexed");

    // Index full
    let idx = Command::new(gittracer_bin())
        .args(["index", "--full", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("index full");
    assert_eq!(idx.status.code(), Some(0));

    // 2. Human output with --verbose and NO_COLOR=1
    let human = Command::new(gittracer_bin())
        .args(["explain", "auth token", "--verbose", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("explain human");
    assert_eq!(human.status.code(), Some(0));
    assert!(human.stderr.is_empty());
    let stdout_txt = String::from_utf8_lossy(&human.stdout);
    assert!(stdout_txt.contains("Confianza:"));
    assert!(stdout_txt.contains("scores parciales:"));
    assert!(stdout_txt.contains("Pesos aplicados:"));
    assert!(!stdout_txt.contains("\x1b["));

    // 3. JSON output with strict --path, --author, --from, --to, --limit filters
    let filtered = Command::new(gittracer_bin())
        .args([
            "explain",
            "auth token",
            "--path",
            "src/auth.rs",
            "--author",
            "alice",
            "--from",
            "2026-01-01",
            "--to",
            "2026-01-02",
            "--limit",
            "5",
            "--json",
            "--repo",
        ])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("explain filtered");
    assert_eq!(filtered.status.code(), Some(0));
    let parsed: Value = serde_json::from_slice(&filtered.stdout).expect("json");
    assert_eq!(parsed["status"], "ok");
    assert_eq!(parsed["items"].as_array().expect("items").len(), 1);
    assert_eq!(parsed["items"][0]["path_at_commit"], "src/auth.rs");

    // 4. Unrelated query -> exit 0, not_found, low confidence, empty items
    let not_found = Command::new(gittracer_bin())
        .args(["explain", "xyznonexistenttoken999", "--json", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("explain not found");
    assert_eq!(not_found.status.code(), Some(0));
    let nf_json: Value = serde_json::from_slice(&not_found.stdout).expect("nf json");
    assert_eq!(nf_json["status"], "not_found");
    assert_eq!(nf_json["confidence"], "low");
    assert_eq!(nf_json["items"].as_array().expect("items").len(), 0);

    // 5. Validation errors -> exit 1 (InvalidQuery, InvalidDateRange, limit out of range)
    let empty_q = Command::new(gittracer_bin())
        .args(["explain", "   ", "--json", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("empty query");
    assert_eq!(empty_q.status.code(), Some(1));
    let eq_err: Value = serde_json::from_slice(&empty_q.stderr).expect("eq err");
    assert_eq!(eq_err["error"]["code"], "InvalidQuery");

    let bad_range = Command::new(gittracer_bin())
        .args([
            "explain",
            "auth",
            "--from",
            "2026-12-31",
            "--to",
            "2026-01-01",
            "--json",
            "--repo",
        ])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("bad range");
    assert_eq!(bad_range.status.code(), Some(1));
    let br_err: Value = serde_json::from_slice(&bad_range.stderr).expect("br err");
    assert_eq!(br_err["error"]["code"], "InvalidDateRange");

    // 6. PathNotFound -> exit 2
    let missing_path = Command::new(gittracer_bin())
        .args([
            "explain",
            "auth",
            "--path",
            "nope/missing.rs",
            "--json",
            "--repo",
        ])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("missing path");
    assert_eq!(missing_path.status.code(), Some(2));
    let mp_err: Value = serde_json::from_slice(&missing_path.stderr).expect("mp err");
    assert_eq!(mp_err["error"]["code"], "PathNotFound");
}

#[test]
fn cli_explain_warns_on_stderr_when_stale_and_fails_on_incompatible_vector_space() {
    let (_repo_tmp, repo_path) = create_explain_repo();
    let data_tmp = TempDir::new().expect("data tmp");

    let idx = Command::new(gittracer_bin())
        .args(["index", "--full", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("index full");
    assert_eq!(idx.status.code(), Some(0));

    // Incompatible model via env -> exit 2
    let incompat = Command::new(gittracer_bin())
        .args(["explain", "auth", "--json", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("GITTRACER_EMBEDDING_MODEL", "incompatible-model-v9")
        .output()
        .expect("explain incompat");
    assert_eq!(incompat.status.code(), Some(2));
    assert!(incompat.stdout.is_empty());
    let inc_err: Value = serde_json::from_slice(&incompat.stderr).expect("inc err");
    assert_eq!(inc_err["error"]["code"], "VectorIndexIncompatible");

    // Amend HEAD to mark index stale -> exit 0, warning on stderr, confidence <= medium
    let repo = Repository::open(&repo_path).expect("open git2");
    let head = repo.head().expect("head").peel_to_commit().expect("peel");
    let sig =
        Signature::new("Bob Ops", "bob@gittracer.dev", &Time::new(1_767_700_000, 0)).expect("sig");
    let _ = head
        .amend(
            Some("HEAD"),
            Some(&sig),
            Some(&sig),
            None,
            Some("docs: amended auth token guide"),
            None,
        )
        .expect("amend");

    let stale = Command::new(gittracer_bin())
        .args(["explain", "auth token", "--json", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("explain stale");
    assert_eq!(stale.status.code(), Some(0));
    let stderr_txt = String::from_utf8_lossy(&stale.stderr);
    assert!(stderr_txt.contains("desactualizado (stale)"));
    let parsed: Value = serde_json::from_slice(&stale.stdout).expect("stale json");
    assert_eq!(parsed["index_state"], "stale");
    assert_ne!(parsed["confidence"], "high");

    // Ensure no `.git/index.db` was created
    assert!(!Path::new(&repo_path).join(".git").join("index.db").exists());
}
