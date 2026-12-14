use std::fs;
use std::path::{Path, PathBuf};

use git2::{ErrorClass, ErrorCode, Repository};

use crate::data_dir::upsert_workspace_meta;
use crate::error::{map_io_error, CoreError};
use crate::model::{RepoHandle, RepoStatus};
use crate::normalize::{
    canonicalize_existing_dir, derive_repo_id, host_path_to_string, normalize_host_path,
    repo_display_name,
};
use crate::time_utc::now_utc_iso8601;
use crate::version::{FeatureFlags, CORE_API_VERSION};

struct DiscoveredRepo {
    repo_id: String,
    name: String,
    canonical_root: PathBuf,
    git_dir: PathBuf,
    is_worktree: bool,
}

/// Opens a local Git repository via `libgit2` (without shell-out), validates that it is non-bare,
/// and atomically initializes or updates its isolated workspace outside `.git`.
pub fn open_repo(path: &Path) -> Result<RepoHandle, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    let opened_at_utc = now_utc_iso8601();
    let data_dir = upsert_workspace_meta(
        &discovered.repo_id,
        &discovered.name,
        &discovered.canonical_root,
        &discovered.git_dir,
        discovered.is_worktree,
        &opened_at_utc,
    )?;

    Ok(RepoHandle {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        name: discovered.name,
        canonical_root: host_path_to_string(&discovered.canonical_root),
        git_dir: host_path_to_string(&discovered.git_dir),
        is_worktree: discovered.is_worktree,
        data_dir: host_path_to_string(&data_dir),
        opened_at_utc,
        feature_flags: FeatureFlags::mvp_defaults(),
    })
}

/// Inspects a local Git repository in strictly read-only mode without creating local directories.
pub fn repo_status(_path: &Path) -> Result<RepoStatus, CoreError> {
    Err(CoreError::IoError {
        operation: "repo_status".to_owned(),
        message: "Operación pendiente de implementación.".to_owned(),
    })
}

fn discover_non_bare_repo(path: &Path) -> Result<DiscoveredRepo, CoreError> {
    let canonical_input = canonicalize_existing_dir(path)?;
    let repo = Repository::discover(&canonical_input).map_err(|err| {
        if err.code() == ErrorCode::NotFound {
            CoreError::RepoNotFound {
                path: host_path_to_string(&canonical_input),
            }
        } else {
            map_git_error(&err, &canonical_input, "discover_repo")
        }
    })?;

    if repo.is_bare() {
        return Err(CoreError::BareRepositoryUnsupported {
            path: host_path_to_string(repo.path()),
        });
    }

    let Some(workdir) = repo.workdir() else {
        return Err(CoreError::BareRepositoryUnsupported {
            path: host_path_to_string(repo.path()),
        });
    };

    let canonical_root = fs::canonicalize(workdir)
        .map(|p| normalize_host_path(&p))
        .map_err(|err| map_io_error(&err, workdir, "canonicalize_repo_root"))?;
    let git_dir = fs::canonicalize(repo.path())
        .map(|p| normalize_host_path(&p))
        .map_err(|err| map_io_error(&err, repo.path(), "canonicalize_git_dir"))?;

    let is_worktree = repo.is_worktree();
    let repo_id = derive_repo_id(&canonical_root);
    let name = repo_display_name(&canonical_root);

    Ok(DiscoveredRepo {
        repo_id,
        name,
        canonical_root,
        git_dir,
        is_worktree,
    })
}

fn map_git_error(err: &git2::Error, target: &Path, operation: &str) -> CoreError {
    let msg_lower = err.message().to_ascii_lowercase();
    if err.class() == ErrorClass::Os
        && (msg_lower.contains("permission denied") || msg_lower.contains("access is denied"))
    {
        return CoreError::PermissionDenied {
            path: host_path_to_string(target),
            operation: operation.to_owned(),
        };
    }

    CoreError::GitError {
        code: err.raw_code(),
        klass: err.raw_class(),
        message: err.message().to_owned(),
    }
}
