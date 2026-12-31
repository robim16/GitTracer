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

/// Classification of a file change recorded in `commit_files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Add,
    Mod,
    Del,
    Rename,
}

/// Single historical event in a file's lineage returned by [`crate::file_history`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHistoryEntry {
    pub commit_hash: String,
    pub parent_hashes: Vec<String>,
    pub is_merge: bool,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub message_subject: String,
    pub path_at_commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path_at_commit: Option<String>,
    pub change_type: ChangeType,
}

/// Read-only lineage projection returned by [`crate::file_history`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHistoryResult {
    pub api_version: String,
    pub repo_id: String,
    pub file_id: String,
    pub requested_path: String,
    pub resolved_current_path: String,
    pub is_deleted: bool,
    pub follow_renames: bool,
    pub is_stale: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<StaleReason>,
    pub total_entries: usize,
    pub has_multiple_lineages_for_path: bool,
    pub entries: Vec<FileHistoryEntry>,
}

/// File change summary attached to a [`CommitSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitFileSummary {
    pub file_id: String,
    pub path_at_commit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path_at_commit: Option<String>,
    pub change_type: ChangeType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_summary: Option<String>,
}

/// Read-only commit detail projection returned by [`crate::commit_summary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSummary {
    pub api_version: String,
    pub repo_id: String,
    pub hash: String,
    pub parent_hashes: Vec<String>,
    pub is_merge: bool,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub message_subject: String,
    pub message_body: String,
    pub is_stale: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<StaleReason>,
    pub files: Vec<CommitFileSummary>,
}

/// Type of indexed object represented in the `embeddings` table (`data-model.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingObjectType {
    CommitMessage,
    DiffSummary,
    ModuleBlob,
}

impl EmbeddingObjectType {
    /// Stable SQL/string identifier for `embeddings.object_type`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CommitMessage => "commit_message",
            Self::DiffSummary => "diff_summary",
            Self::ModuleBlob => "module_blob",
        }
    }

    /// Parses a persisted SQL identifier into an [`EmbeddingObjectType`].
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "commit_message" => Some(Self::CommitMessage),
            "diff_summary" => Some(Self::DiffSummary),
            "module_blob" => Some(Self::ModuleBlob),
            _ => None,
        }
    }
}

/// Active vector space metadata stored in `vector_index_meta` (`data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VectorIndexMeta {
    pub repo_id: String,
    pub provider_id: String,
    pub model: String,
    pub dims: usize,
    pub updated_at: String,
}

/// Single validated embedding payload ready for idempotent persistence into `VectorStore`.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorRecord {
    pub object_type: EmbeddingObjectType,
    pub object_key: String,
    pub content_hash: String,
    pub vector: Vec<f32>,
}

/// Nearest-neighbor match returned by [`crate::vector::VectorStore::search`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorSearchHit {
    pub object_type: EmbeddingObjectType,
    pub object_key: String,
    pub score: f32,
}

/// Summary metrics emitted after an embedding indexing run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingStats {
    pub embedded_count: u64,
    pub cached_count: u64,
    pub pending_count: u64,
    pub skipped_empty_count: u64,
    pub provider_id: String,
    pub model: String,
    pub dims: usize,
}

/// Read-only status snapshot of the local vector index for a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VectorIndexStatus {
    pub api_version: String,
    pub repo_id: String,
    pub db_exists: bool,
    pub schema_version: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<VectorIndexMeta>,
    pub embeddings_count: u64,
    pub cache_entries_count: u64,
    pub pending_embeddings_count: u64,
    pub checked_at_utc: String,
}

/// Truncation budgets enforced when extracting `commit_files.diff_summary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummaryLimits {
    pub max_bytes_per_file: usize,
    pub max_lines_per_file: usize,
    pub max_bytes_per_commit: usize,
}

/// Default result count returned when `limit` is omitted in retrieval queries (`data-model.md`).
pub const DEFAULT_RETRIEVAL_LIMIT: usize = 10;

/// Hard upper bound accepted for `limit` in retrieval queries (`data-model.md`).
pub const MAX_RETRIEVAL_LIMIT: usize = 50;

