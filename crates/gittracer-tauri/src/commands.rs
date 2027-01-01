use std::path::PathBuf;

use gittracer_core::{
    commit_diff as core_commit_diff, commit_summary as core_commit_summary,
    file_history as core_file_history, get_index_job as core_get_index_job,
    index_status as core_index_status, list_indexed_files as core_list_indexed_files,
    list_modules as core_list_modules, module_evolution as core_module_evolution,
    open_repo as core_open_repo, ownership_stats as core_ownership_stats, reindex as core_reindex,
    remove_repo_index as core_remove_repo_index, repo_status as core_repo_status, CommitDiff,
    CommitSummary, CoreError, ErrorEnvelope, FileHistoryResult, IndexJobHandle, IndexJobInfo,
    IndexMode, IndexStatus, IndexedFileSummary, ModuleEvolution, ModuleSummary, OwnershipSummary,
    OwnershipTarget, RemoveRepoIndexResult, RepoHandle, RepoStatus, CORE_API_VERSION,
};
use serde::{Deserialize, Serialize};

/// Static handshake metadata exposed by the desktop shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub core_api_version: String,
    pub app_version: String,
}

/// Runs a synchronous `gittracer-core` call on Tauri's blocking pool and serializes
/// any error into [`ErrorEnvelope`] without panicking.
async fn run_core<T, F>(operation: F) -> Result<T, ErrorEnvelope>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CoreError> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(operation).await {
        Ok(result) => result.map_err(|err| err.to_envelope()),
        Err(join_err) => Err(ErrorEnvelope::new(
            "IoError",
            format!("Fallo interno al ejecutar comando IPC: {join_err}"),
            None,
        )),
    }
}

/// Parses an ownership target string (`"module"` or `"path"`) into [`OwnershipTarget`].
fn parse_ownership_target(
    target_kind: &str,
    target_value: String,
) -> Result<OwnershipTarget, ErrorEnvelope> {
    match target_kind {
        "module" => Ok(OwnershipTarget::Module(target_value)),
        "path" => Ok(OwnershipTarget::Path(target_value)),
        other => Err(CoreError::InvalidQuery {
            reason: format!("Tipo de objetivo de ownership inválido: '{other}'."),
        }
        .to_envelope()),
    }
}

/// Returns application and Core API semver versions.
#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        core_api_version: CORE_API_VERSION.to_owned(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Opens and registers a local Git repository via `gittracer-core`.
#[tauri::command]
pub async fn open_repo(path: String) -> Result<RepoHandle, ErrorEnvelope> {
    run_core(move || core_open_repo(&PathBuf::from(path))).await
}

/// Returns read-only repository status snapshot via `gittracer-core`.
#[tauri::command]
pub async fn repo_status(path: String) -> Result<RepoStatus, ErrorEnvelope> {
    run_core(move || core_repo_status(&PathBuf::from(path))).await
}

/// Returns read-only SQLite index status snapshot via `gittracer-core`.
#[tauri::command]
pub async fn index_status(path: String) -> Result<IndexStatus, ErrorEnvelope> {
    run_core(move || core_index_status(&PathBuf::from(path))).await
}

/// Starts a non-blocking full or incremental indexing job in `gittracer-core`.
#[tauri::command]
pub async fn start_reindex(path: String, mode: IndexMode) -> Result<IndexJobHandle, ErrorEnvelope> {
    run_core(move || core_reindex(&PathBuf::from(path), mode)).await
}

/// Polls status and progress of a persisted indexing job via `gittracer-core`.
#[tauri::command]
pub async fn get_index_job(path: String, job_id: String) -> Result<IndexJobInfo, ErrorEnvelope> {
    run_core(move || core_get_index_job(&PathBuf::from(path), &job_id)).await
}

/// Removes the isolated local index for a repository without modifying `.git` or working tree.
#[tauri::command]
pub async fn remove_repo_index(path: String) -> Result<RemoveRepoIndexResult, ErrorEnvelope> {
    run_core(move || core_remove_repo_index(&PathBuf::from(path))).await
}

