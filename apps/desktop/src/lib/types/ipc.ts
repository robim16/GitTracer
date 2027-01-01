export type IndexState = 'not_indexed' | 'indexed' | 'behind' | 'stale' | 'indexing';

export type IndexMode = 'full' | 'incremental';

export type IndexJobStatus = 'running' | 'completed' | 'failed' | 'cancelled';

export type StaleReason =
  | 'last_commit_missing'
  | 'history_diverged_or_rewritten'
  | 'unborn_head_mismatch';

export type ChangeType = 'add' | 'mod' | 'del' | 'rename';

export type DiffLineKind = 'context' | 'addition' | 'deletion' | 'header';

export type DiffViewMode = 'unified' | 'side-by-side';

export type SelectionMode = 'file' | 'module';

export type ModuleSource = 'explicit' | 'heuristic' | 'root';

export interface ErrorBody {
  code: string;
  message: string;
  details?: Record<string, unknown>;
}

export interface ErrorEnvelope {
  api_version: string;
  error: ErrorBody;
}

export interface AppInfo {
  core_api_version: string;
  app_version: string;
}

export interface FeatureFlags {
  multimedia_side_channel: boolean;
  ci_diagnostics: boolean;
  operator_mode: boolean;
}

export interface HeadCommit {
  hash: string;
  short_hash: string;
  commit_time_utc: string;
}

export interface WorktreeEntry {
  path: string;
  status: 'staged' | 'modified' | 'untracked' | 'conflicted';
}

export interface WorktreeSummary {
  is_clean: boolean;
  staged: number;
  modified: number;
  untracked: number;
  entries: WorktreeEntry[];
}

export interface RepoHandle {
  api_version: string;
  repo_id: string;
  name: string;
  canonical_root: string;
  git_dir: string;
  is_worktree: boolean;
  data_dir: string;
  opened_at_utc: string;
  feature_flags: FeatureFlags;
}

export interface RepoStatus {
  api_version: string;
  repo_id: string;
  name: string;
  canonical_root: string;
  git_dir: string;
  is_worktree: boolean;
  data_dir: string;
  workspace_initialized: boolean;
  index_state: IndexState;
  head_branch: string | null;
  is_unborn: boolean;
  is_detached: boolean;
  head_commit: HeadCommit | null;
  worktree: WorktreeSummary;
  feature_flags: FeatureFlags;
  checked_at_utc: string;
}

export interface IndexJobInfo {
  job_id: string;
  repo_id: string;
  mode: IndexMode;
  status: IndexJobStatus;
  processed_commits: number;
  total_commits: number | null;
  progress: number;
  error: string | null;
  started_at_utc: string;
  finished_at_utc: string | null;
}

export interface IndexJobHandle {
  api_version: string;
  repo_id: string;
  job: IndexJobInfo;
}

export interface IndexStatus {
  api_version: string;
  repo_id: string;
  canonical_root: string;
  data_dir: string;
  db_path: string;
  db_exists: boolean;
  schema_version: number | null;
  index_state: IndexState;
  last_indexed_commit: string | null;
  head_commit: HeadCommit | null;
  indexed_commits_count: number;
  indexed_files_count: number;
  is_stale: boolean;
  stale_reason: StaleReason | null;
  active_job: IndexJobInfo | null;
  last_job: IndexJobInfo | null;
  checked_at_utc: string;
}

export interface RemoveRepoIndexResult {
  api_version: string;
  repo_id: string;
  data_dir: string;
  removed: boolean;
  removed_at_utc: string;
}

export interface IndexedFileSummary {
  file_id: string;
  current_path: string;
  is_deleted: boolean;
  last_commit_hash: string;
}

export interface FileHistoryEntry {
  commit_hash: string;
  parent_hashes: string[];
  is_merge: boolean;
  author_name: string;
  author_email: string;
  authored_at: string;
  message_subject: string;
  path_at_commit: string;
  old_path_at_commit?: string;
  change_type: ChangeType;
}

export interface FileHistoryResult {
  api_version: string;
  repo_id: string;
  file_id: string;
  requested_path: string;
  resolved_current_path: string;
  is_deleted: boolean;
  follow_renames: boolean;
  is_stale: boolean;
  stale_reason?: StaleReason;
  total_entries: number;
  has_multiple_lineages_for_path: boolean;
  entries: FileHistoryEntry[];
}

export interface CommitFileSummary {
  file_id: string;
  path_at_commit: string;
  old_path_at_commit?: string;
  change_type: ChangeType;
  diff_summary?: string;
}

export interface CommitSummary {
  api_version: string;
  repo_id: string;
  hash: string;
  parent_hashes: string[];
  is_merge: boolean;
  author_name: string;
  author_email: string;
  authored_at: string;
  message_subject: string;
  message_body: string;
  is_stale: boolean;
  stale_reason?: StaleReason;
  files: CommitFileSummary[];
}

export interface DiffLine {
  kind: DiffLineKind;
  old_lineno?: number;
  new_lineno?: number;
  content: string;
}

export interface DiffHunk {
  header: string;
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
  lines: DiffLine[];
}

export interface DiffFileEntry {
  old_path?: string;
  new_path?: string;
  change_type: ChangeType;
  additions: number;
  deletions: number;
  is_binary: boolean;
  hunks: DiffHunk[];
}

export interface CommitDiff {
  api_version: string;
  repo_id: string;
  commit_hash: string;
  parent_hash?: string;
  is_merge: boolean;
  total_additions: number;
  total_deletions: number;
  total_lines: number;
  total_bytes: number;
  files: DiffFileEntry[];
}

export interface ModuleSummary {
  module_id: string;
  name: string;
  path_prefix: string;
  is_root: boolean;
  source: ModuleSource;
  commit_count: number;
  file_count: number;
}

export interface ModuleCommitEntry {
  hash: string;
  author_name: string;
  author_email: string;
  authored_at_utc: string;
  message_subject: string;
  is_merge: boolean;
  cross_module: boolean;
  touched_modules: string[];
  files_in_module: string[];
}

export interface ModuleClusterSummary {
  cluster_id: string;
  label: string;
  window_days: number;
  commit_hashes: string[];
  scores: number[];
}

export interface ModuleEvolution {
  api_version: string;
  module: ModuleSummary;
  from_utc?: string;
  to_utc?: string;
  commit_count: number;
  cross_module_commit_count: number;
  unique_file_count: number;
  unique_author_count: number;
  commits: ModuleCommitEntry[];
  clusters: ModuleClusterSummary[];
}

export interface OwnershipEntry {
  author_email: string;
  display_name: string;
  unique_commits: number;
  files_touched: number;
  commit_share_pct: number;
  file_touch_share_pct: number;
  ownership_score: number;
  first_commit_at_utc: string;
  last_commit_at_utc: string;
}

export interface OwnershipSummary {
  api_version: string;
  target_kind: string;
  target: string;
  from_utc?: string;
  to_utc?: string;
  total_commits: number;
  total_file_touches: number;
  authors: OwnershipEntry[];
}

export interface RecentRepositoryEntry {
  rootPath: string;
  displayName: string;
  repoId?: string;
  lastOpenedUtc: string;
}

export interface DesktopPreferences {
  version: 1;
  recentRepos: RecentRepositoryEntry[];
  diffViewMode: DiffViewMode;
  followRenames: boolean;
}

export type UiErrorActionKind =
  | 'choose_repo'
  | 'remove_recent'
  | 'start_index'
  | 'start_full_reindex'
  | 'retry'
  | null;

export interface UiErrorState {
  code: string;
  title: string;
  message: string;
  technicalHint?: string;
  actionKind: UiErrorActionKind;
}
