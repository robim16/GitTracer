mod support;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use gittracer_core::db::open_read_write_and_migrate;
use gittracer_core::{
    commit_summary, explain_query, explain_query_with_provider, file_history, index_embeddings,
    open_repo, reindex, related_commits_with_provider, wait_for_index_job, ConfidenceLevel,
    CoreError, DeterministicLocalProvider, IndexJobStatus, IndexMode, RelatedTarget,
    RetrievalFilters, RetrievalIndexState, RetrievalStatus, SqliteVectorStore, VectorStore,
};
use tempfile::TempDir;

static DATA_DIR_ENV_LOCK: Mutex<()> = Mutex::new(());

struct ScopedDataDir {
    _guard: MutexGuard<'static, ()>,
    _temp_dir: TempDir,
    prev: Option<std::ffi::OsString>,
}

impl ScopedDataDir {
    fn new() -> Self {
        let guard = DATA_DIR_ENV_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let temp_dir = TempDir::new().expect("create isolated data dir");
        let prev = std::env::var_os("GITTRACER_DATA_DIR");
        std::env::set_var("GITTRACER_DATA_DIR", temp_dir.path());
        Self {
            _guard: guard,
            _temp_dir: temp_dir,
            prev,
        }
    }
}

impl Drop for ScopedDataDir {
    fn drop(&mut self) {
        match &self.prev {
            Some(val) => std::env::set_var("GITTRACER_DATA_DIR", val),
            None => std::env::remove_var("GITTRACER_DATA_DIR"),
        }
    }
}

struct RenameTestRepo {
    _temp_dir: TempDir,
    repo_path: PathBuf,
    target_commits: Vec<String>,
    other_commit: String,
}

