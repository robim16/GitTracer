# Data Model: SPEC-004 — Store Vectorial Local y Pipeline de Embeddings

**Schema Version**: `v4` (`CURRENT_SCHEMA_VERSION = 4`, migración *forward-only* desde `v3`)  
**Storage**: `<app_data_dir>/repos/<repo_id>/index.db` (SQLite local-first por repositorio, nunca dentro de `.git`)

---

## 1. Nuevas Tablas (Migración `004_embeddings_and_vector_cache`)

### `vector_index_meta`

Registra el espacio vectorial activo de cada repositorio para impedir la mezcla silenciosa de vectores incompatibles.

```sql
CREATE TABLE IF NOT EXISTS vector_index_meta (
    repo_id TEXT PRIMARY KEY REFERENCES repositories(id) ON DELETE CASCADE,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    updated_at TEXT NOT NULL
);
```

- **Regla**: Si existe fila para `repo_id` y la configuración actual difiere en `(provider_id, model, dims)`, toda escritura o búsqueda vectorial retorna `CoreError::VectorIndexIncompatible` hasta ejecutar una reconstrucción vectorial explícita.

### `embeddings`

Almacena los metadatos y el vector normalizado `f32` (little-endian `BLOB`) por objeto indexado.

```sql
CREATE TABLE IF NOT EXISTS embeddings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    object_type TEXT NOT NULL CHECK (object_type IN ('commit_message', 'diff_summary', 'module_blob')),
    object_key TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector_blob BLOB NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (repo_id, object_type, object_key, provider_id, model)
);

CREATE INDEX IF NOT EXISTS idx_embeddings_repo_type
    ON embeddings(repo_id, object_type);

CREATE INDEX IF NOT EXISTS idx_embeddings_content_hash
    ON embeddings(content_hash, provider_id, model, dims);
```

- **Convención de `object_key`**:
  - `object_type = 'commit_message'` → `<commit_hash>`
  - `object_type = 'diff_summary'` → `<commit_hash>:<normalized_path_at_commit>`
  - `object_type = 'module_blob'` → reservado para `SPEC-007` (`<module_id>`).
- **Validación de `vector_blob`**: `vector_blob.len() == dims * 4` (`f32` little-endian), todos los componentes finitos (`!is_nan() && !is_infinite()`).

### `embedding_cache`

Caché local por contenido normalizado y espacio vectorial, evitando recomputar embeddings idénticos.

```sql
CREATE TABLE IF NOT EXISTS embedding_cache (
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    content_hash TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    dims INTEGER NOT NULL CHECK (dims > 0),
    vector_blob BLOB NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (repo_id, content_hash, provider_id, model, dims)
);
```

- **Invalidación**:
  - Cambia el texto normalizado → cambia `content_hash` (`SHA-256` hexadecimal en minúsculas).
  - Cambia `provider_id`, `model` o `dims` → clave distinta; nunca se reutiliza un vector incompatible.
  - Al remover el repositorio (`remove_repo_index`), `ON DELETE CASCADE` y la eliminación del directorio del repositorio borran completamente `vector_index_meta`, `embeddings` y `embedding_cache`.

---

## 2. Tablas Existentes Reutilizadas

- `commit_files`: la columna `diff_summary TEXT NULL` (creada en `v1` y preservada en `v3`) ahora se puebla durante la extracción `git2` con el resumen truncado determinista.
- `repositories`: `index_version` se actualiza a `4`.
- `index_jobs`: sigue registrando el ciclo de vida de cada job (`running`, `completed`, `failed`, `cancelled`) sin alterar su esquema.

---

## 3. Entidades de Dominio en Rust (`gittracer-core::model`)

- `EmbeddingObjectType`: `CommitMessage | DiffSummary | ModuleBlob` (`serde` `snake_case`).
- `VectorIndexMeta`: `{ repo_id, provider_id, model, dims, updated_at }`.
- `VectorRecord`: `{ object_type, object_key, content_hash, vector: Vec<f32> }`.
- `VectorSearchHit`: `{ object_type, object_key, score: f32 }`.
- `EmbeddingStats`: `{ embedded_count, cached_count, pending_count, skipped_empty_count, provider_id, model, dims }`.
- `DiffSummaryLimits`: `{ max_bytes_per_file: usize, max_lines_per_file: usize, max_bytes_per_commit: usize }`.

---

## 4. Transiciones de Estado del Índice Vectorial

1. **Sin vectores** (`vector_index_meta` ausente) → primera indexación fija `(provider_id, model, dims)` en `vector_index_meta`.
2. **Compatible** (mismo `provider_id`, `model`, `dims`) → incremental/full reutiliza `embedding_cache` y actualiza solo pendientes o `content_hash` distintos.
3. **Parcial / Pendiente** (fallo de proveedor/cuota/offline en lote `k`) → lotes `0..k-1` quedan persistidos, fase relacional queda confirmada, próximo `reindex` procesa solo objetos sin embedding vigente.
4. **Incompatible** (difiere `provider_id`, `model` o `dims`) → retorna `VectorIndexIncompatible` sin mezclar vectores; solo una reconstrucción vectorial explícita limpia `embeddings` / `embedding_cache` y actualiza `vector_index_meta`.
