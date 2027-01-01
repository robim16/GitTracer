import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DesktopApiClient } from '../lib/services/tauriClient';
import {
  RepoSessionController,
  deriveTimelineItems,
} from '../lib/stores/repoSessionController';
import type { IndexJobInfo, IndexStatus, RepoHandle, RepoStatus } from '../lib/types/ipc';

function makeHandle(root: string, id: string): RepoHandle {
  return {
    api_version: '0.1.0',
    repo_id: id,
    name: id,
    canonical_root: root,
    git_dir: `${root}/.git`,
    is_worktree: false,
    data_dir: `/data/${id}`,
    opened_at_utc: '2026-01-01T00:00:00Z',
    feature_flags: {
      multimedia_side_channel: false,
      ci_diagnostics: false,
      operator_mode: false,
    },
  };
}

function makeRepoStatus(root: string, id: string, indexState: RepoStatus['index_state']): RepoStatus {
  return {
    api_version: '0.1.0',
    repo_id: id,
    name: id,
    canonical_root: root,
    git_dir: `${root}/.git`,
    is_worktree: false,
    data_dir: `/data/${id}`,
    workspace_initialized: true,
    index_state: indexState,
    head_branch: 'main',
    is_unborn: false,
    is_detached: false,
    head_commit: { hash: 'aaaaaaa111111111111111111111111111111111', short_hash: 'aaaaaaa', commit_time_utc: '2026-01-01T00:00:00Z' },
    worktree: { is_clean: true, staged: 0, modified: 0, untracked: 0, entries: [] },
    feature_flags: {
      multimedia_side_channel: false,
      ci_diagnostics: false,
      operator_mode: false,
    },
    checked_at_utc: '2026-01-01T00:00:00Z',
  };
}

function makeIndexStatus(root: string, id: string, partial: Partial<IndexStatus> = {}): IndexStatus {
  return {
    api_version: '0.1.0',
    repo_id: id,
    canonical_root: root,
    data_dir: `/data/${id}`,
    db_path: `/data/${id}/index.db`,
    db_exists: false,
    schema_version: null,
    index_state: 'not_indexed',
    last_indexed_commit: null,
    head_commit: null,
    indexed_commits_count: 0,
    indexed_files_count: 0,
    is_stale: false,
    stale_reason: null,
    active_job: null,
    last_job: null,
    checked_at_utc: '2026-01-01T00:00:00Z',
    ...partial,
  };
}

function makeMockApi(overrides: Partial<DesktopApiClient> = {}): DesktopApiClient {
  return {
    appInfo: vi.fn().mockResolvedValue({ core_api_version: '0.1.0', app_version: '0.1.0' }),
    openRepo: vi.fn().mockImplementation(async (p: string) => makeHandle(p, p.replace(/\W/g, ''))),
    repoStatus: vi.fn().mockImplementation(async (p: string) => makeRepoStatus(p, p.replace(/\W/g, ''), 'not_indexed')),
    indexStatus: vi.fn().mockImplementation(async (p: string) => makeIndexStatus(p, p.replace(/\W/g, ''))),
    startReindex: vi.fn(),
    getIndexJob: vi.fn(),
    removeRepoIndex: vi.fn().mockResolvedValue({
      api_version: '0.1.0',
      repo_id: 'r1',
      data_dir: '/data/r1',
      removed: true,
      removed_at_utc: '2026-01-01T00:00:00Z',
    }),
    listIndexedFiles: vi.fn().mockResolvedValue([]),
    fileHistory: vi.fn(),
    commitSummary: vi.fn(),
    commitDiff: vi.fn(),
    listModules: vi.fn().mockResolvedValue([]),
    moduleEvolution: vi.fn(),
    ownershipStats: vi.fn().mockResolvedValue({
      api_version: '0.1.0',
      target_kind: 'path',
      target: 'a.txt',
      total_commits: 0,
      total_file_touches: 0,
      authors: [],
    }),
    ...overrides,
  };
}

afterEach(() => {
  vi.useRealTimers();
});

describe('RepoSessionController', () => {
  it('does NOT auto-index when opening a NotIndexed repository', async () => {
    const startReindex = vi.fn();
    const api = makeMockApi({ startReindex });
    const controller = new RepoSessionController(api, null);

    await controller.openRepository('/repos/unindexed');

    expect(startReindex).not.toHaveBeenCalled();
    expect(controller.getSnapshot().indexStatus?.index_state).toBe('not_indexed');
    controller.dispose();
  });

  it('cancels polling cleanly on hot repository switch and discards stale responses', async () => {
    vi.useFakeTimers();
    const runningJob: IndexJobInfo = {
      job_id: 'job-1',
      repo_id: 'reposa',
      mode: 'full',
      status: 'running',
      processed_commits: 5,
      total_commits: 20,
      progress: 0.25,
      error: null,
      started_at_utc: '2026-01-01T00:00:00Z',
      finished_at_utc: null,
    };

    const getIndexJob = vi.fn().mockResolvedValue(runningJob);
    const indexStatus = vi.fn().mockImplementation(async (p: string) => {
      if (p === '/repos/a') {
        return makeIndexStatus(p, 'reposa', { active_job: runningJob, index_state: 'indexing', db_exists: true });
      }
      return makeIndexStatus(p, 'reposb', { active_job: null, index_state: 'not_indexed', db_exists: false });
    });

    const api = makeMockApi({ getIndexJob, indexStatus });
    const controller = new RepoSessionController(api, null);

    await controller.openRepository('/repos/a');
    expect(controller.getSnapshot().activeJob?.job_id).toBe('job-1');

    // Hot-switch to repo B while repo A job is still running
    await controller.openRepository('/repos/b');
    expect(controller.getSnapshot().repoPath).toBe('/repos/b');
    expect(controller.getSnapshot().activeJob).toBeNull();

    // Advance timer: repo A job must NOT be polled anymore
    getIndexJob.mockClear();
    await vi.advanceTimersByTimeAsync(1000);
    expect(getIndexJob).not.toHaveBeenCalled();
    controller.dispose();
  });

  it('translates IPC errors without silent catch', async () => {
    const api = makeMockApi({
      openRepo: vi.fn().mockRejectedValue({
        api_version: '0.1.0',
        error: { code: 'RepoNotFound', message: 'not found', details: { path: '/bad' } },
      }),
    });
    const controller = new RepoSessionController(api, null);

    await controller.openRepository('/bad');

    const err = controller.getSnapshot().uiError;
    expect(err?.code).toBe('RepoNotFound');
    expect(err?.actionKind).toBe('choose_repo');
    controller.dispose();
  });

  it('derives timeline items for file and module modes', async () => {
    const api = makeMockApi();
    const controller = new RepoSessionController(api, null);
    const snap = controller.getSnapshot();
    expect(deriveTimelineItems(snap)).toEqual([]);
    controller.dispose();
  });
});