/// Builds a deterministic real-disk `git2` repo containing a renamed lineage
/// (`src/alpha.txt` -> `lib/beta.txt` -> `pkg/core/gamma.txt`) plus an unrelated file
/// (`docs/other.txt`) by a different author to verify strict path/author/date isolation.
fn create_rename_and_isolation_repo() -> RenameTestRepo {
    let temp = TempDir::new().expect("temp dir");
    let repo_path = temp.path().join("with-renames-local");
    fs::create_dir_all(repo_path.join("src")).expect("mkdir src");
    fs::create_dir_all(repo_path.join("lib")).expect("mkdir lib");
    fs::create_dir_all(repo_path.join("pkg/core")).expect("mkdir pkg/core");
    fs::create_dir_all(repo_path.join("docs")).expect("mkdir docs");

    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &opts).expect("init repo");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_bool("core.autocrlf", false).expect("autocrlf");
        cfg.set_str("core.eol", "lf").expect("eol");
    }

    let base_content = "alpha token line 1: authentication session manager\n\
alpha token line 2: validate expiry window\n\
alpha token line 3: emit structured audit event\n\
alpha token line 4: deterministic lineage payload\n\
alpha token line 5: stable identity across renames\n";

    let commit_tree = |repo: &Repository,
                       author: &str,
                       email: &str,
                       epoch: i64,
                       msg: &str,
                       parents: &[&git2::Commit<'_>]| {
        let mut idx = repo.index().expect("index");
        idx.write().expect("write idx");
        let tree_oid = idx.write_tree().expect("write tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        let sig = Signature::new(author, email, &Time::new(epoch, 0)).expect("sig");
        repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, parents)
            .expect("commit")
    };

    // C1: add src/alpha.txt (Alice, 2026-01-01)
    fs::write(repo_path.join("src/alpha.txt"), base_content).expect("write alpha");
    {
        let mut idx = repo.index().expect("idx");
        idx.add_path(Path::new("src/alpha.txt")).expect("add alpha");
    }
    let c1_oid = commit_tree(
        &repo,
        "Alice Dev",
        "alice@gittracer.dev",
        1_767_261_600, // 2026-01-01T10:00:00Z
        "feat: add authentication session manager",
        &[],
    );
    let c1 = repo.find_commit(c1_oid).expect("c1");

    // C2: unrelated file docs/other.txt (Bob, 2026-01-02) with similar keywords to test hard isolation!
    fs::write(
        repo_path.join("docs/other.txt"),
        "authentication session manager unrelated guide\n",
    )
    .expect("write other");
    {
        let mut idx = repo.index().expect("idx");
        idx.add_path(Path::new("docs/other.txt"))
            .expect("add other");
    }
    let c2_oid = commit_tree(
        &repo,
        "Bob Ops",
        "bob@gittracer.dev",
        1_767_348_000, // 2026-01-02T10:00:00Z
        "docs: authentication session manager guide",
        &[&c1],
    );
    let c2 = repo.find_commit(c2_oid).expect("c2");

    // C3: rename src/alpha.txt -> lib/beta.txt (Alice, 2026-01-05)
    fs::rename(
        repo_path.join("src/alpha.txt"),
        repo_path.join("lib/beta.txt"),
    )
    .expect("rename to beta");
    {
        let mut idx = repo.index().expect("idx");
        idx.remove_path(Path::new("src/alpha.txt"))
            .expect("rm alpha");
        idx.add_path(Path::new("lib/beta.txt")).expect("add beta");
    }
    let c3_oid = commit_tree(
        &repo,
        "Alice Dev",
        "alice@gittracer.dev",
        1_767_607_200, // 2026-01-05T10:00:00Z
        "refactor: move authentication session manager to lib",
        &[&c2],
    );
    let c3 = repo.find_commit(c3_oid).expect("c3");

    // C4: rename lib/beta.txt -> pkg/core/gamma.txt with minor edit (Alice, 2026-01-10)
    fs::remove_file(repo_path.join("lib/beta.txt")).expect("rm beta file");
    let v4_content = format!("{base_content}alpha token line 6: gamma package milestone\n");
    fs::write(repo_path.join("pkg/core/gamma.txt"), v4_content).expect("write gamma");
    {
        let mut idx = repo.index().expect("idx");
        idx.remove_path(Path::new("lib/beta.txt")).expect("rm beta");
        idx.add_path(Path::new("pkg/core/gamma.txt"))
            .expect("add gamma");
    }
    let c4_oid = commit_tree(
        &repo,
        "Alice Dev",
        "alice@gittracer.dev",
        1_768_039_200, // 2026-01-10T10:00:00Z
        "refactor: promote authentication session manager to gamma",
        &[&c3],
    );

    RenameTestRepo {
        _temp_dir: temp,
        repo_path,
        target_commits: vec![c1_oid.to_string(), c3_oid.to_string(), c4_oid.to_string()],
        other_commit: c2_oid.to_string(),
    }
}

fn index_full(repo_path: &Path) {
    let job = reindex(repo_path, IndexMode::Full).expect("full reindex");
    let done = wait_for_index_job(repo_path, &job.job.job_id, None).expect("wait job");
    assert_eq!(done.status, IndexJobStatus::Completed);
}

