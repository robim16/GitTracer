use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use serde_json::Value;
use tempfile::TempDir;

fn gittracer_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gittracer"))
}

fn build_simple_linear_repo() -> (TempDir, PathBuf) {
    let temp = TempDir::new().expect("temp dir");
    let repo_path = temp.path().join("simple-linear");
    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &init_opts).expect("init repo");

    let sig = Signature::new(
        "GitTracer Fixture",
        "fixture@gittracer.dev",
        &Time::new(1_767_434_400, 0),
    )
    .expect("signature");

    fs::write(repo_path.join("notes.txt"), b"line 1\n").expect("write notes");
    let mut index = repo.index().expect("index");
    index
        .add_all(["notes.txt"], IndexAddOption::DEFAULT, None)
        .expect("add");
    index.write().expect("write index");
    let tree_id = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_id).expect("find tree");
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "docs: clarify linear milestone",
        &tree,
        &[],
    )
    .expect("commit");
    (temp, repo_path)
}

fn snapshot_git_dir(git_dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .expect("read dir")
            .map(|e| e.expect("entry").path())
            .collect();
        entries.sort();
        for p in entries {
            let rel = p
                .strip_prefix(base)
                .expect("strip")
                .to_string_lossy()
                .replace('\\', "/");
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let len = fs::metadata(&p).expect("meta").len();
                out.push(format!("{rel}:{len}"));
            }
        }
    }
    walk(git_dir, git_dir, &mut files);
    files
}

#[test]
fn cli_open_explicit_path_human_and_isolated_data_dir() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");
    let git_before = snapshot_git_dir(&repo_path.join(".git"));

    let out = Command::new(gittracer_bin())
        .arg("open")
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run gittracer open");

    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "stderr must be empty on success");
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    assert!(stdout.contains("simple-linear"));
    assert!(!stdout.contains("\x1b["));

    let git_after = snapshot_git_dir(&repo_path.join(".git"));
    assert_eq!(git_before, git_after, ".git must stay unchanged");
}

#[test]
fn cli_open_json_and_default_cwd_produce_matching_repo_id() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");

    let out_cwd = Command::new(gittracer_bin())
        .args(["open", "--json"])
        .current_dir(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run gittracer open from cwd");

    assert_eq!(out_cwd.status.code(), Some(0));
    assert!(out_cwd.stderr.is_empty());
    let json_cwd: Value = serde_json::from_slice(&out_cwd.stdout).expect("parse stdout json");

    assert_eq!(json_cwd["api_version"], "0.1.0");
    assert_eq!(json_cwd["name"], "simple-linear");
    assert_eq!(json_cwd["is_worktree"], false);
    assert_eq!(json_cwd["feature_flags"]["multimedia"], false);
    assert_eq!(json_cwd["feature_flags"]["ci_diagnostics"], false);
    assert_eq!(json_cwd["feature_flags"]["operator_mode"], false);
    assert!(json_cwd["opened_at_utc"]
        .as_str()
        .is_some_and(|s| s.ends_with('Z')));

    let out_flag = Command::new(gittracer_bin())
        .args(["--repo"])
        .arg(&repo_path)
        .args(["open", "--json"])
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run gittracer --repo open --json");

    assert_eq!(out_flag.status.code(), Some(0));
    let json_flag: Value = serde_json::from_slice(&out_flag.stdout).expect("parse flag json");
    assert_eq!(json_cwd["repo_id"], json_flag["repo_id"]);
}

#[test]
fn cli_status_before_and_after_open_json_matches_contract() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");

    let before = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run status before open");

    assert_eq!(before.status.code(), Some(0));
    assert!(before.stderr.is_empty());
    let json_before: Value = serde_json::from_slice(&before.stdout).expect("json before");
    assert_eq!(json_before["api_version"], "0.1.0");
    assert_eq!(json_before["workspace_initialized"], false);
    assert_eq!(json_before["index_state"], "not_indexed");
    assert_eq!(json_before["head_branch"], "main");
    assert_eq!(json_before["is_unborn"], false);
    assert_eq!(json_before["is_detached"], false);
    assert_eq!(
        json_before["head_commit"]["commit_time_utc"],
        "2026-01-03T10:00:00Z"
    );
    assert_eq!(json_before["worktree"]["is_clean"], true);
    assert_eq!(json_before["feature_flags"]["multimedia"], false);
    assert_eq!(json_before["feature_flags"]["ci_diagnostics"], false);
    assert_eq!(json_before["feature_flags"]["operator_mode"], false);
    assert!(json_before["checked_at_utc"]
        .as_str()
        .is_some_and(|s| s.ends_with('Z')));
    assert!(
        !data_tmp.path().join("repos").exists(),
        "status must not initialize workspace directories"
    );

    let open_out = Command::new(gittracer_bin())
        .arg("open")
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run open");
    assert_eq!(open_out.status.code(), Some(0));

    let after = Command::new(gittracer_bin())
        .args(["status", "--json"])
        .current_dir(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run status after open");

    assert_eq!(after.status.code(), Some(0));
    assert!(after.stderr.is_empty());
    let json_after: Value = serde_json::from_slice(&after.stdout).expect("json after");
    assert_eq!(json_after["workspace_initialized"], true);
    assert_eq!(json_after["repo_id"], json_before["repo_id"]);
}

#[test]
fn cli_status_human_output_is_in_spanish_and_respects_no_color() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");

    let out = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run status human");

    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    assert!(stdout.contains("simple-linear"));
    assert!(stdout.contains("No inicializado"));
    assert!(stdout.contains("Sin indexar"));
    assert!(stdout.contains("Limpio"));
    assert!(!stdout.contains("\x1b["));
}
