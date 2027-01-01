# Data Model: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Feature**: `008-desktop-shell-evolution-timeline`
**Date**: 2027-01-01
**Persistence Impact**: **No SQLite schema changes** (`CURRENT_SCHEMA_VERSION` stays at v6). Local UI preferences only (`localStorage`).

---

## 1. Additive Read-Only Core Types (`gittracer-core`)

These structs are serialized directly across the Tauri IPC boundary as JSON.

### `IndexedFileSummary`

Returned by `list_indexed_files(repo_path)` to populate the file selector in `EvolutionTimeline`.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | `string` | Stable lineage identifier from `files` table |
| `current_path` | `string` | Repository-relative normalized path (POSIX `/` separators) |
| `is_deleted` | `boolean` | `true` if deleted at `HEAD` |
| `last_commit_hash` | `string` | Most recent commit hash touching this lineage |

### `CommitDiff`

Returned by `commit_diff(repo_path, commit_hash)` for `DiffPane`.

| Field | Type | Notes |
|-------|------|-------|
| `api_version` | `string` | Semver `CORE_API_VERSION` |
| `repo_id` | `string` | Deterministic repo identifier |
| `commit_hash` | `string` | Full 40-char SHA |
| `parent_hash` | `string?` | First parent SHA (`null` for root commit) |
| `is_merge` | `boolean` | `true` if commit has ≥ 2 parents |
| `total_additions` | `number` | Sum of added lines across all files |
| `total_deletions` | `number` | Sum of deleted lines across all files |
| `total_lines` | `number` | Total diff lines (used for UI truncation threshold) |
| `total_bytes` | `number` | Approximate UTF-8 byte size of diff text |
| `files` | `DiffFileEntry[]` | Ordered by `new_path` / `old_path` |

### `DiffFileEntry`

| Field | Type | Notes |
|-------|------|-------|
| `old_path` | `string?` | Normalized path before commit (`null` on add) |
| `new_path` | `string?` | Normalized path after commit (`null` on delete) |
| `change_type` | `ChangeType` | `added \| modified \| deleted \| renamed \| copied \| unknown` |
| `additions` | `number` | Added lines in this file |
| `deletions` | `number` | Deleted lines in this file |
| `is_binary` | `boolean` | `true` if binary content (no text hunks) |
| `hunks` | `DiffHunk[]` | Structured hunks for `unified` and `side-by-side` rendering |

### `DiffHunk` & `DiffLine`

- `DiffHunk`: `{ header: string, old_start: number, old_lines: number, new_start: number, new_lines: number, lines: DiffLine[] }`
- `DiffLine`: `{ kind: 'context' | 'addition' | 'deletion' | 'header', old_lineno?: number, new_lineno?: number, content: string }`

---

## 2. Frontend State & View Entities (`apps/desktop`)

### `RecentRepositoryEntry` (persisted in `localStorage` key `gittracer.desktop.prefs.v1`)

| Field | Type | Validation |
|-------|------|------------|
| `rootPath` | `string` | Non-empty absolute path |
| `displayName` | `string` | Basename of `rootPath` |
| `repoId` | `string?` | Last known `repo_id` from Core |
| `lastOpenedUtc` | `string` | ISO-8601 UTC timestamp |

### `DesktopPreferences` (persisted in `localStorage`)

| Field | Type | Default |
|-------|------|---------|
| `version` | `1` | `1` |
| `recentRepos` | `RecentRepositoryEntry[]` | `[]` (capped at 20 entries, deduped by normalized path) |
| `diffViewMode` | `'unified' \| 'side-by-side'` | `'unified'` |
| `followRenames` | `boolean` | `true` |

### `ActiveRepoSession` (in-memory reactive store)

| Field | Type | Notes |
|-------|------|-------|
| `sessionToken` | `number` | Incremented on every repo switch or selection reload to discard stale IPC responses |
| `repoPath` | `string \| null` | Active repository path |
| `repoHandle` | `RepoHandle \| null` | Returned by `open_repo` |
| `repoStatus` | `RepoStatus \| null` | Returned by `repo_status` |
| `indexStatus` | `IndexStatus \| null` | Returned by `index_status` |
| `activeJob` | `IndexJobInfo \| null` | Current background job for the **active** repo only |
| `selectionMode` | `'file' \| 'module'` | Active `EvolutionTimeline` mode |
| `selectedFilePath` | `string \| null` | Normalized path selected in file mode |
| `selectedModuleName` | `string \| null` | Module name selected in module mode |
| `selectedCommitHash` | `string \| null` | Active commit shown in `DiffPane` |
| `followRenames` | `boolean` | Default `true` |
| `diffViewMode` | `'unified' \| 'side-by-side'` | Default `'unified'`, synced to `DesktopPreferences` |
| `diffExpandedFull` | `boolean` | Reset to `false` whenever `selectedCommitHash` changes |
| `uiError` | `UiErrorState \| null` | Localized error derived from `ErrorEnvelope` |

### `UiErrorState`

| Field | Type | Notes |
|-------|------|-------|
| `code` | `string` | Stable `CoreError::code()` identifier |
| `title` | `string` | Localized Spanish short title |
| `message` | `string` | Localized Spanish user-facing explanation |
| `technicalHint` | `string?` | Safe non-secret hint (e.g. `git_code/klass` for `GitError`) |
| `actionKind` | `'choose_repo' \| 'remove_recent' \| 'start_index' \| 'start_full_reindex' \| 'retry' \| null` | Optional contextual recovery CTA |

---

## 3. State Transitions

### Index State Machine (UI view)

```text
NotIndexed ──[user clicks "Indexar repositorio"]──► Indexing (IndexProgress non-modal)
Indexing   ──[job status = Completed]──────────────► Indexed
Indexing   ──[job status = Failed]─────────────────► UiErrorState + action "Reintentar"
Indexed    ──[stale detected via index_status]─────► Stale (non-modal banner + "Reindexar")
Stale      ──[user clicks "Reindexar"]─────────────► Indexing (Incremental or Full per StaleReason)
```

### Hot Repository Switch Invariant

1. Increment `sessionToken`.
2. Stop polling timer for previous repo's `activeJob` (does **NOT** abort the Core background thread or SQLite job row).
3. Clear `selectedFilePath`, `selectedModuleName`, `selectedCommitHash`, `diffExpandedFull`, and `uiError`.
4. Call `open_repo`, `repo_status`, and `index_status` for the new path.
5. Ignore any in-flight IPC promise whose captured `token !== sessionToken`.
6. If the new repo already has an active job in `index_status`, resume polling for **that** repo.
