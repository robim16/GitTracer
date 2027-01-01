# Contracts: Tauri IPC Commands (`crates/gittracer-tauri`)

**Feature**: `008-desktop-shell-evolution-timeline`
**API Version**: `gittracer_core::CORE_API_VERSION`
**Error Type**: Every command returns `Result<T, ErrorEnvelope>` serialized as JSON without `panic`.

---

## Error Envelope Format

```json
{
  "api_version": "0.1.0",
  "error": {
    "code": "RepoNotFound",
    "message": "No se encontró un repositorio Git válido en '...'.",
    "details": { "path": "..." }
  }
}
```

Frontend MUST map `error.code` via `apps/desktop/src/lib/i18n/es.ts` and never expose raw stacktraces or secrets.

---

## Command Table

| Command | Input Arguments (JSON) | Output (`Ok(T)`) | Core Function Called |
|---------|------------------------|------------------|----------------------|
| `app_info` | `{}` | `{ core_api_version: string, app_version: string }` | `CORE_API_VERSION` |
| `open_repo` | `{ path: string }` | `RepoHandle` | `gittracer_core::open_repo` |
| `repo_status` | `{ path: string }` | `RepoStatus` | `gittracer_core::repo_status` |
| `index_status` | `{ path: string }` | `IndexStatus` | `gittracer_core::index_status` |
| `start_reindex` | `{ path: string, mode: "full" \| "incremental" }` | `IndexJobHandle` | `gittracer_core::reindex` |
| `get_index_job` | `{ path: string, job_id: string }` | `IndexJobInfo` | `gittracer_core::get_index_job` |
| `remove_repo_index` | `{ path: string }` | `RemoveRepoIndexResult` | `gittracer_core::remove_repo_index` |
| `list_indexed_files` | `{ path: string }` | `IndexedFileSummary[]` | `gittracer_core::list_indexed_files` *(new read-only)* |
| `file_history` | `{ path: string, file_path: string, follow_renames: boolean }` | `FileHistoryResult` | `gittracer_core::file_history` |
| `commit_summary` | `{ path: string, commit_hash: string }` | `CommitSummary` | `gittracer_core::commit_summary` |
| `commit_diff` | `{ path: string, commit_hash: string }` | `CommitDiff` | `gittracer_core::commit_diff` *(new read-only)* |
| `list_modules` | `{ path: string }` | `ModuleSummary[]` | `gittracer_core::list_modules` |
| `module_evolution` | `{ path: string, module_name: string, from?: string, to?: string }` | `ModuleEvolution` | `gittracer_core::module_evolution` |
| `ownership_stats` | `{ path: string, target_kind: "module" \| "path", target_value: string }` | `OwnershipSummary` | `gittracer_core::ownership_stats` |

---

## Invariants

1. **Pure Transport**: `crates/gittracer-tauri` MUST only convert IPC arguments (`PathBuf`, `IndexMode`, `OwnershipTarget`), invoke `gittracer_core::*`, and map `CoreError` via `err.to_envelope()`.
2. **Off-Main-Thread Execution**: Commands performing Git/SQLite I/O SHOULD execute via `tauri::async_runtime::spawn_blocking` so the WebView IPC loop never stalls during indexing or large diff extraction.
3. **No Mutations**: No `preview_*` or `apply_*` mutation commands are exposed in `SPEC-008` (deferred to `SPEC-009`).
4. **No `panic` / `unwrap` / `expect`**: Crate-level `#![forbid(unsafe_code)]` and `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]`.
5. **Rename Preservation**: `file_history` defaults to `follow_renames: true` in the frontend; `commit_diff` preserves `old_path` and `new_path` for `ChangeType::Renamed`.
6. **File Picker Dialog**: Folder selection uses the Tauri dialog plugin (`@tauri-apps/plugin-dialog` / `tauri-plugin-dialog`) returning only the selected directory path string.
