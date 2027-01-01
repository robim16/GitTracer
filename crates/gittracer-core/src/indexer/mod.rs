pub mod diff_summary;
pub mod walker;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use git2::Repository;

use crate::data_dir::{
    read_workspace_initialized, remove_repo_data_dir, resolve_index_db_path, resolve_repo_data_dir,
    upsert_workspace_meta,
};
use crate::db::module_repo::{
    index_modules_incremental, read_module_index_meta, rebuild_modules_and_clusters,
};
use crate::db::{
    ensure_repository_row, finish_job_failed, get_job_by_id, insert_job_running,
    mark_job_completed, open_read_only_if_exists, open_read_write_and_migrate, read_db_summary,
    recover_orphaned_running_jobs, replace_full_index_keep_running, set_last_indexed_commit,
    update_job_progress, upsert_commit_chunk, CommitWriteRecord, FinalizeIndexJobParams,
};
use crate::error::CoreError;
use crate::model::{
    HeadCommit, IndexJobHandle, IndexJobInfo, IndexJobStatus, IndexMode, IndexState, IndexStatus,
    RemoveRepoIndexResult, StaleReason,
};
use crate::modules::{load_effective_module_rules, EffectiveModuleRules};
use crate::normalize::host_path_to_string;
use crate::repo::{discover_non_bare_repo, map_git_error, read_head_state, DiscoveredRepo};
use crate::time_utc::now_utc_iso8601;
use crate::vector::{run_embedding_pipeline, EmbeddingConfig};
use crate::version::CORE_API_VERSION;

use self::walker::{collect_walk_oids, evaluate_index_ancestry, extract_commit_record};

const COMMIT_CHUNK_SIZE: usize = 32;

static JOB_COUNTER: AtomicU64 = AtomicU64::new(1);
static ACTIVE_JOBS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn active_jobs_map() -> &'static Mutex<HashMap<String, String>> {
    ACTIVE_JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

struct ActiveJobGuard {
    repo_id: String,
    job_id: String,
}

impl Drop for ActiveJobGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = active_jobs_map().lock() {
            if guard.get(&self.repo_id).map(String::as_str) == Some(self.job_id.as_str()) {
                guard.remove(&self.repo_id);
            }
        }
    }
}

fn try_register_active_job(repo_id: &str, job_id: &str) -> Result<ActiveJobGuard, CoreError> {
    let mut guard = active_jobs_map().lock().map_err(|_| CoreError::IoError {
        operation: "lock_job_coordinator".to_owned(),
        message: "Error interno al bloquear el coordinador de trabajos de indexación.".to_owned(),
    })?;

    if let Some(existing) = guard.get(repo_id) {
        return Err(CoreError::IndexJobInProgress {
            repo_id: repo_id.to_owned(),
            job_id: existing.clone(),
        });
    }

    guard.insert(repo_id.to_owned(), job_id.to_owned());
    Ok(ActiveJobGuard {
        repo_id: repo_id.to_owned(),
        job_id: job_id.to_owned(),
    })
}

fn active_job_id_in_process(repo_id: &str) -> Option<String> {
    active_jobs_map()
        .lock()
        .ok()
        .and_then(|guard| guard.get(repo_id).cloned())
}

fn next_job_id(repo_id: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
    let short_repo: String = repo_id.chars().take(12).collect();
    format!("job-{short_repo}-{millis}-{seq}")
}

