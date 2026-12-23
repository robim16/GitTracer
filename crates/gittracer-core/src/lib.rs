#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod data_dir;
pub mod db;
pub mod error;
pub mod indexer;
pub mod model;
pub mod normalize;
pub mod query;
pub mod repo;
pub mod time_utc;
pub mod version;

pub use db::migrations::CURRENT_SCHEMA_VERSION;
pub use error::{CoreError, ErrorBody, ErrorEnvelope};
pub use indexer::walker::DEFAULT_RENAME_THRESHOLD;
pub use indexer::{get_index_job, index_status, reindex, remove_repo_index, wait_for_index_job};
pub use model::{
    ChangeType, CommitFileSummary, CommitSummary, FileHistoryEntry, FileHistoryResult, HeadCommit,
    IndexJobHandle, IndexJobInfo, IndexJobStatus, IndexMode, IndexState, IndexStatus,
    LocalRepoWorkspace, RemoveRepoIndexResult, RepoHandle, RepoStatus, StaleReason, WorktreeEntry,
    WorktreeEntryKind, WorktreeSummary, WORKSPACE_META_FILENAME, WORKSPACE_META_SCHEMA_VERSION,
};
pub use query::{commit_summary, file_history};
pub use repo::{open_repo, repo_status};
pub use version::{FeatureFlags, CORE_API_VERSION};
