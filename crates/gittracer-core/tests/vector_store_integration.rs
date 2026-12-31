mod support;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use git2::{IndexAddOption, Repository, Signature, Time};
use gittracer_core::db::open_read_write_and_migrate;
use gittracer_core::{
    commit_summary, embedding_status, index_embeddings, index_status, open_repo, reindex,
    remove_repo_index, wait_for_index_job, CoreError, DeterministicLocalProvider,
    EmbeddingObjectType, EmbeddingProvider, IndexJobStatus, IndexMode, SqliteVectorStore,
    VectorStore, MAX_DIFF_SUMMARY_BYTES_PER_COMMIT, MAX_DIFF_SUMMARY_BYTES_PER_FILE,
    TRUNCATED_MARKER,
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

struct CountingProvider {
    inner: DeterministicLocalProvider,
    calls: Arc<AtomicUsize>,
    fail_after_calls: Option<usize>,
    return_bad_dims: bool,
}

impl EmbeddingProvider for CountingProvider {
    fn provider_id(&self) -> &str {
        self.inner.provider_id()
    }

    fn model(&self) -> &str {
        self.inner.model()
    }

    fn dims(&self) -> usize {
        self.inner.dims()
    }

    fn embed_batch(&self, inputs: &[&str]) -> Result<Vec<Vec<f32>>, CoreError> {
        let call_num = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(limit) = self.fail_after_calls {
            if call_num > limit {
                return Err(CoreError::EmbeddingProviderError {
                    provider: self.provider_id().to_owned(),
                    message: "Fallo simulado de cuota/red.".to_owned(),
                    retryable: true,
                });
            }
        }
        let mut vecs = self.inner.embed_batch(inputs)?;
        if self.return_bad_dims && !vecs.is_empty() {
            vecs[0].push(0.5);
        }
        Ok(vecs)
    }
}

#[test]
fn full_and_incremental_embedding_pipeline_is_idempotent_and_uses_cache() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();

    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full reindex");
    let finished = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");
    assert_eq!(finished.status, IndexJobStatus::Completed);

    // Every commit file should now carry a non-empty bounded diff_summary
    let summary =
        commit_summary(&fixture.repo_path, &fixture.commit_hashes[1]).expect("commit summary");
    assert_eq!(summary.files.len(), 1);
    let diff_text = summary.files[0]
        .diff_summary
        .as_deref()
        .expect("diff_summary populated");
    assert!(diff_text.contains("notes.txt"));
    assert!(diff_text.len() <= MAX_DIFF_SUMMARY_BYTES_PER_FILE);

    let vstatus = embedding_status(&fixture.repo_path).expect("embedding status");
    assert!(vstatus.db_exists);
    assert_eq!(
        vstatus.schema_version,
        Some(gittracer_core::CURRENT_SCHEMA_VERSION)
    );
    assert!(vstatus.embeddings_count >= 6); // 3 commit messages + 3 diff summaries
    assert_eq!(vstatus.pending_embeddings_count, 0);

    // Re-running with counting provider must make 0 embed_batch calls (100% cache/existing hit)
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = CountingProvider {
        inner: DeterministicLocalProvider::default(),
        calls: Arc::clone(&calls),
        fail_after_calls: None,
        return_bad_dims: false,
    };
    let stats_noop = index_embeddings(&fixture.repo_path, &counter, false).expect("noop reembed");
    assert_eq!(stats_noop.embedded_count, 0);
    assert_eq!(stats_noop.pending_count, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // Append one commit and run incremental reindex
    let _new_hash = support::append_commit(
        &fixture.repo_path,
        "notes.txt",
        "line 1\nline 2\nline 3\nline 4: causal vector check\n",
        "feat: add causal vector check\n",
        1_767_520_800,
    );
    let inc_job = reindex(&fixture.repo_path, IndexMode::Incremental).expect("inc reindex");
    let inc_done =
        wait_for_index_job(&fixture.repo_path, &inc_job.job.job_id, None).expect("wait inc");
    assert_eq!(inc_done.status, IndexJobStatus::Completed);
    assert_eq!(inc_done.processed_commits, 1);

    let vstatus_after = embedding_status(&fixture.repo_path).expect("embedding status after inc");
    assert_eq!(vstatus_after.embeddings_count, vstatus.embeddings_count + 2);
    assert_eq!(vstatus_after.pending_embeddings_count, 0);
}

#[test]
fn binary_files_and_giant_diffs_are_bounded_without_raw_binary_bytes() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let repo = Repository::open(&fixture.repo_path).expect("open repo");

    // Add a binary file with NUL bytes and a giant text file (>30 KB) plus 5 more large files (>16 KB commit total)
    // Prefix with `a_` so the binary delta is processed before generated files exhaust the 16 KB commit cap.
    let bin_bytes: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x00, 0x01, 0x02, 0x00, 0xFF];
    fs::write(fixture.repo_path.join("a_logo.bin"), &bin_bytes).expect("write bin");

    let mut big_lines = String::new();
    for i in 0..400 {
        big_lines.push_str(&format!(
            "line-{i:04}: payload payload payload payload payload payload\n"
        ));
    }
    let mut staged = vec!["a_logo.bin".to_owned()];
    for file_idx in 0..6 {
        let name = format!("gen_{file_idx}.txt");
        fs::write(fixture.repo_path.join(&name), big_lines.as_bytes()).expect("write big text");
        staged.push(name);
    }

    let mut idx = repo.index().expect("index");
    idx.add_all(
        staged.iter().map(String::as_str),
        IndexAddOption::DEFAULT,
        None,
    )
    .expect("stage");
    idx.write().expect("write idx");
    let tree_oid = idx.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");
    let parent = repo.head().expect("head").peel_to_commit().expect("peel");
    let sig = Signature::new(
        "Fixture",
        "fixture@gittracer.dev",
        &Time::new(1_767_600_000, 0),
    )
    .expect("sig");
    let commit_oid = repo
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "chore: add binary and generated files\n",
            &tree,
            &[&parent],
        )
        .expect("commit");

    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full reindex");
    let done = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");
    assert_eq!(done.status, IndexJobStatus::Completed);

    let cs = commit_summary(&fixture.repo_path, &commit_oid.to_string()).expect("commit summary");
    let mut total_bytes: usize = 0;
    let mut saw_binary_marker = false;
    let mut saw_truncated_marker = false;
    for f in &cs.files {
        if let Some(ref ds) = f.diff_summary {
            assert!(
                !ds.contains('\0'),
                "diff_summary must never contain NUL byte"
            );
            assert!(
                ds.len() <= MAX_DIFF_SUMMARY_BYTES_PER_FILE,
                "file {} exceeded 4 KB cap ({} bytes)",
                f.path_at_commit,
                ds.len()
            );
            total_bytes += ds.len();
            if f.path_at_commit == "a_logo.bin" {
                assert!(
                    ds.starts_with("[binary]"),
                    "binary file must be marked: {ds}"
                );
                saw_binary_marker = true;
            }
            if ds.ends_with(TRUNCATED_MARKER) {
                saw_truncated_marker = true;
            }
        }
    }
    assert!(saw_binary_marker);
    assert!(saw_truncated_marker);
    assert!(
        total_bytes <= MAX_DIFF_SUMMARY_BYTES_PER_COMMIT,
        "commit total {total_bytes} exceeded 16 KB cap"
    );
}

