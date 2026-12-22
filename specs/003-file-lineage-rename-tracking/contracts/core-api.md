# Core API Contract: SPEC-003 (`CORE_API_VERSION = "0.3.0"`)

**Module**: `crates/gittracer-core`

## 1. Nuevas funciones públicas

### `file_history`

```rust
pub fn file_history(
    repo_path: &Path,
    file_path: &str,
    follow_renames: bool,
) -> Result<FileHistoryResult, CoreError>
```

- **Semántica**: Solo lectura. No crea archivos, no modifica SQLite ni `.git`, no ejecuta `VACUUM` ni `ANALYZE`.
- **Validaciones**:
  - Normaliza `file_path` con `normalize_repo_relative_path` (rechaza vacío, rutas absolutas o `..` con `CoreError::InvalidPath`).
  - Verifica repositorio válido no-bare (`RepoNotFound`, `BareRepositoryUnsupported`).
  - Verifica base SQLite existente (`NotIndexed`).
- **Resolución**:
  - `follow_renames == true`: busca en `file_path_history` (y `files`) todos los `file_id` asociados a `requested_path`. Si no existe ninguno, retorna `CoreError::PathNotFound`. Selecciona el `file_id` más reciente (por `authored_at` / orden topológico de su `start_commit` / `last_seen_commit`). Si hubo > 1 `file_id` distintos para la misma ruta, establece `has_multiple_lineages_for_path = true`. Devuelve todas las entradas en `commit_files` de ese `file_id`, ordenadas de más reciente a más antiguo.
  - `follow_renames == false`: busca en `commit_files` únicamente filas donde `path_at_commit == requested_path`. Si no existe ninguna fila, retorna `CoreError::PathNotFound`. Selecciona el `file_id` de la entrada más reciente como referencia en la cabecera y devuelve solo las entradas exactas de esa ruta.
- **Estado `stale`**: Evalúa `evaluate_index_ancestry` en modo solo lectura; nunca falla por `stale`, sino que informa `is_stale: true` y `stale_reason`.

### `commit_summary`

```rust
pub fn commit_summary(
    repo_path: &Path,
    commit_hash: &str,
) -> Result<CommitSummary, CoreError>
```

- **Semántica**: Solo lectura.
- **Validaciones**:
  - Valida formato hexadecimal (`7..=40` chars, ASCII hex) → `CoreError::InvalidCommitHash`.
  - Verifica repositorio y existencia de base SQLite (`NotIndexed`).
  - Resuelve hash completo o prefijo único → si `0` coincidencias, `CoreError::CommitNotFound`; si `> 1`, `CoreError::InvalidCommitHash` (prefijo ambiguo).
- **Retorno**: Metadatos completos del commit, lista ordenada de `files` afectados (por `path_at_commit` ascendente) y campos `is_stale` / `stale_reason`.

## 2. Nuevas variantes de `CoreError`

| Variante | `code()` | Exit Code CLI | Descripción |
|---|---|---|---|
| `PathNotFound { path: String }` | `"PathNotFound"` | `2` | La ruta normalizada no existe en el historial indexado. |
| `CommitNotFound { hash: String }` | `"CommitNotFound"` | `2` | El hash de commit no existe en el índice local. |
| `InvalidCommitHash { hash: String, reason: String }` | `"InvalidCommitHash"` | `1` | Hash vacío, no hexadecimal, longitud fuera de `7..=40` o prefijo ambiguo. |

Todas las variantes cumplen `ErrorEnvelope` con mensajes en español y códigos en inglés.

## 3. Constante de umbral

```rust
/// Default similarity percentage passed to `git2::DiffFindOptions::rename_threshold`.
pub const DEFAULT_RENAME_THRESHOLD: u16 = 50;
```
