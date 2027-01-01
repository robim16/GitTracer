import { describe, expect, it } from 'vitest';
import {
  MAX_RECENT_REPOS,
  defaultPreferences,
  extractDisplayName,
  loadPreferences,
  removeRecentRepo,
  savePreferences,
  upsertRecentRepo,
  type StorageLike,
} from '../lib/services/preferences';

function makeMemoryStorage(): StorageLike {
  const map = new Map<string, string>();
  return {
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => {
      map.set(key, value);
    },
  };
}

describe('preferences service', () => {
  it('returns defaults when storage is empty or corrupted', () => {
    const storage = makeMemoryStorage();
    expect(loadPreferences(storage)).toEqual(defaultPreferences());
    storage.setItem('gittracer.desktop.prefs.v1', '{invalid-json');
    expect(loadPreferences(storage)).toEqual(defaultPreferences());
  });

  it('deduplicates recent repositories case-insensitively and preserves order', () => {
    let prefs = defaultPreferences();
    prefs = upsertRecentRepo(prefs, 'C:\\Repos\\Alpha', 'id-1', '2026-01-01T00:00:00Z');
    prefs = upsertRecentRepo(prefs, 'C:\\Repos\\Beta', 'id-2', '2026-01-02T00:00:00Z');
    prefs = upsertRecentRepo(prefs, 'c:/repos/alpha/', 'id-1', '2026-01-03T00:00:00Z');

    expect(prefs.recentRepos).toHaveLength(2);
    expect(prefs.recentRepos[0]?.rootPath).toBe('c:/repos/alpha/');
    expect(prefs.recentRepos[1]?.rootPath).toBe('C:\\Repos\\Beta');
  });

  it('caps recent repositories at MAX_RECENT_REPOS', () => {
    let prefs = defaultPreferences();
    for (let i = 0; i < MAX_RECENT_REPOS + 5; i += 1) {
      prefs = upsertRecentRepo(prefs, `/repos/r-${i}`, `id-${i}`);
    }
    expect(prefs.recentRepos).toHaveLength(MAX_RECENT_REPOS);
    expect(prefs.recentRepos[0]?.displayName).toBe(`r-${MAX_RECENT_REPOS + 4}`);
  });

  it('removes a recent entry and persists preferences cleanly', () => {
    const storage = makeMemoryStorage();
    let prefs = upsertRecentRepo(defaultPreferences(), '/repos/alpha', 'id-a');
    prefs = { ...prefs, diffViewMode: 'side-by-side', followRenames: false };
    savePreferences(prefs, storage);

    const loaded = loadPreferences(storage);
    expect(loaded.diffViewMode).toBe('side-by-side');
    expect(loaded.followRenames).toBe(false);
    expect(loaded.recentRepos).toHaveLength(1);

    const removed = removeRecentRepo(loaded, '/repos/alpha');
    expect(removed.recentRepos).toHaveLength(0);
    expect(extractDisplayName('C:\\dev\\GitTracer\\')).toBe('GitTracer');
  });
});
