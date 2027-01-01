import { translateError } from '../i18n';
import {
  loadPreferences,
  removeRecentRepo,
  savePreferences,
  upsertRecentRepo,
  type StorageLike,
} from '../services/preferences';
import type { DesktopApiClient } from '../services/tauriClient';
import type {
  CommitDiff,
  CommitSummary,
  DesktopPreferences,
  DiffViewMode,
  FileHistoryResult,
  IndexJobInfo,
  IndexMode,
  IndexStatus,
  IndexedFileSummary,
  ModuleEvolution,
  ModuleSummary,
  OwnershipSummary,
  RepoHandle,
  RepoStatus,
  SelectionMode,
  UiErrorState,
} from '../types/ipc';

export const JOB_POLL_INTERVAL_MS = 250;

export interface RepoSessionSnapshot {
  sessionToken: number;
  coreApiVersion: string;
  appVersion: string;
  preferences: DesktopPreferences;
  repoPath: string | null;
  repoHandle: RepoHandle | null;
  repoStatus: RepoStatus | null;
  indexStatus: IndexStatus | null;
  activeJob: IndexJobInfo | null;
  isLoadingRepo: boolean;
  selectionMode: SelectionMode;
  indexedFiles: IndexedFileSummary[];
  selectedFilePath: string | null;
  fileHistory: FileHistoryResult | null;
  modules: ModuleSummary[];
  selectedModuleName: string | null;
  moduleEvolution: ModuleEvolution | null;
  ownershipSummary: OwnershipSummary | null;
  isLoadingTimeline: boolean;
  selectedCommitHash: string | null;
  commitSummary: CommitSummary | null;
  commitDiff: CommitDiff | null;
  isLoadingDiff: boolean;
  followRenames: boolean;
  diffViewMode: DiffViewMode;
  diffExpandedFull: boolean;
  uiError: UiErrorState | null;
}

export interface TimelineCommitItem {
  hash: string;
  shortHash: string;
  authorName: string;
  authorEmail: string;
  authoredAtUtc: string;
  subject: string;
  isMerge: boolean;
  changeType?: 'add' | 'mod' | 'del' | 'rename';
  pathAtCommit?: string;
  oldPathAtCommit?: string;
  crossModule?: boolean;
  touchedModules?: string[];
}

export function deriveTimelineItems(snapshot: RepoSessionSnapshot): TimelineCommitItem[] {
  if (snapshot.selectionMode === 'file') {
    const entries = snapshot.fileHistory?.entries ?? [];
    return entries.map((entry) => ({
      hash: entry.commit_hash,
      shortHash: entry.commit_hash.slice(0, 7),
      authorName: entry.author_name,
      authorEmail: entry.author_email,
      authoredAtUtc: entry.authored_at,
      subject: entry.message_subject,
      isMerge: entry.is_merge,
      changeType: entry.change_type,
      pathAtCommit: entry.path_at_commit,
      oldPathAtCommit: entry.old_path_at_commit,
    }));
  }

  const commits = snapshot.moduleEvolution?.commits ?? [];
  return commits.map((entry) => ({
    hash: entry.hash,
    shortHash: entry.hash.slice(0, 7),
    authorName: entry.author_name,
    authorEmail: entry.author_email,
    authoredAtUtc: entry.authored_at_utc,
    subject: entry.message_subject,
    isMerge: entry.is_merge,
    crossModule: entry.cross_module,
    touchedModules: entry.touched_modules,
  }));
}

/**
 * Pure TypeScript controller managing `ActiveRepoSession` invariants:
 * - Increments `sessionToken` on every hot repository switch to discard stale IPC responses.
 * - Cancels visual polling for previous repo's job without cancelling the SQLite background job.
 * - Enforces no silent `catch` blocks (all rejections become localized `UiErrorState`).
 */