/// Maximum UTF-8 byte length accepted for `natural_language` queries (`data-model.md`).
pub const MAX_QUERY_LEN_BYTES: usize = 1024;

/// Default base weight assigned to vector similarity (`RN-01`).
pub const DEFAULT_WEIGHT_VECTOR: f64 = 0.55;

/// Default base weight assigned to structural/lexical match (`RN-01`).
pub const DEFAULT_WEIGHT_STRUCTURAL: f64 = 0.25;

/// Default base weight assigned to `file_id` lineage match (`RN-01`).
pub const DEFAULT_WEIGHT_LINEAGE: f64 = 0.15;

/// Default base weight assigned to temporal proximity (`RN-01`).
pub const DEFAULT_WEIGHT_TEMPORAL: f64 = 0.05;

/// Minimum final score threshold required for [`ConfidenceLevel::High`] (`RN-02`).
pub const CONFIDENCE_HIGH_THRESHOLD: f64 = 0.75;

/// Minimum final score threshold required for [`ConfidenceLevel::Medium`] (`RN-02`).
pub const CONFIDENCE_MEDIUM_THRESHOLD: f64 = 0.45;

/// Minimum vector or structural partial score required alongside [`CONFIDENCE_HIGH_THRESHOLD`].
pub const STRONG_SIGNAL_THRESHOLD: f64 = 0.50;

/// Confidence classification returned alongside causal retrieval results (`RN-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    Low,
    Medium,
    High,
}

/// Semantic outcome status of a retrieval query (`data-model.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalStatus {
    Ok,
    NotFound,
    IncompleteIndex,
}

/// State of the underlying local index observed during retrieval (`data-model.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalIndexState {
    Fresh,
    Stale,
    Empty,
    NoVectors,
}

/// Granularity level of a retrieved [`Evidence`] record (`RN-06`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceGranularity {
    Commit,
    CommitFile,
}

/// Signal source contributing to an [`Evidence`] record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    Vector,
    Structure,
    Hybrid,
}

const fn default_true() -> bool {
    true
}

/// Hard structural filters applied with `AND` semantics during hybrid retrieval (`data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetrievalFilters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default = "default_true")]
    pub follow_renames: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

impl Default for RetrievalFilters {
    fn default() -> Self {
        Self {
            path: None,
            follow_renames: true,
            author: None,
            from: None,
            to: None,
            limit: None,
        }
    }
}

/// Target accepted by [`crate::related_commits`] (`data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelatedTarget {
    Commit {
        hash: String,
    },
    Path {
        path: String,
        #[serde(default = "default_true")]
        follow_renames: bool,
    },
}

/// Normalized `[0.0, 1.0]` partial score breakdown per retrieval signal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartialScores {
    pub vector: f64,
    pub structural: f64,
    pub lineage: f64,
    pub temporal: f64,
}

/// Effective hybrid fusion weights applied after renormalization.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SignalWeights {
    pub vector: f64,
    pub structural: f64,
    pub lineage: f64,
    pub temporal: f64,
}

impl Default for SignalWeights {
    fn default() -> Self {
        Self {
            vector: DEFAULT_WEIGHT_VECTOR,
            structural: DEFAULT_WEIGHT_STRUCTURAL,
            lineage: DEFAULT_WEIGHT_LINEAGE,
            temporal: DEFAULT_WEIGHT_TEMPORAL,
        }
    }
}

/// Single verifiable piece of causal evidence tied to a real commit persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub commit_hash: String,
    pub commit_time: String,
    pub author_name: String,
    pub author_email: String,
    pub is_merge: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_at_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    pub granularity: EvidenceGranularity,
    pub source: EvidenceSource,
    pub fragment: String,
    pub score: f64,
    pub partial_scores: PartialScores,
}

/// Structured read-only result returned by [`crate::explain_query`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievalResult {
    pub api_version: String,
    pub repo_id: String,
    pub query: String,
    pub items: Vec<Evidence>,
    pub confidence: ConfidenceLevel,
    pub status: RetrievalStatus,
    pub message: String,
    pub index_state: RetrievalIndexState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<StaleReason>,
    pub weights_used: SignalWeights,
    pub total_candidates: usize,
}

