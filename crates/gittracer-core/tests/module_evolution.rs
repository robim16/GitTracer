use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use git2::{IndexAddOption, Repository, Signature, Time};
use gittracer_core::{
    list_modules, module_evolution, ownership_stats, reindex, resolve_module_config_path,
    wait_for_index_job, CoreError, IndexJobStatus, IndexMode, ModuleConfig, ModuleRule,
    ModuleSource, OwnershipTarget,
};
use tempfile::TempDir;

static DATA_DIR_LOCK: Mutex<()> = Mutex::new(());

struct EnvGuard {
    prev: Option<std::ffi::OsString>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl EnvGuard {
    fn set_data_dir(path: &Path) -> Self {
        let lock = DATA_DIR_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let prev = std::env::var_os("GITTRACER_DATA_DIR");
        std::env::set_var("GITTRACER_DATA_DIR", path);
        Self { prev, _lock: lock }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match self.prev.take() {
            Some(v) => std::env::set_var("GITTRACER_DATA_DIR", v),
            None => std::env::remove_var("GITTRACER_DATA_DIR"),
        }
    }
}

fn fixture_multi_module_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("repos")
        .join("multi-module")
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create dst dir");
    for entry in fs::read_dir(src).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

fn full_index(repo_path: &Path) {
    let handle = reindex(repo_path, IndexMode::Full).expect("start full reindex");
    let done = wait_for_index_job(repo_path, &handle.job.job_id, None).expect("wait job");
    assert_eq!(done.status, IndexJobStatus::Completed, "{:?}", done.error);
}

#[test]
fn multi_module_list_evolution_ownership_and_clusters_match_manifest() {
    let data_tmp = TempDir::new().expect("temp data dir");
    let _env = EnvGuard::set_data_dir(data_tmp.path());

    let repo_path = fixture_multi_module_path();
    assert!(
        repo_path.exists(),
        "fixture multi-module missing at {}",
        repo_path.display()
    );

    // Before indexing, all module APIs must return NotIndexed.
    assert!(matches!(
        list_modules(&repo_path),
        Err(CoreError::NotIndexed { .. })
    ));
    assert!(matches!(
        module_evolution(&repo_path, "crates/auth", None, None),
        Err(CoreError::NotIndexed { .. })
    ));
    assert!(matches!(
        ownership_stats(
            &repo_path,
            OwnershipTarget::Module("crates/auth".into()),
            None,
            None
        ),
        Err(CoreError::NotIndexed { .. })
    ));

    full_index(&repo_path);

    // --- US1: list_modules ---
    let modules = list_modules(&repo_path).expect("list modules");
    let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, vec!["crates/auth", "crates/billing", "docs", "root"]);

    let root = modules.iter().find(|m| m.name == "root").expect("root mod");
    assert!(root.is_root);
    assert_eq!(root.source, ModuleSource::Root);
    assert_eq!(root.commit_count, 2); // C1, C7
    assert_eq!(root.file_count, 2); // Cargo.toml, README.md

    let auth = modules
        .iter()
        .find(|m| m.name == "crates/auth")
        .expect("auth mod");
    assert!(!auth.is_root);
    assert_eq!(auth.source, ModuleSource::Heuristic);
    assert_eq!(auth.commit_count, 3); // C2, C3, C5 (C8 rename attributed to destination crates/billing)
    assert_eq!(auth.file_count, 2); // lib.rs, tokens.rs

    let billing = modules
        .iter()
        .find(|m| m.name == "crates/billing")
        .expect("billing mod");
    assert_eq!(billing.commit_count, 4); // C4, C5, C8, C9
    assert_eq!(billing.file_count, 3); // ledger.rs, lib.rs, tokens.rs

    let docs = modules.iter().find(|m| m.name == "docs").expect("docs mod");
    assert_eq!(docs.commit_count, 3); // C6, C7, C10
    assert_eq!(docs.file_count, 1);

    // --- US2: module_evolution ---
    let auth_ev = module_evolution(&repo_path, "crates/auth", None, None).expect("auth evolution");
    assert_eq!(auth_ev.commit_count, 3);
    assert_eq!(auth_ev.cross_module_commit_count, 1); // C5
    assert_eq!(auth_ev.unique_file_count, 2);
    assert_eq!(auth_ev.unique_author_count, 2); // alice@gittracer.dev (merged case) + bob@gittracer.dev

