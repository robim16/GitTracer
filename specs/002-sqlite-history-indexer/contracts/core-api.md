# Contract: Core API (`gittracer-core`) — SPEC-002

**Version**: `CORE_API_VERSION = "0.2.0"` (SemVer)  
**Crate**: `crates/gittracer-core`  
**Layer Rule**: Consumido por `gittracer-cli` (y futuras capas UI/MCP). No depende de CLI, UI, MCP, HTTP ni LLM.

---

## 1. Versionado y Retrocompatibilidad

- `CORE_API_VERSION` pasa de `"0.1.0"` a `"0.2.0"` (cambio `MINOR` aditivo).
- `open_repo(path)` y `repo_status(path)` mantienen sus firmas y todos los campos previos; `RepoStatus.index_state` ahora reporta el estado real del índice (`"not_indexed"`, `"indexed"`, `"behind"`, `"stale"`, `"indexing"`).
- `FeatureFlags` permanece con todas las banderas post-MVP en `false`.

---

## 2. Operaciones Públicas Nuevas (Etapa 1 — Parte 1)

### `reindex(path: &Path, mode: IndexMode) -> Result<IndexJobHandle, CoreError>`
- **Propósito**: Valida el repositorio, inicializa el espacio aislado y la base SQLite si es `Full` (o abre/migra si ya existe), registra un nuevo trabajo en `index_jobs` y lanza el recorrido `git2` en segundo plano sin bloquear al hilo llamador.
- **Precondiciones**:
  - `path` apunta a un repositorio Git local válido no-bare.
  - No existe un job activo (`status = "running"`) para el mismo `repo_id` (en caso contrario retorna `CoreError::IndexJobInProgress`).
  - Si `mode == IndexMode::Incremental`:
    - Debe existir `index.db` válido (si no existe, retorna `CoreError::NotIndexed`).
    - El índice no debe estar en estado `Stale` (si está `stale`, retorna `CoreError::StaleIndexRequiresFull`).
- **Postcondiciones**:
  - Retorna `IndexJobHandle` inmediatamente (`< 50 ms` objetivo) con `job.status == Running` (o estado terminal rápido si el trabajo completó de inmediato).
  - Nunca modifica `.git` ni el working tree.
  - Si falla a mitad de ejecución, `last_indexed_commit` no avanza y `index_jobs` registra `status = "failed"` con mensaje en español.

### `index_status(path: &Path) -> Result<IndexStatus, CoreError>`
- **Propósito**: Inspecciona en modo estrictamente de **solo lectura** el estado real del índice SQLite frente al `HEAD` actual en `git2`.
- **Precondiciones**:
  - `path` apunta a un repositorio Git local válido no-bare.
- **Postcondiciones**:
  - Si `<data_dir>/index.db` no existe: retorna `IndexStatus` con `db_exists: false`, `index_state: NotIndexed`, `is_stale: false`, `indexed_commits_count: 0`, sin crear carpetas ni archivos.
  - Si `index.db` existe pero está corrupto: retorna `CoreError::IndexCorrupted` sin sobrescribir el archivo.
  - Si `index.db` tiene `schema_version > CURRENT_SCHEMA_VERSION`: retorna `CoreError::UnsupportedSchemaVersion` sin modificar el archivo.
  - Nunca ejecuta `VACUUM` ni `ANALYZE`.

### `get_index_job(path: &Path, job_id: &str) -> Result<IndexJobInfo, CoreError>`
- **Propósito**: Consulta el progreso actual y estado de un trabajo registrado en `index_jobs` en modo solo lectura.
- **Errores**: `NotIndexed` si no existe `index.db`; `InvalidPath` / `IoError` / `GitError` o error tipado si el `job_id` no existe (`IndexJobNotFound` o `InvalidPath` — definimos `CoreError::IndexJobNotFound { job_id }` para precisión de contrato).

### `wait_for_index_job(path: &Path, job_id: &str, timeout: Option<Duration>) -> Result<IndexJobInfo, CoreError>`
- **Propósito**: Utilidad pública del Core para consumidores síncronos (como `gittracer-cli` sin `--no-wait` y tests de integración) que espera hasta que el `job_id` alcance un estado terminal (`completed`, `failed`, `cancelled`).

### `remove_repo_index(path: &Path) -> Result<RemoveRepoIndexResult, CoreError>`
- **Propósito**: Limpia por completo los artefactos locales de gitTracer para el repositorio (`<app_data_dir>/repos/<repo_id>/`, incluyendo `index.db`, `-wal`, `-shm` y `repo-meta.json`).
- **Precondiciones**:
  - No existe un job `running` vivo para ese `repo_id` (si existe, retorna `CoreError::IndexJobInProgress`).
- **Postcondiciones**:
  - Operación idempotente: si la carpeta no existía, retorna `removed: false` sin error; si existía, la elimina por completo y retorna `removed: true`.
  - Nunca modifica ni elimina archivos dentro de `.git` ni del working tree.

---

## 3. Errores Tipados (`CoreError` Ampliado)

Se mantienen todas las variantes de `SPEC-001` (`InvalidPath`, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied`, `IoError`, `GitError`) y se añaden:

- `NotIndexed { path: String }` — El repositorio aún no cuenta con índice SQLite local (`code = "NotIndexed"`).
- `StaleIndexRequiresFull { repo_id: String, reason: String }` — El índice está `stale` por reescritura u objetos faltantes; requiere reindexación completa (`code = "StaleIndexRequiresFull"`).
- `IndexJobInProgress { repo_id: String, job_id: String }` — Ya existe un trabajo de indexación en ejecución (`code = "IndexJobInProgress"`).
- `IndexJobNotFound { repo_id: String, job_id: String }` — No se encontró el trabajo solicitado en `index_jobs` (`code = "IndexJobNotFound"`).
- `IndexCorrupted { db_path: String, reason: String }` — La base SQLite está dañada o inconsistente (`code = "IndexCorrupted"`).
- `UnsupportedSchemaVersion { db_path: String, found_version: u32, max_supported_version: u32 }` — Versión futura de esquema no soportada (`code = "UnsupportedSchemaVersion"`).

Todas las variantes implementan `Serialize`/`Deserialize`, `to_envelope()` con `CORE_API_VERSION`, mensajes claros en **español** y garantía estricta de cero `panic`.