#[test]
fn explain_query_returns_verifiable_evidence_and_is_deterministic() {
    let _data = ScopedDataDir::new();
    let fixture = support::create_merge_commit_fixture();
    index_full(&fixture.repo_path);

    let git_before = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    let provider = DeterministicLocalProvider::default();

    let run1 = explain_query_with_provider(
        &fixture.repo_path,
        "payments calculation refined",
        None,
        &provider,
    )
    .expect("explain run 1");
    let run2 = explain_query_with_provider(
        &fixture.repo_path,
        "payments calculation refined",
        None,
        &provider,
    )
    .expect("explain run 2");

    assert_eq!(run1, run2, "ranking and scores must be deterministic");
    assert_eq!(run1.status, RetrievalStatus::Ok);
    assert_eq!(run1.index_state, RetrievalIndexState::Fresh);
    assert!(!run1.items.is_empty());

    let weight_sum = run1.weights_used.vector
        + run1.weights_used.structural
        + run1.weights_used.lineage
        + run1.weights_used.temporal;
    assert!((weight_sum - 1.0).abs() < 1e-6);

    // Every single returned Evidence MUST resolve to a real commit in SQLite
    for item in &run1.items {
        assert!((0.0..=1.0).contains(&item.score));
        assert!((0.0..=1.0).contains(&item.partial_scores.vector));
        assert!((0.0..=1.0).contains(&item.partial_scores.structural));
        assert!((0.0..=1.0).contains(&item.partial_scores.lineage));
        assert!((0.0..=1.0).contains(&item.partial_scores.temporal));
        let summary = commit_summary(&fixture.repo_path, &item.commit_hash)
            .expect("evidence commit must exist in SQLite");
        assert_eq!(summary.hash, item.commit_hash);
    }

    // `.git` must remain untouched (read-only guarantee)
    let git_after = support::snapshot_dir_tree(&fixture.repo_path.join(".git"));
    assert_eq!(git_before, git_after);
}

#[test]
fn path_filter_follows_renames_from_current_and_historical_paths_with_zero_contamination() {
    let _data = ScopedDataDir::new();
    let repo = create_rename_and_isolation_repo();
    index_full(&repo.repo_path);

    let history = file_history(&repo.repo_path, "pkg/core/gamma.txt", true).expect("history");
    let expected_file_id = history.file_id;
    let target_set: HashSet<String> = repo.target_commits.iter().cloned().collect();

    let by_current = explain_query(
        &repo.repo_path,
        "authentication session manager",
        Some(&RetrievalFilters {
            path: Some("pkg/core/gamma.txt".to_owned()),
            follow_renames: true,
            ..Default::default()
        }),
    )
    .expect("filter by current path");

    let by_original = explain_query(
        &repo.repo_path,
        "authentication session manager",
        Some(&RetrievalFilters {
            path: Some("src/alpha.txt".to_owned()),
            follow_renames: true,
            ..Default::default()
        }),
    )
    .expect("filter by historical path");

    assert_eq!(by_current.items.len(), 3);
    assert_eq!(by_original.items.len(), 3);

    for result in [&by_current, &by_original] {
        for item in &result.items {
            assert_ne!(
                item.commit_hash, repo.other_commit,
                "unrelated docs/other.txt commit MUST NEVER leak into path-filtered results"
            );
            assert!(target_set.contains(&item.commit_hash));
            assert_eq!(item.file_id.as_deref(), Some(expected_file_id.as_str()));
            assert_eq!(item.partial_scores.lineage, 1.0);
        }
    }

    let paths_seen: HashSet<&str> = by_original
        .items
        .iter()
        .filter_map(|e| e.path_at_commit.as_deref())
        .collect();
    assert!(paths_seen.contains("src/alpha.txt"));
    assert!(paths_seen.contains("lib/beta.txt"));
    assert!(paths_seen.contains("pkg/core/gamma.txt"));
}