    let c5_auth = auth_ev
        .commits
        .iter()
        .find(|c| c.cross_module)
        .expect("cross-module commit in auth");
    assert_eq!(
        c5_auth.touched_modules,
        vec!["crates/auth".to_owned(), "crates/billing".to_owned()]
    );
    assert_eq!(c5_auth.files_in_module, vec!["crates/auth/src/lib.rs"]);

    let billing_ev =
        module_evolution(&repo_path, "crates/billing", None, None).expect("billing evolution");
    assert_eq!(billing_ev.commit_count, 4);
    assert_eq!(billing_ev.cross_module_commit_count, 1); // C5
    assert!(billing_ev
        .commits
        .iter()
        .any(|c| c.message_subject.contains("move token validation")));

    // Empty valid range returns Ok with empty lists (exit code 0 semantics).
    let empty_ev = module_evolution(
        &repo_path,
        "crates/auth",
        Some("2030-01-01"),
        Some("2030-12-31"),
    )
    .expect("empty date range ok");
    assert_eq!(empty_ev.commit_count, 0);
    assert!(empty_ev.commits.is_empty());
    assert!(empty_ev.clusters.is_empty());

    // Error cases
    assert!(matches!(
        module_evolution(&repo_path, "does-not-exist", None, None),
        Err(CoreError::ModuleNotFound { .. })
    ));
    assert!(matches!(
        module_evolution(
            &repo_path,
            "crates/auth",
            Some("2026-12-31"),
            Some("2026-01-01")
        ),
        Err(CoreError::InvalidDateRange { .. })
    ));

    // --- US3: ownership_stats ---
    let auth_ow = ownership_stats(
        &repo_path,
        OwnershipTarget::Module("crates/auth".into()),
        None,
        None,
    )
    .expect("auth ownership");
    assert_eq!(auth_ow.total_commits, 3);
    assert_eq!(auth_ow.total_file_touches, 4); // C2(2) + C3(1) + C5(1)
    assert_eq!(auth_ow.authors.len(), 2);
    assert_eq!(auth_ow.authors[0].author_email, "alice@gittracer.dev");
    assert_eq!(auth_ow.authors[0].unique_commits, 2);
    assert_eq!(auth_ow.authors[0].files_touched, 3);
    let score_sum: f64 = auth_ow.authors.iter().map(|a| a.ownership_score).sum();
    assert!((score_sum - 100.0).abs() <= 0.02, "sum={score_sum}");

    // Distinct email with same display name remains separate (docs: Carol vs Alice alt).
    let root_ow = ownership_stats(
        &repo_path,
        OwnershipTarget::Module("root".into()),
        None,
        None,
    )
    .expect("root ownership");
    let root_emails: Vec<&str> = root_ow
        .authors
        .iter()
        .map(|a| a.author_email.as_str())
        .collect();
    assert!(root_emails.contains(&"alice@gittracer.dev"));
    assert!(root_emails.contains(&"alice.alt@external.dev"));

    // Path ownership follows rename lineage (tokens.rs across auth -> billing).
    let token_ow = ownership_stats(
        &repo_path,
        OwnershipTarget::Path("crates/billing/src/tokens.rs".into()),
        None,
        None,
    )
    .expect("path ownership following rename");
    assert_eq!(token_ow.total_commits, 4); // C2, C3, C8, C9
    assert_eq!(token_ow.authors.len(), 2);
    assert!(matches!(
        ownership_stats(
            &repo_path,
            OwnershipTarget::Path("missing/file.rs".into()),
            None,
            None
        ),
        Err(CoreError::PathNotFound { .. })
    ));

    // Empty date range ownership returns 0 totals, no NaN.
    let empty_ow = ownership_stats(
        &repo_path,
        OwnershipTarget::Module("crates/auth".into()),
        Some("2030-01-01"),
        Some("2030-12-31"),
    )
    .expect("empty ownership");
    assert_eq!(empty_ow.total_commits, 0);
    assert_eq!(empty_ow.total_file_touches, 0);
    assert!(empty_ow.authors.is_empty());

    // --- US4: deterministic clustering ---
    assert_eq!(auth_ev.clusters.len(), 1);
    assert_eq!(auth_ev.clusters[0].commit_hashes.len(), 3); // C2, C3, C5
    assert_eq!(billing_ev.clusters.len(), 2); // [C4, C5] and [C8, C9]
    let docs_ev = module_evolution(&repo_path, "docs", None, None).expect("docs ev");
    assert_eq!(docs_ev.clusters.len(), 1); // [C6, C7]; C10 isolated
    let root_ev = module_evolution(&repo_path, "root", None, None).expect("root ev");
    assert_eq!(root_ev.clusters.len(), 0); // C1 and C7 are 8 days apart (>7d)
}