/// Lists all indexed file lineages stored in local SQLite for the repository.
#[tauri::command]
pub async fn list_indexed_files(path: String) -> Result<Vec<IndexedFileSummary>, ErrorEnvelope> {
    run_core(move || core_list_indexed_files(&PathBuf::from(path))).await
}

/// Queries the chronological lineage of a file, following renames when requested.
#[tauri::command]
pub async fn file_history(
    path: String,
    file_path: String,
    follow_renames: bool,
) -> Result<FileHistoryResult, ErrorEnvelope> {
    run_core(move || core_file_history(&PathBuf::from(path), &file_path, follow_renames)).await
}

/// Returns structured commit metadata and changed files from the local index.
#[tauri::command]
pub async fn commit_summary(
    path: String,
    commit_hash: String,
) -> Result<CommitSummary, ErrorEnvelope> {
    run_core(move || core_commit_summary(&PathBuf::from(path), &commit_hash)).await
}

/// Returns structured read-only diff hunks for a commit against its first parent via `git2`.
#[tauri::command]
pub async fn commit_diff(path: String, commit_hash: String) -> Result<CommitDiff, ErrorEnvelope> {
    run_core(move || core_commit_diff(&PathBuf::from(path), &commit_hash)).await
}

/// Lists all indexed modules for the repository.
#[tauri::command]
pub async fn list_modules(path: String) -> Result<Vec<ModuleSummary>, ErrorEnvelope> {
    run_core(move || core_list_modules(&PathBuf::from(path))).await
}

/// Returns chronological evolution and clusters for a module within optional UTC bounds.
#[tauri::command]
pub async fn module_evolution(
    path: String,
    module_name: String,
    from: Option<String>,
    to: Option<String>,
) -> Result<ModuleEvolution, ErrorEnvelope> {
    run_core(move || {
        core_module_evolution(
            &PathBuf::from(path),
            &module_name,
            from.as_deref(),
            to.as_deref(),
        )
    })
    .await
}

/// Returns objective ownership metrics for a module or normalized repository path.
#[tauri::command]
pub async fn ownership_stats(
    path: String,
    target_kind: String,
    target_value: String,
) -> Result<OwnershipSummary, ErrorEnvelope> {
    let target = parse_ownership_target(&target_kind, target_value)?;
    run_core(move || core_ownership_stats(&PathBuf::from(path), target, None, None)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn app_info_exposes_core_and_app_versions() {
        let info = app_info();
        assert_eq!(info.core_api_version, CORE_API_VERSION);
        assert_eq!(info.app_version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn error_envelopes_serialize_cleanly_without_panic() {
        let cases = [
            CoreError::RepoNotFound {
                path: "/tmp/no-repo".to_owned(),
            },
            CoreError::BareRepositoryUnsupported {
                path: "/tmp/bare.git".to_owned(),
            },
            CoreError::NotIndexed {
                path: "/tmp/unindexed".to_owned(),
            },
            CoreError::GitError {
                code: -3,
                klass: 4,
                message: "object not found".to_owned(),
            },
        ];

        for err in cases {
            let env = err.to_envelope();
            let json = serde_json::to_value(&env).expect("serialize ErrorEnvelope");
            assert_eq!(json["api_version"], CORE_API_VERSION);
            assert_eq!(json["error"]["code"], err.code());
            assert!(json["error"]["message"].is_string());
        }
    }

    #[test]
    fn parse_ownership_target_rejects_unknown_kind() {
        let err = parse_ownership_target("branch", "main".to_owned())
            .expect_err("unknown kind should fail");
        assert_eq!(err.error.code, "InvalidQuery");
    }

    #[test]
    fn open_repo_returns_repo_not_found_envelope_for_plain_dir() {
        let tmp = TempDir::new().expect("temp dir");
        let path = tmp.path().to_path_buf();
        let err = core_open_repo(&path).expect_err("plain dir must fail");
        let envelope = err.to_envelope();
        assert_eq!(envelope.error.code, "RepoNotFound");
    }
}