export class RepoSessionController {
  private state: RepoSessionSnapshot;
  private readonly api: DesktopApiClient;
  private readonly storage: StorageLike | null | undefined;
  private readonly listeners = new Set<(state: RepoSessionSnapshot) => void>();
  private pollTimer: ReturnType<typeof setInterval> | null = null;
  private timelineReqToken = 0;
  private diffReqToken = 0;
  private isDisposed = false;

  constructor(api: DesktopApiClient, storage?: StorageLike | null) {
    this.api = api;
    this.storage = storage;
    const prefs = loadPreferences(storage);
    this.state = {
      sessionToken: 0,
      coreApiVersion: '0.1.0',
      appVersion: '0.1.0',
      preferences: prefs,
      repoPath: null,
      repoHandle: null,
      repoStatus: null,
      indexStatus: null,
      activeJob: null,
      isLoadingRepo: false,
      selectionMode: 'file',
      indexedFiles: [],
      selectedFilePath: null,
      fileHistory: null,
      modules: [],
      selectedModuleName: null,
      moduleEvolution: null,
      ownershipSummary: null,
      isLoadingTimeline: false,
      selectedCommitHash: null,
      commitSummary: null,
      commitDiff: null,
      isLoadingDiff: false,
      followRenames: prefs.followRenames,
      diffViewMode: prefs.diffViewMode,
      diffExpandedFull: false,
      uiError: null,
    };
  }

  getSnapshot(): RepoSessionSnapshot {
    return this.state;
  }

  subscribe(listener: (state: RepoSessionSnapshot) => void): () => void {
    this.listeners.add(listener);
    listener(this.state);
    return () => {
      this.listeners.delete(listener);
    };
  }

  dispose(): void {
    this.isDisposed = true;
    this.stopPolling();
    this.listeners.clear();
  }

  private patch(partial: Partial<RepoSessionSnapshot>): void {
    if (this.isDisposed) {
      return;
    }
    this.state = { ...this.state, ...partial };
    for (const listener of this.listeners) {
      listener(this.state);
    }
  }

  private stopPolling(): void {
    if (this.pollTimer !== null) {
      clearInterval(this.pollTimer);
      this.pollTimer = null;
    }
  }

  private startPolling(repoPath: string, jobId: string, token: number): void {
    this.stopPolling();
    this.pollTimer = setInterval(() => {
      void this.pollJobTick(repoPath, jobId, token);
    }, JOB_POLL_INTERVAL_MS);
  }

  async pollJobTick(repoPath: string, jobId: string, token: number): Promise<void> {
    if (token !== this.state.sessionToken || this.state.repoPath !== repoPath) {
      this.stopPolling();
      return;
    }
    try {
      const info = await this.api.getIndexJob(repoPath, jobId);
      if (token !== this.state.sessionToken || this.state.repoPath !== repoPath) {
        return;
      }
      this.patch({ activeJob: info });
      if (info.status !== 'running') {
        this.stopPolling();
        await this.refreshAfterIndexFinished(repoPath, token);
      }
    } catch (error) {
      if (token !== this.state.sessionToken) {
        return;
      }
      this.stopPolling();
      this.patch({ uiError: translateError(error) });
    }
  }

  private async refreshAfterIndexFinished(repoPath: string, token: number): Promise<void> {
    try {
      const [status, idx] = await Promise.all([
        this.api.repoStatus(repoPath),
        this.api.indexStatus(repoPath),
      ]);
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({
        repoStatus: status,
        indexStatus: idx,
        activeJob: idx.active_job ?? idx.last_job ?? this.state.activeJob,
      });
      if (idx.db_exists && idx.indexed_commits_count > 0) {
        await this.loadCatalogs(repoPath, token);
      }
    } catch (error) {
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({ uiError: translateError(error) });
    }
  }

  async init(): Promise<void> {
    try {
      const info = await this.api.appInfo();
      this.patch({
        coreApiVersion: info.core_api_version,
        appVersion: info.app_version,
      });
    } catch (error) {
      this.patch({ uiError: translateError(error) });
    }
  }

  clearError(): void {
    this.patch({ uiError: null });
  }

