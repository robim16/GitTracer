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
pub mod modules;
pub mod mutation;
pub mod normalize;
pub mod query;
pub mod repo;
pub mod retrieval;
pub mod time_utc;
pub mod vector;
pub mod version;

pub use db::migrations::CURRENT_SCHEMA_VERSION;
pub use error::{AmbiguousDateCandidate, CoreError, ErrorBody, ErrorEnvelope, VectorIndexMismatch};
pub use indexer::diff_summary::{
    MAX_DIFF_SUMMARY_BYTES_PER_COMMIT, MAX_DIFF_SUMMARY_BYTES_PER_FILE,
    MAX_DIFF_SUMMARY_LINES_PER_FILE, TRUNCATED_MARKER,
};
pub use indexer::walker::DEFAULT_RENAME_THRESHOLD;
pub use indexer::{get_index_job, index_status, reindex, remove_repo_index, wait_for_index_job};
pub use model::{
    ApplyOptions, ApplyResult, ChangeType, CommitDiff, CommitFileSummary, CommitSummary,
    ConfidenceLevel, DiffFileEntry, DiffHunk, DiffLine, DiffLineKind, DiffPreview,
    DiffPreviewStats, DiffSummaryLimits, EmbeddingObjectType, EmbeddingStats, Evidence,
    EvidenceGranularity, EvidenceSource, FileDiff, FileHistoryEntry, FileHistoryResult,
    FileTargetSnapshot, HeadCommit, IndexJobHandle, IndexJobInfo, IndexJobStatus, IndexMode,
    IndexState, IndexStatus, IndexedFileSummary, LocalRepoWorkspace, ModuleClusterSummary,
    ModuleCommitEntry, ModuleConfig, ModuleEvolution, ModuleRule, ModuleSource, ModuleSummary,
    OperationKind, OwnershipEntry, OwnershipSummary, OwnershipTarget, PartialScores,
    PreviewSnapshot, PreviewStatus, PreviewWarning, PreviewWarningCode, RelatedCommit,
    RelatedTarget, RemoveRepoIndexResult, RepoHandle, RepoStatus, RestoreTarget, RetrievalFilters,
    RetrievalIndexState, RetrievalResult, RetrievalStatus, SignalWeights, StaleReason,
    VectorIndexMeta, VectorIndexStatus, VectorRecord, VectorSearchHit, WorktreeEntry,
    WorktreeEntryKind, WorktreeSummary, CONFIDENCE_HIGH_THRESHOLD, CONFIDENCE_MEDIUM_THRESHOLD,
    DEFAULT_CLUSTER_WINDOW_DAYS, DEFAULT_CONTAINER_PREFIXES, DEFAULT_PREVIEW_TTL_SECONDS,
    DEFAULT_RETRIEVAL_LIMIT, DEFAULT_WEIGHT_LINEAGE, DEFAULT_WEIGHT_STRUCTURAL,
    DEFAULT_WEIGHT_TEMPORAL, DEFAULT_WEIGHT_VECTOR, MAX_QUERY_LEN_BYTES, MAX_RETRIEVAL_LIMIT,
    MODULE_CONFIG_FILENAME, MODULE_HEURISTIC_VERSION, STRONG_SIGNAL_THRESHOLD,
    WORKSPACE_META_FILENAME, WORKSPACE_META_SCHEMA_VERSION,
};
pub use modules::{
    compute_ownership, list_modules, load_effective_module_rules, module_evolution,
    ownership_stats, resolve_module_config_path, resolve_module_for_path, EffectiveModuleRules,
};
pub use mutation::resolve::parse_restore_target;
pub use mutation::{
    apply_partial_revert, apply_partial_revert_with_clock, apply_restore, apply_restore_with_clock,
    preview_partial_revert, preview_partial_revert_with_clock, preview_restore_file,
    preview_restore_file_with_clock,
};
pub use query::{commit_diff, commit_summary, file_history, list_indexed_files};
pub use repo::{open_repo, repo_status};
pub use retrieval::{
    explain_query, explain_query_with_provider, related_commits, related_commits_with_provider,
};
pub use vector::{
    embedding_status, index_embeddings, DeterministicLocalProvider, EmbeddingConfig,
    EmbeddingProvider, SqliteVectorStore, VectorStore, DEFAULT_DETERMINISTIC_MODEL,
    DEFAULT_EMBEDDING_DIMS, DETERMINISTIC_PROVIDER_ID, EMBEDDING_BATCH_SIZE, ENV_EMBEDDING_DIMS,
    ENV_EMBEDDING_MODEL, ENV_EMBEDDING_PROVIDER,
};
pub use version::{FeatureFlags, CORE_API_VERSION};
