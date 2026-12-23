# Data Model: SPEC-002 — Indexador de Historial en SQLite

**Feature**: `002-sqlite-history-indexer`  
**Storage**: SQLite local por repositorio en `<app_data_dir>/repos/<repo_id>/index.db` (nunca dentro de `.git`).

---

## 1. Esquema Relacional SQLite (Migraciones Forward-Only)

### Control de Versiones
- `PRAGMA user_version` = `2` (versión vigente al cierre de `SPEC-002`).
- Tabla `schema_migrations`:
  - `version INTEGER PRIMARY KEY`
  - `name TEXT NOT NULL`
  - `applied_at TEXT NOT NULL` (UTC ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`)

### Migración `v1` (`001_initial_core_tables`)

1. **`repositories`**
   - `id TEXT PRIMARY KEY` (`repo_id` determinista de `SPEC-001`)
   - `root_path TEXT NOT NULL` (`canonical_root`)
   - `created_at TEXT NOT NULL` (UTC ISO-8601)
   - `last_indexed_commit TEXT NULL` (SHA-1 hex de 40 caracteres; `NULL` en repo `unborn` o antes de completar el primer job)
   - `index_version INTEGER NOT NULL` (`1` en v1, actualizado a `2` en v2)

2. **`commits`**
   - `repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE`
   - `hash TEXT PRIMARY KEY` (SHA-1 hex de 40 caracteres)
   - `author_name TEXT NOT NULL`
   - `author_email TEXT NOT NULL`
   - `authored_at TEXT NOT NULL` (UTC ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`)
   - `message_subject TEXT NOT NULL` (primera línea del mensaje)
   - `message_body TEXT NOT NULL` (cuerpo restante normalizado, `""` si no hay cuerpo)
   - `parent_hashes_json TEXT NOT NULL` (arreglo JSON ordenado de hashes padre, e.g. `[]`, `["..."]`, `["p1","p2"]`)
   - `is_merge INTEGER NOT NULL CHECK (is_merge IN (0, 1))` (`1` si `parents.len() >= 2`)

3. **`files`** *(en `SPEC-002` sin `file_path_history` ni detección de renames)*
   - `file_id TEXT PRIMARY KEY` (identificador determinista provisional `f-<sha256_16(repo_id + ":" + current_path)>`)
   - `repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE`
   - `current_path TEXT NOT NULL` (ruta normalizada relativa a la raíz con `/`, sin `./` ni `..`)
   - `first_seen_commit TEXT NOT NULL`
   - `last_seen_commit TEXT NOT NULL`
   - Restricción: `UNIQUE (repo_id, current_path)`

4. **`commit_files`**
   - `commit_hash TEXT NOT NULL REFERENCES commits(hash) ON DELETE CASCADE`
   - `file_id TEXT NOT NULL REFERENCES files(file_id) ON DELETE CASCADE`
   - `path_at_commit TEXT NOT NULL` (ruta normalizada con `/`)
   - `change_type TEXT NOT NULL CHECK (change_type IN ('add', 'mod', 'del'))` *(en `SPEC-003` se ampliará a `'rename'`)*
   - `diff_summary TEXT NULL` *(reservado para `SPEC-004`; `NULL` en `SPEC-002`)*
   - Clave primaria / unicidad idempotente: `PRIMARY KEY (commit_hash, path_at_commit)`

### Migración `v2` (`002_index_jobs_and_indexes`)

5. **`index_jobs`**
   - `job_id TEXT PRIMARY KEY`
   - `repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE`
   - `mode TEXT NOT NULL CHECK (mode IN ('full', 'incremental'))`
   - `status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'cancelled'))`
   - `processed_commits INTEGER NOT NULL DEFAULT 0`
   - `total_commits INTEGER NULL`
   - `progress REAL NOT NULL DEFAULT 0.0 CHECK (progress >= 0.0 AND progress <= 1.0)`
   - `error TEXT NULL`
   - `started_at TEXT NOT NULL` (UTC ISO-8601)
   - `finished_at TEXT NULL` (UTC ISO-8601)

