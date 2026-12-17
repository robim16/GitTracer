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

#[test]
fn cli_usage_errors_and_conflicts_normalize_to_exit_code_1_with_empty_stdout() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let other_dir = TempDir::new().expect("other dir");

    // Unknown flag with --json -> exit 1, empty stdout, JSON envelope on stderr
    let unknown_flag = Command::new(gittracer_bin())
        .args(["status", "--unknown-flag", "--json"])
        .output()
        .expect("run unknown flag");
    assert_eq!(unknown_flag.status.code(), Some(1));
    assert!(unknown_flag.stdout.is_empty());
    let err_json: Value = serde_json::from_slice(&unknown_flag.stderr).expect("json stderr");
    assert_eq!(err_json["api_version"], "0.1.0");
    assert_eq!(err_json["error"]["code"], "CliUsageError");

    // Missing subcommand -> exit 1, empty stdout
    let missing_sub = Command::new(gittracer_bin())
        .output()
        .expect("run no subcommand");
    assert_eq!(missing_sub.status.code(), Some(1));
    assert!(missing_sub.stdout.is_empty());
    assert!(!missing_sub.stderr.is_empty());

    // Conflicting [path] and --repo in `open` -> exit 1, empty stdout
    let conflict = Command::new(gittracer_bin())
        .arg("open")
        .arg(&repo_path)
        .arg("--repo")
        .arg(other_dir.path())
        .arg("--json")
        .output()
        .expect("run open conflict");
    assert_eq!(conflict.status.code(), Some(1));
    assert!(conflict.stdout.is_empty());
    let conflict_json: Value = serde_json::from_slice(&conflict.stderr).expect("conflict stderr");
    assert_eq!(conflict_json["error"]["code"], "CliUsageError");

    // Nonexistent path -> InvalidPath -> exit 1, empty stdout
    let missing_path = Command::new(gittracer_bin())
        .arg("open")
        .arg(other_dir.path().join("does-not-exist"))
        .arg("--json")
        .output()
        .expect("run missing path");
    assert_eq!(missing_path.status.code(), Some(1));
    assert!(missing_path.stdout.is_empty());
    let missing_json: Value =
        serde_json::from_slice(&missing_path.stderr).expect("missing path stderr");
    assert_eq!(missing_json["error"]["code"], "InvalidPath");
}

#[test]
fn cli_repo_not_found_and_bare_repo_return_exit_code_2_with_json_on_stderr() {
    let plain_dir = TempDir::new().expect("plain dir");
    let data_tmp = TempDir::new().expect("data dir");

    let not_found = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(plain_dir.path())
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run status non-repo");
    assert_eq!(not_found.status.code(), Some(2));
    assert!(not_found.stdout.is_empty());
    let nf_json: Value = serde_json::from_slice(&not_found.stderr).expect("nf stderr");
    assert_eq!(nf_json["api_version"], "0.1.0");
    assert_eq!(nf_json["error"]["code"], "RepoNotFound");

    let bare_dir = TempDir::new().expect("bare tmp");
    let bare_path = bare_dir.path().join("bare.git");
    Repository::init_bare(&bare_path).expect("init bare");

    let bare_out = Command::new(gittracer_bin())
        .arg("open")
        .arg(&bare_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run open bare");
    assert_eq!(bare_out.status.code(), Some(2));
    assert!(bare_out.stdout.is_empty());
    let bare_json: Value = serde_json::from_slice(&bare_out.stderr).expect("bare stderr");
    assert_eq!(bare_json["error"]["code"], "BareRepositoryUnsupported");
    assert!(!data_tmp.path().join("repos").exists());
}

#[test]
fn cli_corrupt_repo_and_blocked_data_dir_return_exit_code_10() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");

    // 1. Blocked GITTRACER_DATA_DIR (points to a regular file) -> exit 10 on open
    let blocking_file = data_tmp.path().join("not-a-dir");
    fs::write(&blocking_file, b"file").expect("write blocking file");

    let blocked_open = Command::new(gittracer_bin())
        .arg("open")
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", &blocking_file)
        .output()
        .expect("run open with blocked data dir");
    assert_eq!(blocked_open.status.code(), Some(10));
    assert!(blocked_open.stdout.is_empty());
    let blocked_json: Value = serde_json::from_slice(&blocked_open.stderr).expect("blocked stderr");
    assert_eq!(blocked_json["error"]["code"], "IoError");

    // 2. Corrupted .git/HEAD -> exit 10
    fs::write(repo_path.join(".git").join("HEAD"), b"corrupted\n").expect("corrupt HEAD");
    let corrupt_status = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(&repo_path)
        .arg("--json")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run status corrupt");
    assert_eq!(corrupt_status.status.code(), Some(10));
    assert!(corrupt_status.stdout.is_empty());
    let corrupt_json: Value = serde_json::from_slice(&corrupt_status.stderr).expect("corrupt json");
    assert_eq!(corrupt_json["error"]["code"], "GitError");
}

#[test]
fn cli_verbose_and_help_version_behave_per_contract() {
    let (_repo_tmp, repo_path) = build_simple_linear_repo();
    let data_tmp = TempDir::new().expect("data dir");
    fs::create_dir_all(repo_path.join("sub")).expect("mkdir sub");
    fs::write(repo_path.join("sub").join("untracked.txt"), b"hello\n").expect("write untracked");

    // Human --verbose includes technical diagnostic block and normalized relative path
    let verbose_human = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(&repo_path)
        .arg("--verbose")
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("run status verbose");
    assert_eq!(verbose_human.status.code(), Some(0));
    assert!(verbose_human.stderr.is_empty());
    let stdout_text = String::from_utf8(verbose_human.stdout).expect("utf8");
    assert!(stdout_text.contains("CORE_API_VERSION: 0.1.0"));
    assert!(stdout_text.contains("Directorio .git:"));
    assert!(stdout_text.contains("Directorio de datos:"));
    assert!(stdout_text.contains("Flags post-MVP:"));
    assert!(stdout_text.contains("sub/untracked.txt"));
    assert!(!stdout_text.contains("\x1b["));

    // Combined --json --verbose stays valid single JSON object on stdout
    let verbose_json = Command::new(gittracer_bin())
        .args(["status", "--repo"])
        .arg(&repo_path)
        .args(["--json", "--verbose"])
        .env("GITTRACER_DATA_DIR", data_tmp.path())
        .output()
        .expect("run status --json --verbose");
    assert_eq!(verbose_json.status.code(), Some(0));
    assert!(verbose_json.stderr.is_empty());
    let parsed: Value = serde_json::from_slice(&verbose_json.stdout).expect("valid single json");
    assert_eq!(
        parsed["worktree"]["entries"][0]["path"],
        "sub/untracked.txt"
    );

    // --help and --version exit 0 on stdout with empty stderr
    let help = Command::new(gittracer_bin())
        .arg("--help")
        .output()
        .expect("run --help");
    assert_eq!(help.status.code(), Some(0));
    assert!(help.stderr.is_empty());
    assert!(!help.stdout.is_empty());

    let version = Command::new(gittracer_bin())
        .arg("--version")
        .output()
        .expect("run --version");
    assert_eq!(version.status.code(), Some(0));
    assert!(version.stderr.is_empty());
    let version_text = String::from_utf8(version.stdout).expect("utf8");
    assert!(version_text.contains("CORE_API_VERSION 0.1.0"));
}
