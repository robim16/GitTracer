# Data Model (`SPEC-006`)

## 1. Persistencia SQLite (Migración forward-only `v5`)

Archivo: `<app_data_dir>/repos/<repo_id>/index.db` (nunca dentro de `.git`).
`CURRENT_SCHEMA_VERSION` pasa de `4` a `5`. Las migraciones `v1..v4` no se modifican.

### Tabla `pending_previews`

```sql
CREATE TABLE IF NOT EXISTS pending_previews (
    preview_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    operation_kind TEXT NOT NULL CHECK (operation_kind IN ('restore', 'partial_revert')),
    status TEXT NOT NULL CHECK (status IN ('pending', 'consumed')),
    head_commit_hash TEXT NOT NULL,
    target_commit_hash TEXT NOT NULL,
    target_spec TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    preview_json TEXT NOT NULL,
    created_at_utc TEXT NOT NULL,
    expires_at_utc TEXT NOT NULL,
    consumed_at_utc TEXT NULL
);

CREATE INDEX IF NOT EXISTS idx_pending_previews_repo_status
    ON pending_previews(repo_id, status, expires_at_utc);
```

### Transiciones de estado

```text
  [preview_*] ──► pending ──► [apply_* válido] ──► consumed
                     │
                     └──► (now_utc > expires_at_utc) ──► PreviewExpired (no muta)
```

- Un `preview_id` en estado `consumed` siempre responde `ApplyRejected` si se intenta reutilizar.

---

## 2. Tipos de Dominio (`gittracer-core/src/model.rs`)

### `RestoreTarget`

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RestoreTarget {
    Commit { hash: String },
    Date { value: String }, // 'YYYY-MM-DD' o ISO-8601 con 'Z'/'±HH:MM'
}
```

### `OperationKind` / `PreviewStatus`

```rust
pub enum OperationKind { Restore, PartialRevert } // snake_case: "restore" | "partial_revert"
pub enum PreviewStatus { Pending, Consumed }      // snake_case: "pending" | "consumed"
```

### `PreviewWarningCode` y `PreviewWarning`

```rust
pub enum PreviewWarningCode {
    DirtyWorktree,
    RenameDetected,
    RelatedTestsLikely,
    ConflictDetected,
    NoChanges,
}

pub struct PreviewWarning {
    pub code: PreviewWarningCode,
    pub message: String,          // en español
    pub related_paths: Vec<String>,
}
```

### `FileDiff`

```rust
pub struct FileDiff {
    pub requested_path: String,
    pub historical_path: Option<String>,
    pub current_path: String,
    pub file_id: String,
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
    pub has_conflict: bool,
    pub is_deleted_after: bool,
}
```

### `DiffPreviewStats` y `DiffPreview`

```rust
pub struct DiffPreviewStats {
    pub files_affected: usize,
    pub additions: usize,
    pub deletions: usize,
    pub has_conflicts: bool,
}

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
```

### `ApplyOptions` y `ApplyResult`

```rust
pub struct ApplyOptions {
    pub create_branch: Option<String>,
    pub message: Option<String>,
}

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
```

### `AmbiguousDateCandidate`

```rust
pub struct AmbiguousDateCandidate {
    pub commit_hash: String,
    pub timestamp_utc: String,
    pub message_subject: String,
}
```

### Snapshot interno (`PreviewSnapshot`, serializado en `snapshot_json`)

```rust
pub struct FileTargetSnapshot {
    pub requested_path: String,
    pub historical_path: Option<String>,
    pub current_path: String,
    pub file_id: String,
    pub head_blob_oid: Option<String>,   // None si el archivo no existe en HEAD
    pub target_blob_oid: Option<String>, // None si el resultado elimina el archivo
    pub has_conflict: bool,
}

pub struct PreviewSnapshot {
    pub head_commit_hash: String,
    pub target_commit_hash: String,
    pub target_spec: String,
    pub files: Vec<FileTargetSnapshot>,
}
```

## 3. Nuevas variantes de `CoreError` (`gittracer-core/src/error.rs`)

- `AmbiguousDate { path: String, date: String, candidates: Vec<AmbiguousDateCandidate> }` → code `"AmbiguousDate"`, exit code `1`.
- `DirtyWorktree { paths: Vec<String>, reason: String }` → code `"DirtyWorktree"`, exit code `3`.
- `PreviewExpired { preview_id: String, expires_at_utc: String }` → code `"PreviewExpired"`, exit code `3`.
- `ApplyRejected { preview_id: String, reason: String }` → code `"ApplyRejected"`, exit code `3`.

*(Se reutilizan `PathNotFound`, `NotIndexed`, `RepoNotFound`, `InvalidPath`, `InvalidCommitHash`, `InvalidDateRange`, `CommitNotFound` y `GitError` ya existentes.)*
