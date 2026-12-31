use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn gittracer_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gittracer"))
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

fn run_cli(data_dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(gittracer_bin())
        .args(args)
        .env("GITTRACER_DATA_DIR", data_dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("run gittracer cli")
}

#[test]
fn cli_restore_preview_apply_guard_and_errors() {
    let (_repo_tmp, repo_path) = clone_fixture("with-renames");
    let data_tmp = TempDir::new().expect("data tmp");
    let repo_str = repo_path.to_str().expect("repo path str");
    let manifest = fixture_manifest("with-renames");
    let c1 = manifest["commits"][0]["hash"].as_str().expect("c1");

    // Index full first
    let idx = run_cli(data_tmp.path(), &["--repo", repo_str, "index", "--full"]);
    assert_eq!(idx.status.code(), Some(0));

    // 1. Default (--preview) -> exit 0, JSON contains preview_id and rename_detected
    let preview_out = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "pkg/core/gamma.txt",
            "--to",
            c1,
            "--json",
        ],
    );
    assert_eq!(preview_out.status.code(), Some(0));
    let preview_json: Value = serde_json::from_slice(&preview_out.stdout).expect("preview json");
    let preview_id = preview_json["preview_id"]
        .as_str()
        .expect("preview_id")
        .to_owned();
    assert!(preview_json["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .any(|w| w["code"] == "rename_detected"));

    // 2. --apply WITHOUT --preview-id -> exit 3, no mutation
    let no_pid = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "pkg/core/gamma.txt",
            "--to",
            c1,
            "--apply",
        ],
    );
    assert_eq!(no_pid.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&no_pid.stderr).contains("PreviewRequired"));

    // 3. --yes alone NEVER mutates
    let yes_only = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "pkg/core/gamma.txt",
            "--to",
            c1,
            "--yes",
        ],
    );
    assert_eq!(yes_only.status.code(), Some(0));
    assert!(fs::read_to_string(repo_path.join("pkg/core/gamma.txt"))
        .expect("gamma")
        .contains("gamma lineage header"));

    // 4. --apply --preview-id <id> -> exit 0, commit attributed
    let applied = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "pkg/core/gamma.txt",
            "--to",
            c1,
            "--apply",
            "--preview-id",
            &preview_id,
            "--message",
            "Restaurar desde CLI",
            "--json",
        ],
    );
    assert_eq!(applied.status.code(), Some(0));
    let applied_json: Value = serde_json::from_slice(&applied.stdout).expect("applied json");
    assert!(applied_json["commit_message"]
        .as_str()
        .expect("msg")
        .contains("asistido por gitTracer"));

    // 5. Reusing consumed preview_id -> exit 3
    let reused = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "pkg/core/gamma.txt",
            "--to",
            c1,
            "--apply",
            "--preview-id",
            &preview_id,
        ],
    );
    assert_eq!(reused.status.code(), Some(3));

    // 6. PathNotFound -> exit 2
    let missing = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "restore",
            "no/such/file.txt",
            "--to",
            c1,
        ],
    );
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn cli_revert_partial_and_dirty_worktree_exit_codes() {
    let (_repo_tmp, repo_path) = clone_fixture("dirty-worktree");
    let data_tmp = TempDir::new().expect("data tmp");
    let repo_str = repo_path.to_str().expect("repo path str");
    let manifest = fixture_manifest("dirty-worktree");
    let c2 = manifest["commits"][1]["hash"].as_str().expect("c2");
    let c3 = manifest["commits"][2]["hash"].as_str().expect("c3");

    let idx = run_cli(data_tmp.path(), &["--repo", repo_str, "index", "--full"]);
    assert_eq!(idx.status.code(), Some(0));

    // 1. Preview revert-partial on dirty file -> exit 0 + DirtyWorktree warning
    let prev_dirty = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "revert-partial",
            c3,
            "--paths",
            "src/tracked_dirty.txt",
            "--json",
        ],
    );
    assert_eq!(prev_dirty.status.code(), Some(0));
    let dirty_json: Value = serde_json::from_slice(&prev_dirty.stdout).expect("dirty json");
    let dirty_pid = dirty_json["preview_id"].as_str().expect("pid").to_owned();
    assert!(dirty_json["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .any(|w| w["code"] == "dirty_worktree"));

    // 2. Apply on dirty target -> exit 3
    let fail_dirty = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "revert-partial",
            c3,
            "--paths",
            "src/tracked_dirty.txt",
            "--apply",
            "--preview-id",
            &dirty_pid,
        ],
    );
    assert_eq!(fail_dirty.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&fail_dirty.stderr).contains("DirtyWorktree"));

    // 3. Preview & apply revert-partial on ONLY src/clean.txt leaves src/extra.txt and dirty files intact
    let prev_clean = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "revert-partial",
            c2,
            "--paths",
            "src/clean.txt",
            "--json",
        ],
    );
    assert_eq!(prev_clean.status.code(), Some(0));
    let clean_json: Value = serde_json::from_slice(&prev_clean.stdout).expect("clean json");
    let clean_pid = clean_json["preview_id"].as_str().expect("pid").to_owned();

    let apply_clean = run_cli(
        data_tmp.path(),
        &[
            "--repo",
            repo_str,
            "revert-partial",
            c2,
            "--paths",
            "src/clean.txt",
            "--apply",
            "--preview-id",
            &clean_pid,
            "--json",
        ],
    );
    assert_eq!(apply_clean.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(repo_path.join("src/clean.txt")).expect("clean"),
        "clean line 1\nclean line 2\n"
    );
    assert!(fs::read_to_string(repo_path.join("src/extra.txt"))
        .expect("extra")
        .contains("extra line 3 v2"));
    assert!(repo_path.join("untracked_note.txt").exists());
}
