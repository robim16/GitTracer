# Core API Contract (`SPEC-005`)

**Crate**: `gittracer-core` | **Contract Version**: `CORE_API_VERSION` (semver vigente)

Todas las operaciones de `SPEC-005` son **estrictamente de solo lectura**, deterministas, serializables en JSON y **libres de `panic`**.

---

## 1. `explain_query`

```rust
pub fn explain_query(
    repo_path: &Path,
    natural_language: &str,
    filters: Option<&RetrievalFilters>,
) -> Result<RetrievalResult, CoreError>;

pub fn explain_query_with_provider(
    repo_path: &Path,
    natural_language: &str,
    filters: Option<&RetrievalFilters>,
    provider: &dyn EmbeddingProvider,
) -> Result<RetrievalResult, CoreError>;
```

- `explain_query` utiliza el proveedor configurado por entorno (`EmbeddingConfig::from_env()`) con fallback a `DeterministicLocalProvider` offline.
- `explain_query_with_provider` permite inyectar explícitamente un `EmbeddingProvider` (tests unitarios/integración o capas superiores).

### Precondiciones y validaciones

1. `natural_language.trim()` debe ser no vacío y `<= 1024` bytes → `CoreError::InvalidQuery`.
2. `filters.limit` (si existe) debe estar en `1..=50` → `CoreError::InvalidQuery`.
3. `filters.from` y `filters.to` (si existen) deben parsear como ISO-8601 UTC válido y cumplir `from <= to` → `CoreError::InvalidDateRange`.
4. `filters.path` (si existe) se normaliza relativo al repo → `CoreError::InvalidPath`.
5. El repositorio debe ser no-bare y accesible → `RepoNotFound` / `BareRepositoryUnsupported`.
6. La base SQLite local debe existir → `CoreError::NotIndexed`.
7. Si `filters.path` no existe en `files` ni en `file_path_history` → `CoreError::PathNotFound`.
8. Si `vector_index_meta` existe y difiere de `(provider_id, model, dims)` → `CoreError::VectorIndexIncompatible`.

### Comportamiento garantizado

- Nunca modifica el working tree ni `.git`.
- Nunca invoca `git` como subproceso ni llama a LLMs externos.
- Todo `Evidence` corresponde a un commit (y archivo, si aplica) realmente existente en SQLite.
- Aislamiento duro (`AND`): si existen filtros, ningún `Evidence` fuera de esos filtros puede aparecer en `items`.
- Desempate determinista: `score DESC` → `(structural + lineage) DESC` → `commit_time DESC` → `commit_hash ASC`.
- Si `index_state == Stale`, `confidence` se acota a `Medium` como máximo.
- Si `items.is_empty()`, `confidence == Low` y `status` es `NotFound` (`"no encontrado"`) o `IncompleteIndex` (`"índice incompleto"`).

---

## 2. `related_commits`

```rust
pub fn related_commits(
    repo_path: &Path,
    target: &RelatedTarget,
    limit: Option<usize>,
) -> Result<Vec<RelatedCommit>, CoreError>;

pub fn related_commits_with_provider(
    repo_path: &Path,
    target: &RelatedTarget,
    limit: Option<usize>,
    provider: &dyn EmbeddingProvider,
) -> Result<Vec<RelatedCommit>, CoreError>;
```

- `limit`: default `10`, máximo `50` (`InvalidQuery` si `0` o `> 50`).
- `RelatedTarget::Commit { hash }`: valida hash (`InvalidCommitHash`), exige existencia en SQLite (`CommitNotFound`) y excluye el propio commit del resultado.
- `RelatedTarget::Path { path, follow_renames }`: normaliza ruta (`InvalidPath`), exige existencia en `file_path_history`/`files` (`PathNotFound`) y prioriza commits del mismo `file_id` más commits semánticamente/temporalmente cercanos.
- Si existen vectores incompatibles respecto al proveedor solicitado → `CoreError::VectorIndexIncompatible`.
