# Core API Contract — `SPEC-007` (`gittracer-core`)

Todas las funciones se exponen en la raíz de `gittracer-core`, son serializables en JSON con `serde`, incluyen `CORE_API_VERSION`, normalizan rutas con `/`, expresan fechas en UTC y nunca emiten `panic` en los límites públicos.

---

## 1. `list_modules(path: &Path) -> Result<Vec<ModuleSummary>, CoreError>`

- **Precondiciones**: Repositorio Git no-bare válido e indexado en SQLite local.
- **Salida**: Vector ordenado por `is_root ASC`, `name ASC`.
  - Incluye módulos explícitos definidos en `modules.json` incluso si tienen `commit_count = 0` y `file_count = 0`.
  - Incluye el módulo `root` si existe al menos un archivo en raíz en el historial indexado o en la config explícita.
- **Errores**:
  - `InvalidPath`, `RepoNotFound`, `BareRepositoryUnsupported`
  - `NotIndexed` (si la DB no existe o carece de commits/config indexada)
  - `InvalidModuleConfig` (si `modules.json` existe y es inválido)
  - `IndexCorrupted`, `UnsupportedSchemaVersion`, `IoError`, `GitError`

## 2. `module_evolution(path: &Path, module: &str, from: Option<&str>, to: Option<&str>) -> Result<ModuleEvolution, CoreError>`

- **Precondiciones**: `module` no vacío; `from`/`to` (si se proveen) en formato ISO-8601 (`YYYY-MM-DD` o RFC 3339 con timezone explícita) y con `from <= to`.
- **Salida**: `ModuleEvolution` con:
  - `module`: `ModuleSummary` (conteos globales del módulo o del rango según los campos documentados).
  - `from_utc`, `to_utc`: bounds normalizados a UTC RFC 3339.
  - `commit_count`, `cross_module_commit_count`, `unique_file_count`, `unique_author_count`.
  - `commits`: ordenados por `authored_at_utc DESC`, `hash DESC`. Cada entrada incluye `cross_module: bool` y `touched_modules: Vec<String>` ordenados alfabéticamente.
  - `clusters`: clusters del módulo que tengan al menos un miembro en el rango consultado.
- **Rango vacío válido**: retorna `Ok(ModuleEvolution { commit_count: 0, commits: [], clusters: [], .. })`.
- **Errores**:
  - `NotIndexed`
  - `ModuleNotFound { module }`
  - `InvalidDateRange { from, to, reason }`
  - `InvalidModuleConfig`
  - `IndexCorrupted`, `UnsupportedSchemaVersion`, `IoError`, `GitError`

## 3. `ownership_stats(path: &Path, target: OwnershipTarget, from: Option<&str>, to: Option<&str>) -> Result<OwnershipSummary, CoreError>`

- **`OwnershipTarget`**:
  - `OwnershipTarget::Module(String)` — evalúa todos los commits y toques de archivo del módulo.
  - `OwnershipTarget::Path(String)` — normaliza la ruta y resuelve su `file_id` (siguiendo renames vía `file_path_history`).
- **Fórmula**:
  - Agrupación por `author_email.trim().to_ascii_lowercase()`.
  - `commit_share_pct = unique_commits / total_commits * 100.0` (0.0 si `total_commits == 0`).
  - `file_touch_share_pct = files_touched / total_file_touches * 100.0` (0.0 si `total_file_touches == 0`).
  - `ownership_score = 0.5 * commit_share_pct + 0.5 * file_touch_share_pct`.
- **Orden de `authors`**: `ownership_score DESC`, `unique_commits DESC`, `author_email ASC`.
- **Rango o módulo vacío**: retorna `Ok(OwnershipSummary { total_commits: 0, total_file_touches: 0, authors: [], .. })`.
- **Errores**:
  - `NotIndexed`
  - `ModuleNotFound { module }` (cuando `target` es `Module`)
  - `PathNotFound { path }` (cuando `target` es `Path`)
  - `InvalidDateRange { from, to, reason }`
  - `InvalidModuleConfig`
  - `IndexCorrupted`, `UnsupportedSchemaVersion`, `IoError`, `GitError`

## 4. Nuevas variantes de `CoreError`

```rust
/// The requested module name was not found in the local repository index.
#[error("No se encontró el módulo '{module}' en el índice local. Ejecuta 'gittracer module --list' para ver los disponibles.")]
ModuleNotFound { module: String },

/// The explicit module configuration file is malformed or violates naming/prefix rules.
#[error("Configuración de módulos inválida en '{path}': {reason}")]
InvalidModuleConfig { path: String, reason: String },
```

## 5. Integración con `reindex`

- En `IndexMode::Full`: carga configuración de módulos (o defaults ADR-03), calcula `rules_fingerprint`, reemplaza atómicamente `module_index_meta`, `modules`, `commit_modules`, `clusters` y `cluster_members`.
- En `IndexMode::Incremental`: compara `rules_fingerprint` actual con `module_index_meta`. Si difiere (o si la DB fue migrada desde v5 sin `module_index_meta`), retorna `CoreError::StaleIndexRequiresFull`. Si coincide, inserta de forma idempotente los `commit_modules` de los commits nuevos y recomputa clusters solo para los módulos afectados.
