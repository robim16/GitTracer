import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  AppInfo,
  CommitDiff,
  CommitSummary,
  FileHistoryResult,
  IndexJobHandle,
  IndexJobInfo,
  IndexMode,
  IndexStatus,
  IndexedFileSummary,
  ModuleEvolution,
  ModuleSummary,
  OwnershipSummary,
  RemoveRepoIndexResult,
  RepoHandle,
  RepoStatus,
} from '../types/ipc';

/** Opens a native OS folder picker and returns the selected directory path, or `null` on cancel. */
export async function pickRepositoryFolder(title: string): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title,
  });
  if (typeof selected === 'string' && selected.trim().length > 0) {
    return selected;
  }
  return null;
}

export const tauriClient = {
  appInfo(): Promise<AppInfo> {
    return invoke<AppInfo>('app_info');
  },
  openRepo(path: string): Promise<RepoHandle> {
    return invoke<RepoHandle>('open_repo', { path });
  },
  repoStatus(path: string): Promise<RepoStatus> {
    return invoke<RepoStatus>('repo_status', { path });
  },
  indexStatus(path: string): Promise<IndexStatus> {
    return invoke<IndexStatus>('index_status', { path });
  },
  startReindex(path: string, mode: IndexMode): Promise<IndexJobHandle> {
    return invoke<IndexJobHandle>('start_reindex', { path, mode });
  },
  getIndexJob(path: string, jobId: string): Promise<IndexJobInfo> {
    return invoke<IndexJobInfo>('get_index_job', { path, jobId });
  },
  removeRepoIndex(path: string): Promise<RemoveRepoIndexResult> {
    return invoke<RemoveRepoIndexResult>('remove_repo_index', { path });
  },
  listIndexedFiles(path: string): Promise<IndexedFileSummary[]> {
    return invoke<IndexedFileSummary[]>('list_indexed_files', { path });
  },
  fileHistory(
    path: string,
    filePath: string,
    followRenames: boolean,
  ): Promise<FileHistoryResult> {
    return invoke<FileHistoryResult>('file_history', {
      path,
      filePath,
      followRenames,
    });
  },
  commitSummary(path: string, commitHash: string): Promise<CommitSummary> {
    return invoke<CommitSummary>('commit_summary', { path, commitHash });
  },
  commitDiff(path: string, commitHash: string): Promise<CommitDiff> {
    return invoke<CommitDiff>('commit_diff', { path, commitHash });
  },
  listModules(path: string): Promise<ModuleSummary[]> {
    return invoke<ModuleSummary[]>('list_modules', { path });
  },
  moduleEvolution(
    path: string,
    moduleName: string,
    from?: string,
    to?: string,
  ): Promise<ModuleEvolution> {
    return invoke<ModuleEvolution>('module_evolution', {
      path,
      moduleName,
      from,
      to,
    });
  },
  ownershipStats(
    path: string,
    targetKind: 'module' | 'path',
    targetValue: string,
  ): Promise<OwnershipSummary> {
    return invoke<OwnershipSummary>('ownership_stats', {
      path,
      targetKind,
      targetValue,
    });
  },
};

export type DesktopApiClient = typeof tauriClient;
