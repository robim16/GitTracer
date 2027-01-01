import type {
  DesktopPreferences,
  DiffViewMode,
  RecentRepositoryEntry,
} from '../types/ipc';

export const PREFERENCES_STORAGE_KEY = 'gittracer.desktop.prefs.v1';
export const MAX_RECENT_REPOS = 20;

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function getDefaultStorage(): StorageLike | null {
  if (typeof globalThis !== 'undefined' && 'localStorage' in globalThis) {
    try {
      return globalThis.localStorage;
    } catch {
      return null;
    }
  }
  return null;
}

export function defaultPreferences(): DesktopPreferences {
  return {
    version: 1,
    recentRepos: [],
    diffViewMode: 'unified',
    followRenames: true,
  };
}

export function extractDisplayName(rootPath: string): string {
  const cleaned = rootPath.replace(/[\\/]+$/, '');
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || rootPath;
}

function normalizeComparisonPath(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
}

export function loadPreferences(storage: StorageLike | null = getDefaultStorage()): DesktopPreferences {
  if (!storage) {
    return defaultPreferences();
  }
  try {
    const raw = storage.getItem(PREFERENCES_STORAGE_KEY);
    if (!raw) {
      return defaultPreferences();
    }
    const parsed = JSON.parse(raw) as Partial<DesktopPreferences>;
    const diffViewMode: DiffViewMode =
      parsed.diffViewMode === 'side-by-side' ? 'side-by-side' : 'unified';
    const followRenames =
      typeof parsed.followRenames === 'boolean' ? parsed.followRenames : true;
    const recentRepos = Array.isArray(parsed.recentRepos)
      ? parsed.recentRepos
          .filter(
            (entry): entry is RecentRepositoryEntry =>
              typeof entry === 'object' &&
              entry !== null &&
              typeof entry.rootPath === 'string' &&
              entry.rootPath.trim().length > 0 &&
              typeof entry.displayName === 'string' &&
              typeof entry.lastOpenedUtc === 'string',
          )
          .slice(0, MAX_RECENT_REPOS)
      : [];

    return {
      version: 1,
      recentRepos,
      diffViewMode,
      followRenames,
    };
  } catch {
    return defaultPreferences();
  }
}

export function savePreferences(
  prefs: DesktopPreferences,
  storage: StorageLike | null = getDefaultStorage(),
): void {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(PREFERENCES_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota errors so UI remains functional offline.
  }
}

export function upsertRecentRepo(
  prefs: DesktopPreferences,
  rootPath: string,
  repoId?: string,
  nowUtc: string = new Date().toISOString(),
): DesktopPreferences {
  const normalizedTarget = normalizeComparisonPath(rootPath);
  const filtered = prefs.recentRepos.filter(
    (entry) => normalizeComparisonPath(entry.rootPath) !== normalizedTarget,
  );
  const nextEntry: RecentRepositoryEntry = {
    rootPath,
    displayName: extractDisplayName(rootPath),
    repoId,
    lastOpenedUtc: nowUtc,
  };
  return {
    ...prefs,
    recentRepos: [nextEntry, ...filtered].slice(0, MAX_RECENT_REPOS),
  };
}

export function removeRecentRepo(
  prefs: DesktopPreferences,
  rootPath: string,
): DesktopPreferences {
  const normalizedTarget = normalizeComparisonPath(rootPath);
  return {
    ...prefs,
    recentRepos: prefs.recentRepos.filter(
      (entry) => normalizeComparisonPath(entry.rootPath) !== normalizedTarget,
    ),
  };
}