/// Starts full or incremental indexing in a non-blocking background thread and returns a [`JobId`] handle.
pub fn reindex(path: &Path, mode: IndexMode) -> Result<IndexJobHandle, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    let _ = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let repo_id = discovered.repo_id.clone();

    if let Some(existing_job_id) = active_job_id_in_process(&repo_id) {
        return Err(CoreError::IndexJobInProgress {
            repo_id,
            job_id: existing_job_id,
        });
    }

    let db_path = resolve_index_db_path(&repo_id)?;
    // Fail fast on malformed modules.json before creating or mutating any index job.
    let module_rules = load_effective_module_rules(&repo_id)?;
    let mut base_commit_for_incremental: Option<String> = None;

    if mode == IndexMode::Incremental {
        let Some((ro_conn, version)) = open_read_only_if_exists(&db_path)? else {
            return Err(CoreError::NotIndexed {
                path: host_path_to_string(&discovered.canonical_root),
            });
        };
        let summary = read_db_summary(&ro_conn, &repo_id, version)?;
        let has_completed_job = summary
            .last_job
            .as_ref()
            .is_some_and(|j| j.status == IndexJobStatus::Completed);
        let ancestry = evaluate_index_ancestry(
            &discovered.repo,
            &discovered.git_dir,
            summary.last_indexed_commit.as_deref(),
            has_completed_job,
        )?;
        if ancestry.index_state == IndexState::Stale {
            return Err(CoreError::StaleIndexRequiresFull {
                repo_id,
                reason: stale_reason_message(ancestry.stale_reason).to_owned(),
            });
        }
        if version >= 6 {
            let stored_meta = read_module_index_meta(&ro_conn, &repo_id)?;
            if let Some(meta) = stored_meta {
                if meta.rules_fingerprint != module_rules.rules_fingerprint {
                    return Err(CoreError::StaleIndexRequiresFull {
                        repo_id,
                        reason: "las reglas de módulos cambiaron desde la última indexación. Ejecuta 'gittracer index --full'".to_owned(),
                    });
                }
            }
        }
        base_commit_for_incremental = summary.last_indexed_commit;
    }

    let job_id = next_job_id(&repo_id);
    let active_guard = try_register_active_job(&repo_id, &job_id)?;

    let now_utc = now_utc_iso8601();
    if !read_workspace_initialized(&repo_id)?.1 {
        let _ = upsert_workspace_meta(
            &repo_id,
            &discovered.name,
            &discovered.canonical_root,
            &discovered.git_dir,
            discovered.is_worktree,
            &now_utc,
        )?;
    }

    let recreate_corrupted = mode == IndexMode::Full;
    let (conn, schema_version) = open_read_write_and_migrate(&db_path, recreate_corrupted)?;
    ensure_repository_row(
        &conn,
        &repo_id,
        &host_path_to_string(&discovered.canonical_root),
        &now_utc,
        schema_version,
    )?;
    recover_orphaned_running_jobs(&conn, &repo_id, &now_utc)?;

    let job_info = IndexJobInfo {
        job_id: job_id.clone(),
        repo_id: repo_id.clone(),
        mode,
        status: IndexJobStatus::Running,
        processed_commits: 0,
        total_commits: None,
        progress: 0.0,
        error: None,
        started_at_utc: now_utc,
        finished_at_utc: None,
    };
    insert_job_running(&conn, &job_info)?;
    drop(conn);

    let git_dir = discovered.git_dir.clone();
    let db_path_bg = db_path.clone();
    let repo_id_bg = repo_id.clone();
    let job_id_bg = job_id.clone();
    let module_rules_bg = module_rules;

    thread::Builder::new()
        .name(format!("gittracer-idx-{job_id}"))
        .spawn(move || {
            let _guard = active_guard;
            run_background_index_job(
                &git_dir,
                &db_path_bg,
                &repo_id_bg,
                &job_id_bg,
                mode,
                base_commit_for_incremental.as_deref(),
                &module_rules_bg,
            );
        })
        .map_err(|err| CoreError::IoError {
            operation: "spawn_index_worker".to_owned(),
            message: err.to_string(),
        })?;

    Ok(IndexJobHandle {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id,
        job: job_info,
    })
}

