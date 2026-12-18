use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::version::FeatureFlags;

/// Schema version for the minimal Stage 0 local repository workspace metadata file (`repo-meta.json`).
pub const WORKSPACE_META_SCHEMA_VERSION: u32 = 1;

/// Filename storing Stage 0 workspace metadata inside `<app_data_dir>/repos/<repo_id>/`.
pub const WORKSPACE_META_FILENAME: &str = "repo-meta.json";

/// Index state reported by [`RepoStatus`] and [`IndexStatus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexState {
    NotIndexed,
    Indexed,
    Behind,
    Stale,
    Indexing,
}

/// Mode requested for repository indexing via [`crate::reindex`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexMode {
    Full,
    Incremental,
}

/// Lifecycle status of a background indexing job stored in `index_jobs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexJobStatus {
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// Reason why an existing local index is classified as [`IndexState::Stale`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaleReason {
    LastCommitMissing,
    HistoryDivergedOrRewritten,
    UnbornHeadMismatch,
}

/// Classification of a changed or untracked file entry in the working tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeEntryKind {
    Staged,
    Modified,
    Untracked,
    Conflicted,
}

/// Normalized working tree entry relative to the repository root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeEntry {
    pub path: String,
    pub status: WorktreeEntryKind,
}

impl Ord for WorktreeEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.path
            .cmp(&other.path)
            .then_with(|| self.status.cmp(&other.status))
    }
}

impl PartialOrd for WorktreeEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Summary of the working tree state without mutating disk or `.git`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeSummary {
    pub is_clean: bool,
    pub staged: usize,
    pub modified: usize,
    pub untracked: usize,
    pub entries: Vec<WorktreeEntry>,
}

/// Metadata for the current `HEAD` commit when the repository is not unborn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadCommit {
    pub hash: String,
    pub short_hash: String,
    pub commit_time_utc: String,
}

/// Typed handle returned when opening and registering a local Git repository via [`crate::open_repo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoHandle {
    pub api_version: String,
    pub repo_id: String,
    pub name: String,
    pub canonical_root: String,
    pub git_dir: String,
    pub is_worktree: bool,
    pub data_dir: String,
    pub opened_at_utc: String,
    pub feature_flags: FeatureFlags,
}

/// Read-only status snapshot returned by [`crate::repo_status`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoStatus {
    pub api_version: String,
    pub repo_id: String,
    pub name: String,
    pub canonical_root: String,
    pub git_dir: String,
    pub is_worktree: bool,
    pub data_dir: String,
    pub workspace_initialized: bool,
    pub index_state: IndexState,
    pub head_branch: Option<String>,
    pub is_unborn: bool,
    pub is_detached: bool,
    pub head_commit: Option<HeadCommit>,
    pub worktree: WorktreeSummary,
    pub feature_flags: FeatureFlags,
    pub checked_at_utc: String,
}

/// Minimal Stage 0 local workspace descriptor persisted atomically outside `.git`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRepoWorkspace {
    pub schema_version: u32,
    pub core_api_version: String,
    pub repo_id: String,
    pub name: String,
    pub canonical_root: String,
    pub git_dir: String,
    pub is_worktree: bool,
    pub created_at_utc: String,
    pub last_opened_at_utc: String,
}

/// Progress and lifecycle snapshot of a job persisted in `index_jobs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexJobInfo {
    pub job_id: String,
    pub repo_id: String,
    pub mode: IndexMode,
    pub status: IndexJobStatus,
    pub processed_commits: u64,
    pub total_commits: Option<u64>,
    pub progress: f64,
    pub error: Option<String>,
    pub started_at_utc: String,
    pub finished_at_utc: Option<String>,
}

/// Non-blocking handle returned immediately by [`crate::reindex`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexJobHandle {
    pub api_version: String,
    pub repo_id: String,
    pub job: IndexJobInfo,
}

/// Read-only status snapshot of the local SQLite history index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexStatus {
    pub api_version: String,
    pub repo_id: String,
    pub canonical_root: String,
    pub data_dir: String,
    pub db_path: String,
    pub db_exists: bool,
    pub schema_version: Option<u32>,
    pub index_state: IndexState,
    pub last_indexed_commit: Option<String>,
    pub head_commit: Option<HeadCommit>,
    pub indexed_commits_count: u64,
    pub indexed_files_count: u64,
    pub is_stale: bool,
    pub stale_reason: Option<StaleReason>,
    pub active_job: Option<IndexJobInfo>,
    pub last_job: Option<IndexJobInfo>,
    pub checked_at_utc: String,
}

/// Result returned when removing a repository's isolated local data and index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveRepoIndexResult {
    pub api_version: String,
    pub repo_id: String,
    pub data_dir: String,
    pub removed: bool,
    pub removed_at_utc: String,
}