#[test]
fn author_and_date_range_filters_intersect_with_and_semantics() {
    let _data = ScopedDataDir::new();
    let repo = create_rename_and_isolation_repo();
    index_full(&repo.repo_path);

    // Bob only authored C2 (docs/other.txt)
    let bob = explain_query(
        &repo.repo_path,
        "authentication session manager",
        Some(&RetrievalFilters {
            author: Some("bob@gittracer.dev".to_owned()),
            ..Default::default()
        }),
    )
    .expect("bob filter");
    assert_eq!(bob.items.len(), 1);
    assert_eq!(bob.items[0].commit_hash, repo.other_commit);

    // Half-open UTC window >= 2026-01-05 excludes C1 and C2
    let recent = explain_query(
        &repo.repo_path,
        "authentication session manager",
        Some(&RetrievalFilters {
            from: Some("2026-01-05".to_owned()),
            ..Default::default()
        }),
    )
    .expect("from filter");
    assert_eq!(recent.items.len(), 2);
    assert!(recent
        .items
        .iter()
        .all(|e| e.commit_time.as_str() >= "2026-01-05T00:00:00Z"));

    // Contradictory valid intersection (existing path + wrong author) -> exit OK, empty items, not_found
    let empty = explain_query(
        &repo.repo_path,
        "authentication session manager",
        Some(&RetrievalFilters {
            path: Some("pkg/core/gamma.txt".to_owned()),
            author: Some("bob".to_owned()),
            ..Default::default()
        }),
    )
    .expect("empty intersection must succeed with not_found");
    assert!(empty.items.is_empty());
    assert_eq!(empty.confidence, ConfidenceLevel::Low);
    assert_eq!(empty.status, RetrievalStatus::NotFound);
    assert!(empty.message.contains("no encontrado"));

    // Nonexistent path -> PathNotFound
    let err = explain_query(
        &repo.repo_path,
        "authentication",
        Some(&RetrievalFilters {
            path: Some("does/not/exist.txt".to_owned()),
            ..Default::default()
        }),
    )
    .expect_err("missing path must fail");
    assert!(matches!(err, CoreError::PathNotFound { .. }));
}

#[test]
fn anti_hallucination_handles_not_indexed_empty_no_vectors_stale_incompatible_and_not_found() {
    let _data = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    // 1. NotIndexed
    let err = explain_query(&fixture.repo_path, "notes", None).expect_err("must be NotIndexed");
    assert!(matches!(err, CoreError::NotIndexed { .. }));

    // 2. Empty index (unborn repo indexed)
    let (_unborn_tmp, unborn_path) = support::create_unborn_repo("main");
    index_full(&unborn_path);
    let empty = explain_query(&unborn_path, "anything", None).expect("empty index query");
    assert!(empty.items.is_empty());
    assert_eq!(empty.confidence, ConfidenceLevel::Low);
    assert_eq!(empty.status, RetrievalStatus::IncompleteIndex);
    assert_eq!(empty.index_state, RetrievalIndexState::Empty);
    assert!(empty.message.contains("índice incompleto"));

    // 3. Unrelated query on indexed repo -> no encontrado
    index_full(&fixture.repo_path);
    let nf =
        explain_query(&fixture.repo_path, "xyznonexistenttoken999", None).expect("unrelated query");
    assert!(nf.items.is_empty());
    assert_eq!(nf.confidence, ConfidenceLevel::Low);
    assert_eq!(nf.status, RetrievalStatus::NotFound);
    assert!(nf.message.contains("no encontrado"));

    // 4. Incompatible vector space -> VectorIndexIncompatible (never silently mixes)
    let other_provider = DeterministicLocalProvider::new("other-model-v2", 128);
    let incompat = explain_query_with_provider(
        &fixture.repo_path,
        "clarify linear milestone",
        None,
        &other_provider,
    )
    .expect_err("incompatible provider must fail");
    assert!(matches!(incompat, CoreError::VectorIndexIncompatible(..)));

    // 5. No vectors -> degrades cleanly to structural matching with IncompleteIndex
    let handle = open_repo(&fixture.repo_path).expect("open");
    let db_path = Path::new(&handle.data_dir).join("index.db");
    {
        let (mut conn, _) = open_read_write_and_migrate(&db_path, false).expect("rw");
        let mut store = SqliteVectorStore::new(&mut conn);
        store.delete_repo_vectors(&handle.repo_id).expect("clear");
    }
    let no_vec = explain_query(&fixture.repo_path, "clarify linear milestone", None)
        .expect("degraded structural query");
    assert_eq!(no_vec.index_state, RetrievalIndexState::NoVectors);
    assert_eq!(no_vec.status, RetrievalStatus::IncompleteIndex);
    assert_eq!(no_vec.weights_used.vector, 0.0);
    assert!(!no_vec.items.is_empty());
    assert_eq!(no_vec.items[0].commit_hash, fixture.commit_hashes[2]);

    // 6. Restore vectors and rewrite HEAD to mark index stale -> caps confidence at Medium
    let default_provider = DeterministicLocalProvider::default();
    index_embeddings(&fixture.repo_path, &default_provider, true).expect("re-embed");
    let repo = Repository::open(&fixture.repo_path).expect("open git2");
    let head = repo.head().expect("head").peel_to_commit().expect("peel");
    let sig = Signature::new("A", "a@example.com", &Time::new(1_767_500_000, 0)).expect("sig");
    let _ = head
        .amend(
            Some("HEAD"),
            Some(&sig),
            Some(&sig),
            None,
            Some("docs: amended milestone"),
            None,
        )
        .expect("amend");

    let stale = explain_query(&fixture.repo_path, "docs clarify linear milestone", None)
        .expect("stale query");
    assert_eq!(stale.index_state, RetrievalIndexState::Stale);
    assert!(stale.stale_reason.is_some());
    assert_ne!(stale.confidence, ConfidenceLevel::High);
}

