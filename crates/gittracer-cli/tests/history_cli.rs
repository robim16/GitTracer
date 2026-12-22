use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use serde_json::Value;
use tempfile::TempDir;

fn gittracer_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gittracer"))
}

fn fixture_with_renames() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/with-renames")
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
fn cli_history_human_json_no_follow_and_errors() {
    let repo_path = fixture_with_renames();
    let data_tmp = TempDir::new().expect("data dir");
    let git_before = snapshot_git_dir(&repo_path.join(".git"));

    // NotIndexed -> exit 2, empty stdout
    let unindexed = Command::new(gittracer_bin())
        .args(["history", "pkg/core/gamma.txt", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run history unindexed");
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
        .expect("run index");
    assert_eq!(idx.status.code(), Some(0));

    // Human output highlighting renames without ANSI codes
    let human = Command::new(gittracer_bin())
        .args(["history", "pkg/core/gamma.txt", "--repo"])
        .arg(&repo_path)
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run history human");
    assert_eq!(human.status.code(), Some(0));
    let human_stdout = String::from_utf8_lossy(&human.stdout);
    assert!(human_stdout.contains("Historial de: pkg/core/gamma.txt"));
    assert!(human_stdout.contains("rename: lib/beta.txt -> pkg/core/gamma.txt"));
    assert!(human_stdout.contains("rename: src/alpha.txt -> lib/beta.txt"));
    assert!(!human_stdout.contains("\x1b["));

    // JSON output from original historical path
    let hist_json_out = Command::new(gittracer_bin())
        .args(["history", "src/alpha.txt", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run history json");
    assert_eq!(hist_json_out.status.code(), Some(0));
    let parsed: Value = serde_json::from_slice(&hist_json_out.stdout).expect("parse history json");
    assert_eq!(parsed["api_version"], "0.3.0");
    assert_eq!(parsed["resolved_current_path"], "pkg/core/gamma.txt");
    assert_eq!(parsed["follow_renames"], true);
    assert_eq!(parsed["total_entries"], 5);
    assert_eq!(parsed["is_stale"], false);

    // --no-follow returns exact path only
    let no_follow_out = Command::new(gittracer_bin())
        .args(["history", "src/alpha.txt", "--no-follow", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run history no-follow");
    assert_eq!(no_follow_out.status.code(), Some(0));
    let nf_parsed: Value = serde_json::from_slice(&no_follow_out.stdout).expect("parse nf json");
    assert_eq!(nf_parsed["follow_renames"], false);
    assert_eq!(nf_parsed["total_entries"], 2);

    // PathNotFound -> exit 2, empty stdout
    let missing = Command::new(gittracer_bin())
        .args(["history", "nope/file.txt", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run history missing");
    assert_eq!(missing.status.code(), Some(2));
    assert!(missing.stdout.is_empty());
    let missing_err: Value = serde_json::from_slice(&missing.stderr).expect("missing err json");
    assert_eq!(missing_err["error"]["code"], "PathNotFound");

    // InvalidPath -> exit 1, empty stdout
    let invalid = Command::new(gittracer_bin())
        .args(["history", "../secret", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run history invalid");
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());

    // `.git` must be completely untouched
    let git_after = snapshot_git_dir(&repo_path.join(".git"));
    assert_eq!(git_before, git_after);
}

#[test]
fn cli_history_warns_on_stderr_when_index_is_stale_and_exits_zero() {
    let repo_tmp = TempDir::new().expect("repo tmp");
    let data_tmp = TempDir::new().expect("data tmp");
    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head("main");
    let repo = Repository::init_opts(repo_tmp.path(), &init_opts).expect("init");
    let sig = Signature::new("A", "a@example.com", &Time::new(1_767_000_000, 0)).expect("sig");
    fs::write(repo_tmp.path().join("doc.txt"), b"hello\n").expect("write");
    let mut idx = repo.index().expect("idx");
    idx.add_all(["doc.txt"], IndexAddOption::DEFAULT, None)
        .expect("add");
    idx.write().expect("write idx");
    let tree = repo.find_tree(idx.write_tree().expect("wt")).expect("tree");
    let c1_oid = repo
        .commit(Some("HEAD"), &sig, &sig, "init doc", &tree, &[])
        .expect("commit");

    let run_idx = Command::new(gittracer_bin())
        .args(["index", "--full", "--repo"])
        .arg(repo_tmp.path())
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("index");
    assert_eq!(run_idx.status.code(), Some(0));

    let c1 = repo.find_commit(c1_oid).expect("c1");
    let _ = c1
        .amend(
            Some("HEAD"),
            Some(&sig),
            Some(&sig),
            None,
            Some("amend doc"),
            Some(&tree),
        )
        .expect("amend");

    let stale_out = Command::new(gittracer_bin())
        .args(["history", "doc.txt", "--repo"])
        .arg(repo_tmp.path())
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("history stale");
    assert_eq!(stale_out.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&stale_out.stderr);
    assert!(stderr.contains("desactualizado (stale)"));
    let parsed: Value = serde_json::from_slice(&stale_out.stdout).expect("stale json");
    assert_eq!(parsed["is_stale"], true);
}