fn run_background_index_job(
    git_dir: &Path,
    db_path: &Path,
    repo_id: &str,
    job_id: &str,
    mode: IndexMode,
    base_commit_for_incremental: Option<&str>,
    module_rules: &EffectiveModuleRules,
) {
    let mut processed: u64 = 0;
    let mut total_opt: Option<u64> = None;

    let outcome = (|| -> Result<(), CoreError> {
        let repo = Repository::open(git_dir)
            .map_err(|err| map_git_error(&err, git_dir, "open_git_worker"))?;
        let (mut conn, _) = open_read_write_and_migrate(db_path, false)?;

        let hide_base = if mode == IndexMode::Incremental {
            base_commit_for_incremental
        } else {
            None
        };
        let (oids, head_hash) = collect_walk_oids(&repo, git_dir, hide_base)?;
        let total = u64::try_from(oids.len()).unwrap_or(u64::MAX);
        total_opt = Some(total);

        if mode == IndexMode::Full {
            let mut all_records: Vec<CommitWriteRecord> = Vec::with_capacity(oids.len());
            for oid in oids {
                let record = extract_commit_record(&repo, git_dir, oid)?;
                all_records.push(record);
                processed += 1;
                if processed % u64::try_from(COMMIT_CHUNK_SIZE).unwrap_or(32) == 0 {
                    let _ = update_job_progress(&conn, job_id, processed, Some(total));
                }
            }

            let interim_at = now_utc_iso8601();
            replace_full_index_keep_running(
                &mut conn,
                &FinalizeIndexJobParams {
                    repo_id,
                    job_id,
                    mode,
                    valid_hashes_in_full: None,
                    target_head_commit: head_hash.as_deref(),
                    processed_commits: processed,
                    total_commits: total,
                    finished_at_utc: &interim_at,
                },
                &all_records,
            )?;

            rebuild_modules_and_clusters(&mut conn, repo_id, module_rules, &interim_at)?;
        } else {
            let mut chunk: Vec<CommitWriteRecord> = Vec::with_capacity(COMMIT_CHUNK_SIZE);
            let mut new_commit_hashes: Vec<String> = Vec::with_capacity(oids.len());
            for oid in oids {
                let record = extract_commit_record(&repo, git_dir, oid)?;
                new_commit_hashes.push(record.hash.clone());
                chunk.push(record);
                if chunk.len() >= COMMIT_CHUNK_SIZE {
                    processed += u64::try_from(chunk.len()).unwrap_or(0);
                    upsert_commit_chunk(&mut conn, repo_id, job_id, &chunk, processed, total)?;
                    chunk.clear();
                }
            }

            if !chunk.is_empty() {
                processed += u64::try_from(chunk.len()).unwrap_or(0);
                upsert_commit_chunk(&mut conn, repo_id, job_id, &chunk, processed, total)?;
                chunk.clear();
            }

            let interim_at = now_utc_iso8601();
            if read_module_index_meta(&conn, repo_id)?.is_none() {
                // First indexing pass after upgrading from schema v1..v5: backfill modules once.
                rebuild_modules_and_clusters(&mut conn, repo_id, module_rules, &interim_at)?;
            } else {
                index_modules_incremental(
                    &mut conn,
                    repo_id,
                    &new_commit_hashes,
                    module_rules,
                    &interim_at,
                )?;
            }

            set_last_indexed_commit(&conn, repo_id, head_hash.as_deref())?;
        }

        // Phase 2 (resilient): run embedding generation BEFORE marking the job `completed`
        // so callers waiting on the job observe consistent vectors with zero race condition.
        // Failures (unconfigured external provider, quota/network, or vector space mismatch) leave
        // the committed relational history intact and pending embeddings for a subsequent run.
        if let Ok(cfg) = EmbeddingConfig::from_env() {
            if let Some(provider) = cfg.build_provider() {
                let _ = run_embedding_pipeline(&mut conn, repo_id, provider.as_ref(), false);
            }
        }

        let finished_at = now_utc_iso8601();
        mark_job_completed(&conn, job_id, processed, total, &finished_at)?;

        Ok(())
    })();

    if let Err(err) = outcome {
        if let Ok((conn, _)) = open_read_write_and_migrate(db_path, false) {
            let finished_at = now_utc_iso8601();
            let _ = finish_job_failed(
                &conn,
                job_id,
                IndexJobStatus::Failed,
                processed,
                total_opt,
                &err.to_string(),
                &finished_at,
            );
        }
    }
}

/// Inspects the local SQLite index status in strictly read-only mode without creating files or
/// running `VACUUM` / `ANALYZE`.
pub fn index_status(path: &Path) -> Result<IndexStatus, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    read_index_status_for_discovered(&discovered)
}

pub(crate) fn read_index_status_for_discovered(
    discovered: &DiscoveredRepo,
) -> Result<IndexStatus, CoreError> {
    let head_state = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let data_dir = resolve_repo_data_dir(&discovered.repo_id)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let checked_at_utc = now_utc_iso8601();

    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Ok(IndexStatus {
            api_version: CORE_API_VERSION.to_owned(),
            repo_id: discovered.repo_id.clone(),
            canonical_root: host_path_to_string(&discovered.canonical_root),
            data_dir: host_path_to_string(&data_dir),
            db_path: host_path_to_string(&db_path),
            db_exists: false,
            schema_version: None,
            index_state: IndexState::NotIndexed,
            last_indexed_commit: None,
            head_commit: head_state.head_commit,
            indexed_commits_count: 0,
            indexed_files_count: 0,
            is_stale: false,
            stale_reason: None,
            active_job: None,
            last_job: None,
            checked_at_utc,
        });
    };

    let summary = read_db_summary(&conn, &discovered.repo_id, schema_version)?;
    let live_in_process = active_job_id_in_process(&discovered.repo_id);
    let is_indexing = live_in_process.is_some();

    let has_completed_job = summary
        .last_job
        .as_ref()
        .is_some_and(|job| job.status == IndexJobStatus::Completed)
        || (schema_version == 1 && summary.indexed_commits_count > 0);

    let ancestry = evaluate_index_ancestry(
        &discovered.repo,
        &discovered.git_dir,
        summary.last_indexed_commit.as_deref(),
        has_completed_job,
    )?;

    let index_state = if is_indexing {
        IndexState::Indexing
    } else {
        ancestry.index_state
    };
    let is_stale = ancestry.index_state == IndexState::Stale;

    Ok(IndexStatus {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id.clone(),
        canonical_root: host_path_to_string(&discovered.canonical_root),
        data_dir: host_path_to_string(&data_dir),
        db_path: host_path_to_string(&db_path),
        db_exists: true,
        schema_version: Some(summary.schema_version),
        index_state,
        last_indexed_commit: summary.last_indexed_commit,
        head_commit: head_state.head_commit,
        indexed_commits_count: summary.indexed_commits_count,
        indexed_files_count: summary.indexed_files_count,
        is_stale,
        stale_reason: ancestry.stale_reason,
        active_job: summary.active_job,
        last_job: summary.last_job,
        checked_at_utc,
    })
}