  reportError(error: unknown): void {
    this.patch({ uiError: translateError(error) });
  }

  /** Opens a repository without auto-indexing. Hot-switches safely cancelling previous polling only. */
  async openRepository(path: string): Promise<void> {
    const trimmed = path.trim();
    if (!trimmed) {
      return;
    }

    const token = this.state.sessionToken + 1;
    this.stopPolling();
    this.timelineReqToken += 1;
    this.diffReqToken += 1;

    this.patch({
      sessionToken: token,
      isLoadingRepo: true,
      uiError: null,
      repoPath: trimmed,
      repoHandle: null,
      repoStatus: null,
      indexStatus: null,
      activeJob: null,
      indexedFiles: [],
      selectedFilePath: null,
      fileHistory: null,
      modules: [],
      selectedModuleName: null,
      moduleEvolution: null,
      ownershipSummary: null,
      selectedCommitHash: null,
      commitSummary: null,
      commitDiff: null,
      diffExpandedFull: false,
    });

    try {
      const handle = await this.api.openRepo(trimmed);
      if (token !== this.state.sessionToken) {
        return;
      }

      const [repoStatus, indexStatus] = await Promise.all([
        this.api.repoStatus(handle.canonical_root),
        this.api.indexStatus(handle.canonical_root),
      ]);
      if (token !== this.state.sessionToken) {
        return;
      }

      const nextPrefs = upsertRecentRepo(
        this.state.preferences,
        handle.canonical_root,
        handle.repo_id,
      );
      savePreferences(nextPrefs, this.storage);

      this.patch({
        repoPath: handle.canonical_root,
        repoHandle: handle,
        repoStatus,
        indexStatus,
        activeJob: indexStatus.active_job ?? null,
        preferences: nextPrefs,
        isLoadingRepo: false,
      });

      if (indexStatus.active_job && indexStatus.active_job.status === 'running') {
        this.startPolling(handle.canonical_root, indexStatus.active_job.job_id, token);
      }

      if (indexStatus.db_exists && indexStatus.indexed_commits_count > 0) {
        await this.loadCatalogs(handle.canonical_root, token);
      }
    } catch (error) {
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({
        isLoadingRepo: false,
        uiError: translateError(error),
      });
    }
  }

  /** Explicitly starts full or incremental indexing in background (never called automatically). */
  async startReindex(mode: IndexMode): Promise<void> {
    const repoPath = this.state.repoPath;
    if (!repoPath) {
      return;
    }
    const token = this.state.sessionToken;
    this.patch({ uiError: null });

    try {
      const handle = await this.api.startReindex(repoPath, mode);
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({ activeJob: handle.job });
      if (handle.job.status === 'running') {
        this.startPolling(repoPath, handle.job.job_id, token);
      } else {
        await this.refreshAfterIndexFinished(repoPath, token);
      }
    } catch (error) {
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({ uiError: translateError(error) });
    }
  }

  dismissFinishedJob(): void {
    if (this.state.activeJob && this.state.activeJob.status !== 'running') {
      this.patch({ activeJob: null });
    }
  }

  /** Removes a recent repo entry and cleans its isolated local index via `remove_repo_index`. */
  async removeRepository(rootPath: string): Promise<void> {
    try {
      await this.api.removeRepoIndex(rootPath);
      const nextPrefs = removeRecentRepo(this.state.preferences, rootPath);
      savePreferences(nextPrefs, this.storage);

      const isActive =
        this.state.repoPath !== null &&
        this.state.repoPath.replace(/\\/g, '/').toLowerCase() ===
          rootPath.replace(/\\/g, '/').toLowerCase();

      if (isActive) {
        this.stopPolling();
        this.timelineReqToken += 1;
        this.diffReqToken += 1;
        this.patch({
          sessionToken: this.state.sessionToken + 1,
          preferences: nextPrefs,
          repoPath: null,
          repoHandle: null,
          repoStatus: null,
          indexStatus: null,
          activeJob: null,
          indexedFiles: [],
          selectedFilePath: null,
          fileHistory: null,
          modules: [],
          selectedModuleName: null,
          moduleEvolution: null,
          ownershipSummary: null,
          selectedCommitHash: null,
          commitSummary: null,
          commitDiff: null,
          diffExpandedFull: false,
          uiError: null,
        });
      } else {
        this.patch({ preferences: nextPrefs });
      }
    } catch (error) {
      this.patch({ uiError: translateError(error) });
    }
  }

