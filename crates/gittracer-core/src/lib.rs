#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod data_dir;
pub mod error;
pub mod model;
pub mod normalize;
pub mod repo;
pub mod time_utc;
pub mod version;

pub use error::{CoreError, ErrorBody, ErrorEnvelope};
pub use model::{
    HeadCommit, IndexState, LocalRepoWorkspace, RepoHandle, RepoStatus, WorktreeEntry,
    WorktreeEntryKind, WorktreeSummary, WORKSPACE_META_FILENAME, WORKSPACE_META_SCHEMA_VERSION,
};
pub use repo::{open_repo, repo_status};
pub use version::{FeatureFlags, CORE_API_VERSION};
