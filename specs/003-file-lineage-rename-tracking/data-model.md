# Data Model: SPEC-003 — Detección de Renames y Linaje de Archivos

**Spec**: [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/spec.md)  
**Schema Version**: `3` (`CURRENT_SCHEMA_VERSION = 3`, migración *forward-only* `v2 → v3`)

---

## 1. Esquema SQLite v3 (`003_file_lineage_and_renames`)

### Tabla `files` (actualizada desde `v2`)

```sql
CREATE TABLE files (
    file_id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    current_path TEXT NOT NULL,
    first_seen_commit TEXT NOT NULL,
    last_seen_commit TEXT NOT NULL,
    is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))
);

-- Solo un archivo activo (no eliminado) puede ocupar una ruta dada en un repositorio.
CREATE UNIQUE INDEX idx_files_active_path
    ON files(repo_id, current_path)
    WHERE is_deleted = 0;

CREATE INDEX idx_files_repo_path
    ON files(repo_id, current_path);
```

### Tabla `file_path_history` (nueva en `v3`)

```sql
CREATE TABLE file_path_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    start_commit TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    end_commit TEXT NULL REFERENCES commits(hash) ON DELETE SET NULL
);

CREATE INDEX idx_file_path_history_repo_path
    ON file_path_history(repo_id, path);

CREATE INDEX idx_file_path_history_file_start
    ON file_path_history(file_id, start_commit);
```

### Tabla `commit_files` (actualizada desde `v2`)

```sql
CREATE TABLE commit_files (
    commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE,
    path_at_commit TEXT NOT NULL,
    old_path_at_commit TEXT NULL,
    change_type TEXT NOT NULL CHECK (change_type IN ('add', 'mod', 'del', 'rename')),
    diff_summary TEXT NULL,
    PRIMARY KEY (commit_hash, path_at_commit)
);

CREATE INDEX idx_commit_files_file_id
    ON commit_files(file_id);
```

---

## 2. Transiciones de estado por evento de commit

| `change_type` | Estado en `files` | Estado en `file_path_history` | Estado en `commit_files` |
|---|---|---|---|
| `add` | Inserta nuevo registro con `file_id = derive_lineage_file_id(repo_id, commit_hash, path)`, `current_path = path`, `is_deleted = 0`. | Inserta intervalo `(repo_id, file_id, path, start_commit = commit_hash, end_commit = NULL)`. | `(commit_hash, file_id, path, NULL, 'add', NULL)` |
| `mod` | Actualiza `last_seen_commit = commit_hash` del `file_id` activo en `path`. (Si no existe por edge case de merge, crea registro como `add`.) | Sin cambios (mantiene intervalo abierto). | `(commit_hash, file_id, path, NULL, 'mod', NULL)` |
| `del` | Actualiza `last_seen_commit = commit_hash`, `is_deleted = 1` del `file_id` activo en `path`. | Cierra el intervalo abierto de `(file_id, path)` fijando `end_commit = commit_hash`. | `(commit_hash, file_id, path, NULL, 'del', NULL)` |
| `rename` | Conserva el `file_id` activo de `old_path`. Actualiza `current_path = new_path`, `last_seen_commit = commit_hash`, `is_deleted = 0`. | Cierra el intervalo abierto de `(file_id, old_path)` con `end_commit = commit_hash`. Abre nuevo intervalo `(repo_id, file_id, new_path, start_commit = commit_hash, end_commit = NULL)`. | `(commit_hash, file_id, new_path, old_path, 'rename', NULL)` |

### Manejo de swaps en el mismo commit (`A → B` y `B → A`)

1. Resolver todos los `file_id` activos desde el estado previo al commit en un mapa en memoria (`old_path -> file_id`).
2. Cerrar intervalos anteriores en `file_path_history` y marcar temporalmente `is_deleted = 1` en `files` para los archivos que liberan ruta (`del` y `rename`).
3. Actualizar los archivos `rename` con su nuevo `current_path` e `is_deleted = 0`, abrir sus nuevos intervalos, insertar los `add`, y persistir `commit_files`.

---

## 3. Modelos de dominio en Rust (`crates/gittracer-core/src/model.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Add,
    Mod,
    Del,
    Rename,
}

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
```
