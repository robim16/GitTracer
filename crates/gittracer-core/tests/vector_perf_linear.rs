use std::fs;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature, Time};
use gittracer_core::{embedding_status, reindex, wait_for_index_job, IndexJobStatus, IndexMode};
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

#[test]
fn medium_fixture_full_and_incremental_vector_indexing_completes_without_quadratic_regression() {
    let _data_dir = ScopedDataDir::new();
    let temp = TempDir::new().expect("temp repo dir");
    let repo_path = temp.path().join("medium-perf");
    fs::create_dir_all(repo_path.join("src")).expect("create src");

    let mut opts = RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = Repository::init_opts(&repo_path, &opts).expect("init repo");
    {
        let mut cfg = repo.config().expect("cfg");
        cfg.set_bool("core.autocrlf", false).expect("autocrlf");
    }

    let total_commits: usize = 240;
    let mut parent_oid = None;
    for i in 0..total_commits {
        let rel = format!("src/mod_{}.rs", i % 12);
        let content = format!(
            "pub fn step_{i}() -> usize {{ {i} }}\n// evolution commit {i} for causal indexing\n"
        );
        fs::write(repo_path.join(&rel), content.as_bytes()).expect("write source");

        let mut index = repo.index().expect("index");
        index
            .add_path(std::path::Path::new(&rel))
            .expect("stage source");
        if i == 100 {
            // Include a binary asset once
            fs::write(repo_path.join("src/blob.bin"), [0u8, 1, 2, 0, 255]).expect("write bin");
            index
                .add_path(std::path::Path::new("src/blob.bin"))
                .expect("stage bin");
        }
        index.write().expect("write idx");
        let tree_oid = index.write_tree().expect("write tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        let sig = Signature::new(
            "Perf Fixture",
            "perf@gittracer.dev",
            &Time::new(1_767_261_600 + (i as i64) * 60, 0),
        )
        .expect("sig");
        let msg = format!("feat(mod_{}): update step {i}\n", i % 12);
        let commit_oid = match parent_oid {
            None => repo
                .commit(Some("HEAD"), &sig, &sig, &msg, &tree, &[])
                .expect("root"),
            Some(p) => {
                let parent = repo.find_commit(p).expect("parent");
                repo.commit(Some("HEAD"), &sig, &sig, &msg, &tree, &[&parent])
                    .expect("commit")
            }
        };
        parent_oid = Some(commit_oid);
    }

    let t0 = Instant::now();
    let job = reindex(&repo_path, IndexMode::Full).expect("full reindex");
    let finished = wait_for_index_job(&repo_path, &job.job.job_id, None).expect("wait");
    let elapsed_full = t0.elapsed();

    assert_eq!(finished.status, IndexJobStatus::Completed);
    assert_eq!(finished.processed_commits, total_commits as u64);

    let vstatus = embedding_status(&repo_path).expect("embedding status");
    assert!(vstatus.embeddings_count >= (total_commits * 2) as u64);
    assert_eq!(vstatus.pending_embeddings_count, 0);

    // Generous ceiling to avoid flakiness while catching obvious O(n^2) blowups
    assert!(
        elapsed_full.as_secs() < 60,
        "full indexing + embeddings of {total_commits} commits took {:?}",
        elapsed_full
    );

    // Incremental single commit must be dramatically faster than full
    fs::write(
        repo_path.join("src/mod_0.rs"),
        b"pub fn step_final() -> usize { 999 }\n",
    )
    .expect("write final");
    let mut index = repo.index().expect("index");
    index
        .add_all(["src/mod_0.rs"], IndexAddOption::DEFAULT, None)
        .expect("stage final");
    index.write().expect("write idx");
    let tree_oid = index.write_tree().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");
    let parent = repo
        .find_commit(parent_oid.expect("last oid"))
        .expect("parent");
    let sig = Signature::new(
        "Perf Fixture",
        "perf@gittracer.dev",
        &Time::new(1_767_999_999, 0),
    )
    .expect("sig");
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "feat(mod_0): final step\n",
        &tree,
        &[&parent],
    )
    .expect("final commit");

    let t1 = Instant::now();
    let inc_job = reindex(&repo_path, IndexMode::Incremental).expect("inc reindex");
    let inc_done = wait_for_index_job(&repo_path, &inc_job.job.job_id, None).expect("wait inc");
    let elapsed_inc = t1.elapsed();

    assert_eq!(inc_done.status, IndexJobStatus::Completed);
    assert_eq!(inc_done.processed_commits, 1);
    assert!(
        elapsed_inc < elapsed_full.max(std::time::Duration::from_secs(1)),
        "incremental ({elapsed_inc:?}) should be faster than full ({elapsed_full:?})"
    );
}