pub(crate) fn read_index_state_for_repo(
    discovered: &DiscoveredRepo,
    head_commit: Option<&HeadCommit>,
) -> Result<IndexState, CoreError> {
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Ok(IndexState::NotIndexed);
    };

    if active_job_id_in_process(&discovered.repo_id).is_some() {
        return Ok(IndexState::Indexing);
    }

    let summary = read_db_summary(&conn, &discovered.repo_id, schema_version)?;
    let has_completed_job = summary
        .last_job
        .as_ref()
        .is_some_and(|job| job.status == IndexJobStatus::Completed)
        || (schema_version == 1 && summary.indexed_commits_count > 0);

    let ancestry = evaluate_index_ancestry(
        &discovered.repo,
        &discovered.git_dir,
        summary.last_indexed_commit.as_deref(),
        has_completed_job,
    )?;

    let _ = head_commit;
    Ok(ancestry.index_state)
}

/// Queries the status and progress of a specific job in `index_jobs`.
pub fn get_index_job(path: &Path, job_id: &str) -> Result<IndexJobInfo, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    if schema_version < 2 {
        return Err(CoreError::IndexJobNotFound {
            repo_id: discovered.repo_id,
            job_id: job_id.to_owned(),
        });
    }

    get_job_by_id(&conn, &discovered.repo_id, job_id)?.ok_or_else(|| CoreError::IndexJobNotFound {
        repo_id: discovered.repo_id,
        job_id: job_id.to_owned(),
    })
}

/// Waits until an index job reaches a terminal state (`Completed`, `Failed`, `Cancelled`).
pub fn wait_for_index_job(
    path: &Path,
    job_id: &str,
    timeout: Option<Duration>,
) -> Result<IndexJobInfo, CoreError> {
    let start = Instant::now();
    loop {
        let info = get_index_job(path, job_id)?;
        if info.status != IndexJobStatus::Running {
            return Ok(info);
        }
        if let Some(limit) = timeout {
            if start.elapsed() >= limit {
                return Err(CoreError::IoError {
                    operation: "wait_for_index_job".to_owned(),
                    message: format!(
                        "Tiempo de espera agotado para el trabajo de indexación '{job_id}'."
                    ),
                });
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Removes the isolated local workspace and SQLite index directory for a repository idempotently.
pub fn remove_repo_index(path: &Path) -> Result<RemoveRepoIndexResult, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    if let Some(active_job_id) = active_job_id_in_process(&discovered.repo_id) {
        return Err(CoreError::IndexJobInProgress {
            repo_id: discovered.repo_id,
            job_id: active_job_id,
        });
    }

    let (removed_dir, removed) = remove_repo_data_dir(&discovered.repo_id)?;
    let _ = PathBuf::from(&removed_dir);

    Ok(RemoveRepoIndexResult {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        data_dir: host_path_to_string(&removed_dir),
        removed,
        removed_at_utc: now_utc_iso8601(),
    })
}

const fn stale_reason_message(reason: Option<StaleReason>) -> &'static str {
    match reason {
        Some(StaleReason::LastCommitMissing) => {
            "el último commit indexado ya no existe en el repositorio Git"
        }
        Some(StaleReason::HistoryDivergedOrRewritten) => {
            "el historial de commits fue reescrito o cambió hacia una rama divergente"
        }
        Some(StaleReason::UnbornHeadMismatch) => {
            "la referencia HEAD ya no coincide con el historial indexado"
        }
        None => "el historial indexado ya no es consistente con HEAD",
    }
}
