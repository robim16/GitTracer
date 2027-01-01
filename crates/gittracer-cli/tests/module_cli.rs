use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_gittracer")
}

fn multi_module_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("repos")
        .join("multi-module")
}

#[test]
fn module_cli_supports_list_detail_json_empty_range_and_error_exit_codes() {
    let data_dir = TempDir::new().expect("temp data dir");
    let repo = multi_module_repo();
    assert!(repo.exists(), "multi-module fixture missing");

    // 1. NotIndexed -> exit code 2
    let not_idx = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["module", "--list", "--repo"])
        .arg(&repo)
        .output()
        .expect("run not indexed");
    assert_eq!(not_idx.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&not_idx.stderr).contains("NotIndexed"));

    // 2. Index multi-module fixture
    let idx = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["index", "--full", "--repo"])
        .arg(&repo)
        .output()
        .expect("run index");
    assert_eq!(
        idx.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&idx.stderr)
    );

    // 3. --list human and --json
    let list_human = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .env("NO_COLOR", "1")
        .args(["module", "--list", "--repo"])
        .arg(&repo)
        .output()
        .expect("run module --list");
    assert_eq!(list_human.status.code(), Some(0));
    let list_stdout = String::from_utf8_lossy(&list_human.stdout);
    assert!(list_stdout.contains("crates/auth"));
    assert!(list_stdout.contains("crates/billing"));
    assert!(list_stdout.contains("docs"));
    assert!(list_stdout.contains("root"));

    let list_json = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["module", "--list", "--json", "--repo"])
        .arg(&repo)
        .output()
        .expect("run module --list --json");
    assert_eq!(list_json.status.code(), Some(0));
    let parsed_list: Value = serde_json::from_slice(&list_json.stdout).expect("valid list json");
    assert_eq!(parsed_list["modules"].as_array().map(Vec::len), Some(4));

    // 4. Detail view (human + --json) for crates/auth
    let detail_human = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .env("NO_COLOR", "1")
        .args(["module", "crates/auth", "--repo"])
        .arg(&repo)
        .output()
        .expect("run module crates/auth");
    assert_eq!(detail_human.status.code(), Some(0));
    let detail_txt = String::from_utf8_lossy(&detail_human.stdout);
    assert!(detail_txt.contains("Ownership objetivo:"));
    assert!(detail_txt.contains("alice@gittracer.dev"));
    assert!(detail_txt.contains("[cross-module:"));
    assert!(detail_txt.contains("Clusters básicos relacionados:"));

    let detail_json = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["module", "crates/auth", "--json", "--repo"])
        .arg(&repo)
        .output()
        .expect("run module crates/auth --json");
    assert_eq!(detail_json.status.code(), Some(0));
    let parsed_detail: Value =
        serde_json::from_slice(&detail_json.stdout).expect("valid detail json");
    assert_eq!(parsed_detail["evolution"]["commit_count"], 3);
    assert_eq!(parsed_detail["evolution"]["cross_module_commit_count"], 1);
    assert_eq!(parsed_detail["ownership"]["total_commits"], 3);
    assert_eq!(
        parsed_detail["evolution"]["clusters"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    // 5. Empty valid range -> exit code 0
    let empty = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args([
            "module",
            "crates/auth",
            "--from",
            "2030-01-01",
            "--to",
            "2030-12-31",
            "--repo",
        ])
        .arg(&repo)
        .output()
        .expect("run empty range");
    assert_eq!(empty.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&empty.stdout)
        .contains("Sin commits en el rango temporal consultado."));

    // 6. ModuleNotFound -> exit code 2
    let missing = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["module", "no-existe", "--repo"])
        .arg(&repo)
        .output()
        .expect("run missing module");
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("ModuleNotFound"));

    // 7. InvalidDateRange -> exit code 1
    let bad_range = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args([
            "module",
            "crates/auth",
            "--from",
            "2027-12-31",
            "--to",
            "2027-01-01",
            "--repo",
        ])
        .arg(&repo)
        .output()
        .expect("run bad range");
    assert_eq!(bad_range.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_range.stderr).contains("InvalidDateRange"));

    // 8. Mutually exclusive --list and <NAME> -> exit code 1
    let conflict = Command::new(cli_bin())
        .env("GITTRACER_DATA_DIR", data_dir.path())
        .args(["module", "crates/auth", "--list", "--repo"])
        .arg(&repo)
        .output()
        .expect("run conflict");
    assert_eq!(conflict.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("CliUsageError"));
}