#[test]
fn partial_provider_failure_preserves_relational_index_and_resumes_cleanly() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_merge_commit_fixture();

    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full reindex");
    let done = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");
    assert_eq!(done.status, IndexJobStatus::Completed);

    // Clear vectors so we can test a failing provider directly from scratch
    let handle = open_repo(&fixture.repo_path).expect("open");
    let db_path = Path::new(&handle.data_dir).join("index.db");
    {
        let (mut conn, _) = open_read_write_and_migrate(&db_path, false).expect("rw");
        let mut store = SqliteVectorStore::new(&mut conn);
        store.delete_repo_vectors(&handle.repo_id).expect("clear");
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let failing = CountingProvider {
        inner: DeterministicLocalProvider::default(),
        calls: Arc::clone(&calls),
        fail_after_calls: Some(0), // fail on very first batch
        return_bad_dims: false,
    };
    let err = index_embeddings(&fixture.repo_path, &failing, false).expect_err("must fail");
    assert!(matches!(
        err,
        CoreError::EmbeddingProviderError {
            retryable: true,
            ..
        }
    ));

    // Relational index MUST stay intact
    let idx_status = index_status(&fixture.repo_path).expect("index status");
    assert_eq!(idx_status.indexed_commits_count, 6);

    // Resume with healthy provider
    let healthy = DeterministicLocalProvider::default();
    let stats = index_embeddings(&fixture.repo_path, &healthy, false).expect("resume ok");
    assert!(stats.embedded_count > 0);
    assert_eq!(stats.pending_count, 0);
}