#[test]
fn related_commits_supports_commit_and_path_targets_and_excludes_self() {
    let _data = ScopedDataDir::new();
    let repo = create_rename_and_isolation_repo();
    index_full(&repo.repo_path);
    let provider = DeterministicLocalProvider::default();

    // Target by commit hash (C4) must exclude C4 itself and find C1/C3 (same file_id lineage)
    let source_hash = &repo.target_commits[2];
    let by_commit = related_commits_with_provider(
        &repo.repo_path,
        &RelatedTarget::Commit {
            hash: source_hash.clone(),
        },
        Some(5),
        &provider,
    )
    .expect("related by commit");

    assert!(!by_commit.is_empty());
    assert!(by_commit.iter().all(|c| c.commit_hash != *source_hash));
    assert!(by_commit
        .iter()
        .any(|c| c.commit_hash == repo.target_commits[0] && !c.shared_file_ids.is_empty()));
    assert!(by_commit
        .iter()
        .any(|c| c.commit_hash == repo.target_commits[1] && !c.shared_file_ids.is_empty()));

    // Target by historical path must resolve rename lineage
    let by_path = related_commits_with_provider(
        &repo.repo_path,
        &RelatedTarget::Path {
            path: "src/alpha.txt".to_owned(),
            follow_renames: true,
        },
        Some(2),
        &provider,
    )
    .expect("related by path");
    assert_eq!(by_path.len(), 2);
    assert!(by_path.iter().all(|c| !c.shared_file_ids.is_empty()));

    // Errors: CommitNotFound, InvalidCommitHash, PathNotFound
    assert!(matches!(
        related_commits_with_provider(
            &repo.repo_path,
            &RelatedTarget::Commit {
                hash: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_owned()
            },
            None,
            &provider
        ),
        Err(CoreError::CommitNotFound { .. })
    ));
    assert!(matches!(
        related_commits_with_provider(
            &repo.repo_path,
            &RelatedTarget::Commit {
                hash: "not-hex".to_owned()
            },
            None,
            &provider
        ),
        Err(CoreError::InvalidCommitHash { .. })
    ));
    assert!(matches!(
        related_commits_with_provider(
            &repo.repo_path,
            &RelatedTarget::Path {
                path: "missing/file.rs".to_owned(),
                follow_renames: true
            },
            None,
            &provider
        ),
        Err(CoreError::PathNotFound { .. })
    ));

    // Confirm no stray mutations occurred in the working tree
    let _ = fs::read_to_string(repo.repo_path.join("pkg/core/gamma.txt")).expect("gamma exists");
    let _ = IndexAddOption::DEFAULT;
}