  removeRecentEntryOnly(rootPath: string): void {
    const nextPrefs = removeRecentRepo(this.state.preferences, rootPath);
    savePreferences(nextPrefs, this.storage);
    this.patch({ preferences: nextPrefs, uiError: null });
  }

  async loadCatalogs(repoPath: string, token: number = this.state.sessionToken): Promise<void> {
    try {
      const [files, modules] = await Promise.all([
        this.api.listIndexedFiles(repoPath),
        this.api.listModules(repoPath),
      ]);
      if (token !== this.state.sessionToken) {
        return;
      }

      const defaultFile =
        this.state.selectedFilePath &&
        files.some((f) => f.current_path === this.state.selectedFilePath)
          ? this.state.selectedFilePath
          : (files.find((f) => !f.is_deleted)?.current_path ?? files[0]?.current_path ?? null);

      const defaultModule =
        this.state.selectedModuleName &&
        modules.some((m) => m.name === this.state.selectedModuleName)
          ? this.state.selectedModuleName
          : (modules[0]?.name ?? null);

      this.patch({
        indexedFiles: files,
        modules,
        selectedFilePath: defaultFile,
        selectedModuleName: defaultModule,
      });

      if (this.state.selectionMode === 'file' && defaultFile) {
        await this.selectFile(defaultFile);
      } else if (this.state.selectionMode === 'module' && defaultModule) {
        await this.selectModule(defaultModule);
      }
    } catch (error) {
      if (token !== this.state.sessionToken) {
        return;
      }
      this.patch({ uiError: translateError(error) });
    }
  }

  async setSelectionMode(mode: SelectionMode): Promise<void> {
    if (this.state.selectionMode === mode) {
      return;
    }
    this.patch({ selectionMode: mode, uiError: null });
    if (mode === 'file' && this.state.selectedFilePath) {
      await this.selectFile(this.state.selectedFilePath);
    } else if (mode === 'module' && this.state.selectedModuleName) {
      await this.selectModule(this.state.selectedModuleName);
    }
  }

  async setFollowRenames(enabled: boolean): Promise<void> {
    const nextPrefs: DesktopPreferences = {
      ...this.state.preferences,
      followRenames: enabled,
    };
    savePreferences(nextPrefs, this.storage);
    this.patch({ followRenames: enabled, preferences: nextPrefs });
    if (this.state.selectionMode === 'file' && this.state.selectedFilePath) {
      await this.selectFile(this.state.selectedFilePath);
    }
  }

  setDiffViewMode(mode: DiffViewMode): void {
    const nextPrefs: DesktopPreferences = {
      ...this.state.preferences,
      diffViewMode: mode,
    };
    savePreferences(nextPrefs, this.storage);
    this.patch({ diffViewMode: mode, preferences: nextPrefs });
  }

  toggleDiffViewMode(): void {
    this.setDiffViewMode(this.state.diffViewMode === 'unified' ? 'side-by-side' : 'unified');
  }

  expandFullDiff(): void {
    this.patch({ diffExpandedFull: true });
  }