#[test]
fn detects_model_and_dimension_mismatch_and_allows_explicit_rebuild() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full");
    let _ = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");

    // Different model & dims with rebuild=false must fail with VectorIndexIncompatible
    let other_provider = DeterministicLocalProvider::new("other-model-v2", 128);
    let err = index_embeddings(&fixture.repo_path, &other_provider, false)
        .expect_err("incompatible model/dims must fail");
    assert!(matches!(
        err,
        CoreError::VectorIndexIncompatible(ref m)
            if m.stored_dims == 64 && m.requested_dims == 128
    ));

    // Relational index remains completely intact
    assert_eq!(
        index_status(&fixture.repo_path)
            .expect("status")
            .indexed_commits_count,
        3
    );

    // Bad dims returned by provider triggers EmbeddingDimensionMismatch on rebuild
    let bad_provider = CountingProvider {
        inner: DeterministicLocalProvider::new("bad-dims-model", 32),
        calls: Arc::new(AtomicUsize::new(0)),
        fail_after_calls: None,
        return_bad_dims: true,
    };
    let dim_err =
        index_embeddings(&fixture.repo_path, &bad_provider, true).expect_err("bad dims must fail");
    assert!(matches!(
        dim_err,
        CoreError::EmbeddingDimensionMismatch {
            expected_dims: 32,
            actual_dims: 33
        }
    ));

    // Explicit rebuild=true with valid provider succeeds cleanly
    let rebuilt = index_embeddings(&fixture.repo_path, &other_provider, true).expect("rebuild ok");
    assert_eq!(rebuilt.dims, 128);
    assert_eq!(rebuilt.pending_count, 0);
}

#[test]
fn vector_search_returns_deterministic_cosine_ranking_and_cleans_on_remove() {
    let _data_dir = ScopedDataDir::new();
    let fixture = support::create_simple_linear_fixture();
    let job = reindex(&fixture.repo_path, IndexMode::Full).expect("full");
    let _ = wait_for_index_job(&fixture.repo_path, &job.job.job_id, None).expect("wait");

    let handle = open_repo(&fixture.repo_path).expect("open");
    let db_path = Path::new(&handle.data_dir).join("index.db");
    let provider = DeterministicLocalProvider::default();
    let query_vec = provider
        .embed_batch(&["clarify linear milestone"])
        .expect("embed query")
        .pop()
        .expect("vec");

    {
        let (mut conn, _) = open_read_write_and_migrate(&db_path, false).expect("rw");
        let store = SqliteVectorStore::new(&mut conn);
        let hits = store
            .search(
                &handle.repo_id,
                &query_vec,
                3,
                Some(EmbeddingObjectType::CommitMessage),
            )
            .expect("search");
        assert!(!hits.is_empty());
        assert_eq!(hits[0].object_key, fixture.commit_hashes[2]);
        assert!(hits[0].score > 0.5);

        // Wrong query vector dims must return EmbeddingDimensionMismatch
        let err = store
            .search(&handle.repo_id, &[0.1_f32, 0.2], 3, None)
            .expect_err("wrong dims");
        assert!(matches!(
            err,
            CoreError::EmbeddingDimensionMismatch {
                expected_dims: 64,
                actual_dims: 2
            }
        ));
    }

    // remove_repo_index must delete DB, vectors, and cache directory completely
    let removed = remove_repo_index(&fixture.repo_path).expect("remove repo index");
    assert!(removed.removed);
    assert!(!db_path.exists());
}