#[test]
fn explicit_empty_module_incremental_idempotency_and_rule_change_detection() {
    let data_tmp = TempDir::new().expect("temp data dir");
    let repo_tmp = TempDir::new().expect("temp repo dir");
    let _env = EnvGuard::set_data_dir(data_tmp.path());

    let repo_path = repo_tmp.path().join("multi-module");
    copy_dir_recursive(&fixture_multi_module_path(), &repo_path);

    let handle = gittracer_core::open_repo(&repo_path).expect("open copied repo");
    let cfg_path = resolve_module_config_path(&handle.repo_id).expect("resolve cfg path");
    let cfg = ModuleConfig {
        container_prefixes: vec![
            "crates".to_owned(),
            "packages".to_owned(),
            "apps".to_owned(),
        ],
        rules: vec![ModuleRule {
            name: "empty-mod".to_owned(),
            path_prefix: "future-area/".to_owned(),
        }],
        cluster_window_days: 7,
    };
    fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).expect("ser")).expect("write cfg");

    full_index(&repo_path);

    let modules = list_modules(&repo_path).expect("list with explicit empty");
    let empty_mod = modules
        .iter()
        .find(|m| m.name == "empty-mod")
        .expect("empty-mod present");
    assert_eq!(empty_mod.source, ModuleSource::Explicit);
    assert_eq!(empty_mod.commit_count, 0);
    assert_eq!(empty_mod.file_count, 0);

    let empty_ow = ownership_stats(
        &repo_path,
        OwnershipTarget::Module("empty-mod".into()),
        None,
        None,
    )
    .expect("ownership on empty explicit module");
    assert_eq!(empty_ow.total_commits, 0);
    assert!(empty_ow.authors.is_empty());

    // Append one commit in docs and run incremental reindex twice (must stay idempotent).
    let repo = Repository::open(&repo_path).expect("open repo");
    fs::write(
        repo_path.join("docs/architecture.md"),
        b"# Architecture\n\nIncremental update.\n",
    )
    .expect("write doc");
    let mut index = repo.index().expect("index");
    index
        .add_all(["docs/architecture.md"], IndexAddOption::DEFAULT, None)
        .expect("stage");
    index.write().expect("write idx");
    let tree = repo
        .find_tree(index.write_tree().expect("write tree"))
        .expect("tree");
    let parent = repo
        .head()
        .expect("head")
        .peel_to_commit()
        .expect("peel head");
    let sig = Signature::new(
        "Carol Diaz",
        "carol@example.org",
        &Time::new(1_777_197_600, 0),
    )
    .expect("sig");
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "docs: incremental architecture note",
        &tree,
        &[&parent],
    )
    .expect("commit");

    let inc1 = reindex(&repo_path, IndexMode::Incremental).expect("inc1");
    let done1 = wait_for_index_job(&repo_path, &inc1.job.job_id, None).expect("wait inc1");
    assert_eq!(done1.status, IndexJobStatus::Completed);

    let docs_after_1 = module_evolution(&repo_path, "docs", None, None).expect("docs 1");

    let inc2 = reindex(&repo_path, IndexMode::Incremental).expect("inc2");
    let done2 = wait_for_index_job(&repo_path, &inc2.job.job_id, None).expect("wait inc2");
    assert_eq!(done2.status, IndexJobStatus::Completed);

    let docs_after_2 = module_evolution(&repo_path, "docs", None, None).expect("docs 2");
    assert_eq!(docs_after_1.commit_count, docs_after_2.commit_count);
    assert_eq!(docs_after_1.clusters, docs_after_2.clusters);
    assert_eq!(docs_after_2.commit_count, 4);

    // Changing rules_fingerprint must cause incremental reindex to reject with StaleIndexRequiresFull.
    let updated_cfg = ModuleConfig {
        cluster_window_days: 14,
        ..cfg
    };
    fs::write(
        &cfg_path,
        serde_json::to_string_pretty(&updated_cfg).expect("ser2"),
    )
    .expect("write cfg2");
    assert!(matches!(
        reindex(&repo_path, IndexMode::Incremental),
        Err(CoreError::StaleIndexRequiresFull { .. })
    ));

    // Malformed modules.json must surface InvalidModuleConfig.
    fs::write(&cfg_path, "{ not valid json").expect("write bad json");
    assert!(matches!(
        list_modules(&repo_path),
        Err(CoreError::InvalidModuleConfig { .. })
    ));
}