/// Related commit discovered via [`crate::related_commits`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelatedCommit {
    pub commit_hash: String,
    pub commit_time: String,
    pub author_name: String,
    pub author_email: String,
    pub message_subject: String,
    pub shared_file_ids: Vec<String>,
    pub score: f64,
    pub partial_scores: PartialScores,
    pub reasons: Vec<String>,
}

/// Default TTL in seconds for generated mutation previews (`15` minutes per `SPEC-006`).
pub const DEFAULT_PREVIEW_TTL_SECONDS: i64 = 900;

/// Target selector accepted by [`crate::preview_restore_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RestoreTarget {
    Commit { hash: String },
    Date { value: String },
}

/// Type of safe two-phase mutation represented by a [`DiffPreview`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Restore,
    PartialRevert,
}

impl OperationKind {
    /// Stable SQL/string identifier for `pending_previews.operation_kind`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Restore => "restore",
            Self::PartialRevert => "partial_revert",
        }
    }

    /// Parses a persisted SQL identifier into an [`OperationKind`].
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "restore" => Some(Self::Restore),
            "partial_revert" => Some(Self::PartialRevert),
            _ => None,
        }
    }
}

/// Lifecycle state of a persisted mutation preview (`data-model.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewStatus {
    Pending,
    Consumed,
}

impl PreviewStatus {
    /// Stable SQL/string identifier for `pending_previews.status`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Consumed => "consumed",
        }
    }

    /// Parses a persisted SQL identifier into a [`PreviewStatus`].
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "consumed" => Some(Self::Consumed),
            _ => None,
        }
    }
}

/// Warning codes emitted inside [`DiffPreview::warnings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewWarningCode {
    DirtyWorktree,
    RenameDetected,
    RelatedTestsLikely,
    ConflictDetected,
    NoChanges,
}

/// Structured warning attached to a [`DiffPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewWarning {
    pub code: PreviewWarningCode,
    pub message: String,
    pub related_paths: Vec<String>,
}

/// Per-file diff projection inside [`DiffPreview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub requested_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub historical_path: Option<String>,
    pub current_path: String,
    pub file_id: String,
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
    pub has_conflict: bool,
    pub is_deleted_after: bool,
}

/// Aggregated statistics for a [`DiffPreview`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffPreviewStats {
    pub files_affected: usize,
    pub additions: usize,
    pub deletions: usize,
    pub has_conflicts: bool,
}

/// Read-only preview artifact returned by `preview_restore_file` and `preview_partial_revert`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffPreview {
    pub api_version: String,
    pub repo_id: String,
    pub preview_id: String,
    pub operation_kind: OperationKind,
    pub status: PreviewStatus,
    pub created_at_utc: String,
    pub expires_at_utc: String,
    pub head_commit_hash: String,
    pub target_commit_hash: String,
    pub target_spec: String,
    pub stats: DiffPreviewStats,
    pub files: Vec<FileDiff>,
    pub warnings: Vec<PreviewWarning>,
}

/// Optional parameters supplied to `apply_restore` and `apply_partial_revert`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Result returned after a successful non-destructive `apply_*` operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyResult {
    pub api_version: String,
    pub repo_id: String,
    pub preview_id: String,
    pub operation_kind: OperationKind,
    pub commit_hash: String,
    pub branch_name: String,
    pub created_branch: bool,
    pub applied_paths: Vec<String>,
    pub commit_message: String,
}

/// Internal precondition snapshot per file persisted in `pending_previews.snapshot_json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTargetSnapshot {
    pub requested_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub historical_path: Option<String>,
    pub current_path: String,
    pub file_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_blob_oid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_blob_oid: Option<String>,
    pub has_conflict: bool,
}

/// Internal precondition snapshot persisted in `pending_previews.snapshot_json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewSnapshot {
    pub head_commit_hash: String,
    pub target_commit_hash: String,
    pub target_spec: String,
    pub files: Vec<FileTargetSnapshot>,
}
