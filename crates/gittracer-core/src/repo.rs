use std::fs;
use std::path::{Path, PathBuf};

use git2::{ErrorClass, ErrorCode, Repository, StatusOptions, StatusShow};

use crate::data_dir::{read_workspace_initialized, upsert_workspace_meta};
use crate::error::{map_io_error, CoreError};
use crate::indexer::read_index_state_for_repo;
use crate::model::{
    HeadCommit, RepoHandle, RepoStatus, WorktreeEntry, WorktreeEntryKind, WorktreeSummary,
};
use crate::normalize::{
    canonicalize_existing_dir, derive_repo_id, host_path_to_string, normalize_host_path,
    normalize_repo_relative_path, repo_display_name,
};
use crate::time_utc::{format_unix_seconds_utc, now_utc_iso8601};
use crate::version::{FeatureFlags, CORE_API_VERSION};

pub(crate) struct DiscoveredRepo {
    pub(crate) repo: Repository,
    pub(crate) repo_id: String,
    pub(crate) name: String,
    pub(crate) canonical_root: PathBuf,
    pub(crate) git_dir: PathBuf,
    pub(crate) is_worktree: bool,
}

pub(crate) struct HeadState {
    pub(crate) head_branch: Option<String>,
    pub(crate) is_unborn: bool,
    pub(crate) is_detached: bool,
    pub(crate) head_commit: Option<HeadCommit>,
}

/// Opens a local Git repository via `libgit2` (without shell-out), validates that it is non-bare,
/// and atomically initializes or updates its isolated workspace outside `.git`.
pub fn open_repo(path: &Path) -> Result<RepoHandle, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    // Validate HEAD integrity (allowing unborn HEAD) before initializing any local workspace files.
    let _ = read_head_state(&discovered.repo, &discovered.git_dir)?;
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
pub fn repo_status(path: &Path) -> Result<RepoStatus, CoreError> {
    let discovered = discover_non_bare_repo(path)?;
    let (data_dir, workspace_initialized) = read_workspace_initialized(&discovered.repo_id)?;
    let head_state = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let index_state = read_index_state_for_repo(&discovered, head_state.head_commit.as_ref())?;
    let worktree = read_worktree_summary(&discovered.repo, &discovered.canonical_root)?;
    let checked_at_utc = now_utc_iso8601();

    Ok(RepoStatus {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        name: discovered.name,
        canonical_root: host_path_to_string(&discovered.canonical_root),
        git_dir: host_path_to_string(&discovered.git_dir),
        is_worktree: discovered.is_worktree,
        data_dir: host_path_to_string(&data_dir),
        workspace_initialized,
        index_state,
        head_branch: head_state.head_branch,
        is_unborn: head_state.is_unborn,
        is_detached: head_state.is_detached,
        head_commit: head_state.head_commit,
        worktree,
        feature_flags: FeatureFlags::mvp_defaults(),
        checked_at_utc,
    })
}

pub(crate) fn discover_non_bare_repo(path: &Path) -> Result<DiscoveredRepo, CoreError> {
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
        repo,
        repo_id,
        name,
        canonical_root,
        git_dir,
        is_worktree,
    })
}

pub(crate) fn read_head_state(repo: &Repository, git_dir: &Path) -> Result<HeadState, CoreError> {
    match repo.head() {
        Ok(reference) => {
            let is_detached = repo
                .head_detached()
                .map_err(|err| map_git_error(&err, git_dir, "check_head_detached"))?;
            let head_branch = if is_detached {
                None
            } else {
                let branch = match reference.shorthand() {
                    Ok(name) => name.to_owned(),
                    Err(_) => String::from_utf8_lossy(reference.shorthand_bytes()).into_owned(),
                };
                Some(branch)
            };
            let obj = reference
                .peel(git2::ObjectType::Commit)
                .map_err(|err| map_git_error(&err, git_dir, "peel_head_commit"))?;
            let commit = obj.into_commit().map_err(|_| CoreError::GitError {
                code: -1,
                klass: 0,
                message: "La referencia HEAD no apunta a un objeto commit válido.".to_owned(),
            })?;
            let hash = commit.id().to_string();
            let short_hash: String = hash.chars().take(7).collect();
            let commit_time_utc = format_unix_seconds_utc(commit.time().seconds());

            Ok(HeadState {
                head_branch,
                is_unborn: false,
                is_detached,
                head_commit: Some(HeadCommit {
                    hash,
                    short_hash,
                    commit_time_utc,
                }),
            })
        }
        Err(err) if err.code() == ErrorCode::UnbornBranch => {
            let head_branch = match repo.find_reference("HEAD") {
                Ok(head_ref) => match head_ref.symbolic_target() {
                    Ok(Some(target)) => Some(
                        target
                            .strip_prefix("refs/heads/")
                            .unwrap_or(target)
                            .to_owned(),
                    ),
                    Ok(None) => None,
                    Err(_) => head_ref.symbolic_target_bytes().map(|bytes| {
                        let text = String::from_utf8_lossy(bytes);
                        text.strip_prefix("refs/heads/").unwrap_or(&text).to_owned()
                    }),
                },
                Err(find_err) => {
                    return Err(map_git_error(&find_err, git_dir, "read_unborn_head"));
                }
            };

            Ok(HeadState {
                head_branch,
                is_unborn: true,
                is_detached: false,
                head_commit: None,
            })
        }
        Err(err) => Err(map_git_error(&err, git_dir, "read_head")),
    }
}

pub(crate) fn read_worktree_summary(
    repo: &Repository,
    canonical_root: &Path,
) -> Result<WorktreeSummary, CoreError> {
    let mut opts = StatusOptions::new();
    opts.show(StatusShow::IndexAndWorkdir)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(true);

    let statuses = repo
        .statuses(Some(&mut opts))
        .map_err(|err| map_git_error(&err, canonical_root, "scan_worktree_status"))?;

    let mut staged = 0_usize;
    let mut modified = 0_usize;
    let mut untracked = 0_usize;
    let mut entries: Vec<WorktreeEntry> = Vec::new();

    for entry in statuses.iter() {
        let st = entry.status();
        let raw_path = String::from_utf8_lossy(entry.path_bytes());
        let normalized_path = normalize_repo_relative_path(&raw_path)?;

        if st.is_conflicted() {
            modified += 1;
            entries.push(WorktreeEntry {
                path: normalized_path.clone(),
                status: WorktreeEntryKind::Conflicted,
            });
            continue;
        }

        if st.is_index_new()
            || st.is_index_modified()
            || st.is_index_deleted()
            || st.is_index_renamed()
            || st.is_index_typechange()
        {
            staged += 1;
            entries.push(WorktreeEntry {
                path: normalized_path.clone(),
                status: WorktreeEntryKind::Staged,
            });
        }

        if st.is_wt_modified() || st.is_wt_deleted() || st.is_wt_renamed() || st.is_wt_typechange()
        {
            modified += 1;
            entries.push(WorktreeEntry {
                path: normalized_path.clone(),
                status: WorktreeEntryKind::Modified,
            });
        }

        if st.is_wt_new() {
            untracked += 1;
            entries.push(WorktreeEntry {
                path: normalized_path,
                status: WorktreeEntryKind::Untracked,
            });
        }
    }

    entries.sort();
    let is_clean = entries.is_empty();

    Ok(WorktreeSummary {
        is_clean,
        staged,
        modified,
        untracked,
        entries,
    })
}

pub(crate) fn map_git_error(err: &git2::Error, target: &Path, operation: &str) -> CoreError {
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