  async selectFile(filePath: string): Promise<void> {
    const repoPath = this.state.repoPath;
    if (!repoPath) {
      return;
    }
    const token = this.state.sessionToken;
    const reqToken = ++this.timelineReqToken;
    this.patch({
      selectionMode: 'file',
      selectedFilePath: filePath,
      isLoadingTimeline: true,
      uiError: null,
    });

    try {
      const [history, ownership] = await Promise.all([
        this.api.fileHistory(repoPath, filePath, this.state.followRenames),
        this.api.ownershipStats(repoPath, 'path', filePath).catch(() => null),
      ]);
      if (token !== this.state.sessionToken || reqToken !== this.timelineReqToken) {
        return;
      }

      const nextHash = history.entries[0]?.commit_hash ?? null;
      this.patch({
        fileHistory: history,
        ownershipSummary: ownership,
        isLoadingTimeline: false,
      });

      if (nextHash) {
        await this.selectCommit(nextHash);
      } else {
        this.patch({
          selectedCommitHash: null,
          commitSummary: null,
          commitDiff: null,
          diffExpandedFull: false,
        });
      }
    } catch (error) {
      if (token !== this.state.sessionToken || reqToken !== this.timelineReqToken) {
        return;
      }
      this.patch({
        isLoadingTimeline: false,
        fileHistory: null,
        uiError: translateError(error),
      });
    }
  }

  async selectModule(moduleName: string): Promise<void> {
    const repoPath = this.state.repoPath;
    if (!repoPath) {
      return;
    }
    const token = this.state.sessionToken;
    const reqToken = ++this.timelineReqToken;
    this.patch({
      selectionMode: 'module',
      selectedModuleName: moduleName,
      isLoadingTimeline: true,
      uiError: null,
    });

    try {
      const [evolution, ownership] = await Promise.all([
        this.api.moduleEvolution(repoPath, moduleName),
        this.api.ownershipStats(repoPath, 'module', moduleName),
      ]);
      if (token !== this.state.sessionToken || reqToken !== this.timelineReqToken) {
        return;
      }

      const nextHash = evolution.commits[0]?.hash ?? null;
      this.patch({
        moduleEvolution: evolution,
        ownershipSummary: ownership,
        isLoadingTimeline: false,
      });

      if (nextHash) {
        await this.selectCommit(nextHash);
      } else {
        this.patch({
          selectedCommitHash: null,
          commitSummary: null,
          commitDiff: null,
          diffExpandedFull: false,
        });
      }
    } catch (error) {
      if (token !== this.state.sessionToken || reqToken !== this.timelineReqToken) {
        return;
      }
      this.patch({
        isLoadingTimeline: false,
        moduleEvolution: null,
        ownershipSummary: null,
        uiError: translateError(error),
      });
    }
  }

  async selectCommit(commitHash: string): Promise<void> {
    const repoPath = this.state.repoPath;
    if (!repoPath) {
      return;
    }
    const token = this.state.sessionToken;
    const reqToken = ++this.diffReqToken;
    this.patch({
      selectedCommitHash: commitHash,
      isLoadingDiff: true,
      diffExpandedFull: false,
      uiError: null,
    });

    try {
      const [summary, diff] = await Promise.all([
        this.api.commitSummary(repoPath, commitHash),
        this.api.commitDiff(repoPath, commitHash),
      ]);
      if (token !== this.state.sessionToken || reqToken !== this.diffReqToken) {
        return;
      }
      this.patch({
        commitSummary: summary,
        commitDiff: diff,
        isLoadingDiff: false,
      });
    } catch (error) {
      if (token !== this.state.sessionToken || reqToken !== this.diffReqToken) {
        return;
      }
      this.patch({
        isLoadingDiff: false,
        commitSummary: null,
        commitDiff: null,
        uiError: translateError(error),
      });
    }
  }

  async navigateTimeline(delta: 1 | -1): Promise<void> {
    const items = deriveTimelineItems(this.state);
    if (items.length === 0) {
      return;
    }
    const currentIdx = items.findIndex((i) => i.hash === this.state.selectedCommitHash);
    const baseIdx = currentIdx === -1 ? 0 : currentIdx;
    const nextIdx = Math.min(Math.max(baseIdx + delta, 0), items.length - 1);
    const target = items[nextIdx];
    if (target && target.hash !== this.state.selectedCommitHash) {
      await this.selectCommit(target.hash);
    }
  }
}