6. **Índices y actualización de versión**
   - `CREATE INDEX IF NOT EXISTS idx_commits_repo_authored_at ON commits(repo_id, authored_at);`
   - `CREATE INDEX IF NOT EXISTS idx_files_repo_path ON files(repo_id, current_path);`
   - `CREATE INDEX IF NOT EXISTS idx_commit_files_file_id ON commit_files(file_id);`
   - `CREATE INDEX IF NOT EXISTS idx_index_jobs_repo_started ON index_jobs(repo_id, started_at DESC);`
   - `UPDATE repositories SET index_version = 2;`

---

## 2. Reglas de Idempotencia y Upsert

- `repositories`: `INSERT INTO repositories (...) VALUES (...) ON CONFLICT(id) DO UPDATE SET root_path = excluded.root_path, index_version = excluded.index_version` (conservando `created_at` y actualizando `last_indexed_commit` solo al finalizar exitosamente el job).
- `commits`: `INSERT INTO commits (...) VALUES (...) ON CONFLICT(hash) DO UPDATE SET author_name = excluded.author_name, author_email = excluded.author_email, authored_at = excluded.authored_at, message_subject = excluded.message_subject, message_body = excluded.message_body, parent_hashes_json = excluded.parent_hashes_json, is_merge = excluded.is_merge`.
- `files`: `INSERT INTO files (...) VALUES (...) ON CONFLICT(repo_id, current_path) DO UPDATE SET last_seen_commit = excluded.last_seen_commit` (y preservando `first_seen_commit` más temprano en recorrido topológico directo).
- `commit_files`: `INSERT INTO commit_files (...) VALUES (...) ON CONFLICT(commit_hash, path_at_commit) DO UPDATE SET file_id = excluded.file_id, change_type = excluded.change_type, diff_summary = excluded.diff_summary`.

---

## 3. Entidades de Dominio en Core (`gittracer-core::model`)

### `IndexState` (evolución compatible de `SPEC-001`)
```rust
#[serde(rename_all = "snake_case")]
pub enum IndexState {
    NotIndexed,
    Indexed,
    Behind,
    Stale,
    Indexing,
}
```

### `IndexMode`
```rust
#[serde(rename_all = "snake_case")]
pub enum IndexMode {
    Full,
    Incremental,
}
```

### `IndexJobStatus`
```rust
#[serde(rename_all = "snake_case")]
pub enum IndexJobStatus {
    Running,
    Completed,
    Failed,
    Cancelled,
}
```

### `StaleReason`
```rust
#[serde(rename_all = "snake_case")]
pub enum StaleReason {
    LastCommitMissing,
    HistoryDivergedOrRewritten,
    UnbornHeadMismatch,
}
```

### `IndexJobInfo` & `IndexJobHandle`
- `IndexJobInfo`: `job_id`, `repo_id`, `mode`, `status`, `processed_commits`, `total_commits: Option<u64>`, `progress: f64`, `error: Option<String>`, `started_at_utc`, `finished_at_utc: Option<String>`.
- `IndexJobHandle`: `api_version`, `repo_id`, `job: IndexJobInfo`.

### `IndexStatus`
- `api_version: String`
- `repo_id: String`
- `canonical_root: String`
- `data_dir: String`
- `db_path: String`
- `db_exists: bool`
- `schema_version: Option<u32>`
- `index_state: IndexState`
- `last_indexed_commit: Option<String>`
- `head_commit: Option<HeadCommit>`
- `indexed_commits_count: u64`
- `indexed_files_count: u64`
- `is_stale: bool`
- `stale_reason: Option<StaleReason>`
- `active_job: Option<IndexJobInfo>`
- `last_job: Option<IndexJobInfo>`
- `checked_at_utc: String`

### `RemoveRepoIndexResult`
- `api_version: String`
- `repo_id: String`
- `data_dir: String`
- `removed: bool`
- `removed_at_utc: String`

---

## 4. Diagrama de Transiciones de Estado del Índice

```text
[NotIndexed] ──(reindex Full OK)──────────────────────► [Indexed]
     ▲                                                    │    ▲
     │ (remove_repo_index)                                │    │
     │                                    (HEAD avanza    │    │ (reindex Incremental OK)
     │                                     linealmente)   ▼    │
     │                                                 [Behind]
     │                                                    │
     │                                    (amend/rebase/  │
     │                                     reset/gc)      ▼
     └──────────────────────────────────────────────── [Stale] ──(reindex Full OK)──► [Indexed]
                                                          ▲
   (Cualquier estado con job running) ──► [Indexing] ─────┘ (si falla o diverge)
```
