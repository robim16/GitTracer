# Data Model: SPEC-001 — Cimientos del Monorepo, Core API Base y CLI Inicial

**Feature**: [spec.md](../spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-13  
**Scope**: Etapa 0 — Entidades de dominio en memoria, descriptor mínimo de workspace local (`repo-meta.json`) y estructuras tipadas de error. *(Sin base de datos SQLite ni store vectorial en esta etapa).*

---

## 1. Diagrama de Entidades (Etapa 0)

```text
RepoHandle
├── api_version: String              ("0.1.0")
├── repo_id: String                  ("<slug>-<sha256_12>")
├── name: String                     (nombre del directorio raíz)
├── canonical_root: String           (ruta absoluta canónica en host)
├── git_dir: String                  (ruta absoluta canónica de .git o worktree gitdir)
├── is_worktree: bool                (true si linked worktree)
├── data_dir: String                 (ruta aislada <app_data_dir>/repos/<repo_id>)
├── opened_at_utc: String            (ISO-8601 UTC "YYYY-MM-DDTHH:MM:SSZ")
└── feature_flags: FeatureFlags

RepoStatus
├── api_version: String              ("0.1.0")
├── repo_id: String                  ("<slug>-<sha256_12>")
├── name: String
├── canonical_root: String
├── git_dir: String
├── is_worktree: bool
├── data_dir: String
├── workspace_initialized: bool      (true si existe <data_dir>/repo-meta.json válido)
├── index_state: IndexState          ("not_indexed" en Etapa 0)
├── head_branch: Option<String>      (nombre de rama activa o inicial si unborn)
├── is_unborn: bool                  (true si 0 commits)
├── is_detached: bool                (true si HEAD apunta directo a commit)
├── head_commit: Option<HeadCommit>  (null si is_unborn = true)
├── worktree: WorktreeSummary
├── feature_flags: FeatureFlags
└── checked_at_utc: String           (ISO-8601 UTC "YYYY-MM-DDTHH:MM:SSZ")

HeadCommit
├── hash: String                     (SHA hex completo de 40 caracteres)
├── short_hash: String               (prefijo de 7 caracteres)
└── commit_time_utc: String          (ISO-8601 UTC "YYYY-MM-DDTHH:MM:SSZ")

WorktreeSummary
├── is_clean: bool                   (true si staged=0 && modified=0 && untracked=0)
├── staged: usize
├── modified: usize
├── untracked: usize
└── entries: Vec<WorktreeEntry>      (ordenado lexicográficamente por path)

WorktreeEntry
├── path: String                     (ruta relativa normalizada con '/')
└── status: WorktreeEntryKind        ("staged" | "modified" | "untracked" | "conflicted")

FeatureFlags
├── multimedia: bool                 (false por defecto)
├── ci_diagnostics: bool             (false por defecto)
└── operator_mode: bool              (false por defecto)

LocalRepoWorkspace (persistido fuera de .git en <data_dir>/repo-meta.json)
├── schema_version: u32              (1)
├── core_api_version: String         ("0.1.0")
├── repo_id: String                  ("<slug>-<sha256_12>")
├── name: String
├── canonical_root: String
├── git_dir: String
├── is_worktree: bool
├── created_at_utc: String           (preservado al re-abrir)
└── last_opened_at_utc: String       (actualizado en cada open_repo)
```

---

## 2. Reglas de Validación e Invariantes por Campo

| Entidad / Campo | Regla / Restricción | Comportamiento si falla / Caso borde |
|---|---|---|
| `api_version` | SemVer estricto igual a `CORE_API_VERSION` (`"0.1.0"`) | Cambio breaking obliga incremento `MAJOR`. |
| `repo_id` | `<slug>-<sha256_12>` donde `<slug>` se sanitiza a `[a-z0-9-]` (fallback `"repo"` si queda vacío, máx. 40 chars) y `<sha256_12>` son los primeros 12 hex minúscula del SHA-256 de la ruta canónica UTF-8 normalizada | Determinista entre raíz, subdirectorios anidados y symlinks apuntando al mismo directorio físico. |
| `canonical_root` | Ruta absoluta del directorio de trabajo raíz resuelta por canonicalización del SO (sin prefijo verbatim Windows `\\?\` para unidades locales estándar) | Si la ruta de entrada no existe, está vacía o apunta a archivo regular → `CoreError::InvalidPath` (exit `1`). Si `repo.is_bare()` → `CoreError::BareRepositoryUnsupported` (exit `2`). |
| `git_dir` | Ruta absoluta canónica de `.git` (o `commondir`/worktree gitdir cuando `is_worktree = true`) | Nunca se escriben archivos de gitTracer dentro de esta ruta. |
| `data_dir` | `<app_data_dir>/repos/<repo_id>`, donde `app_data_dir` resuelve `GITTRACER_DATA_DIR` (si no vacío) o directorio estándar de datos locales del SO + `/gittracer` | En `open_repo`, se crea de forma atómica; fallo de permisos → `CoreError::PermissionDenied` (exit `10`). En `repo_status`, nunca se crea en disco. |
| `WorktreeEntry.path` | Ruta relativa a `canonical_root`, siempre con separadores POSIX `/`, sin `./` inicial ni `..` | En rutas con caracteres no UTF-8, se convierte con pérdida controlada o retorna `CoreError::GitError` sin `panic`. Colección ordenada ascendentemente por `(path, status)`. |
| `*_utc` timestamps | Formato estricto `YYYY-MM-DDTHH:MM:SSZ` | Incluye soporte para timestamps epoch negativos en commits históricos (`git2::Time`). |
| `index_state` | Enum `IndexState`: en Etapa 0 siempre serializa `"not_indexed"` | Reservado para expandir a `"indexing" \| "indexed" \| "stale"` en `SPEC-002`. |
| `feature_flags` | Todas en `false` por defecto (`multimedia: false`, `ci_diagnostics: false`, `operator_mode: false`) | Inmutable como `false` en Etapa 0 para evitar adelantar capacidades post-MVP. |
| `LocalRepoWorkspace` (`repo-meta.json`) | Archivo JSON UTF-8 escrito vía archivo temporal en el mismo directorio + rename atómico dentro de `data_dir` | Si `open_repo` falla al crear el directorio o escribir metadata, limpia directorio recién creado si quedó vacío para no dejar huérfanos. Si `repo-meta.json` ya existe, conserva `created_at_utc` y actualiza `last_opened_at_utc`. |

---

## 3. Modelo de Errores Tipados (`CoreError`)

Todos los errores del núcleo implementan `std::error::Error`, `Display` y serialización JSON estable (`ErrorEnvelope`), prohibiendo cualquier `panic!` en límites públicos o IPC:

```text
CoreError
├── InvalidPath { path: String, reason: String }
├── RepoNotFound { path: String }
├── BareRepositoryUnsupported { path: String }
├── PermissionDenied { path: String, operation: String }
├── IoError { operation: String, message: String }
└── GitError { code: i32, klass: i32, message: String }
```

### Envoltura JSON de Error (`ErrorEnvelope`)

```json
{
  "api_version": "0.1.0",
  "error": {
    "code": "RepoNotFound",
    "message": "No se encontró un repositorio Git válido en 'C:/tmp/no-repo'.",
    "details": {
      "path": "C:/tmp/no-repo"
    }
  }
}
```

- **`error.code`**: identificador estable en inglés (`InvalidPath`, `CliUsageError`, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied`, `IoError`, `GitError`).
- **`error.message`**: mensaje claro localizado en **español** para consumo directo por CLI/UI sin exponer secretos.
- **`error.details`**: metadatos opcionales estructurados (ruta evaluada o código numérico `git2`), omitiendo valores nulos/sensibles.

---

## 4. Transiciones de Estado en Etapa 0

### Ciclo de Vida del Workspace Local (`LocalRepoWorkspace`)

```text
[No Inicializado] ──(open_repo / gittracer open)──► [Workspace Inicializado]
       │                                                       │
       │ (repo_status / gittracer status)                      │ (open_repo repetido - idempotente)
       ▼                                                       ▼
[Lectura sin efectos:                              [Actualiza last_opened_at_utc;
 workspace_initialized = false,                     conserva created_at_utc;
 index_state = "not_indexed"]                       index_state = "not_indexed"]
```

- **Nota de evolución (`SPEC-002`)**: En Etapa 1, el mismo `data_dir` (`<app_data_dir>/repos/<repo_id>/`) alojará el archivo SQLite (`index.sqlite`) sin requerir reubicación ni cambios en `repo_id`.
