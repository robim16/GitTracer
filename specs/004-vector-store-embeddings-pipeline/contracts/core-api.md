# Core API Contract: SPEC-004 (`CORE_API_VERSION = "0.4.0"`)

## 1. Nuevas Constantes Públicas

```rust
pub const MAX_DIFF_SUMMARY_BYTES_PER_FILE: usize = 4_096;
pub const MAX_DIFF_SUMMARY_LINES_PER_FILE: usize = 100;
pub const MAX_DIFF_SUMMARY_BYTES_PER_COMMIT: usize = 16_384;
pub const DEFAULT_EMBEDDING_DIMS: usize = 64;
pub const EMBEDDING_BATCH_SIZE: usize = 32;
```

## 2. Traits Públicos (`gittracer-core::vector`)

```rust
pub trait EmbeddingProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    fn model(&self) -> &str;
    fn dims(&self) -> usize;
    fn embed_batch(&self, inputs: &[&str]) -> Result<Vec<Vec<f32>>, CoreError>;
}

pub trait VectorStore {
    fn init(&mut self) -> Result<(), CoreError>;
    fn get_meta(&self, repo_id: &str) -> Result<Option<VectorIndexMeta>, CoreError>;
    fn set_meta(&mut self, meta: &VectorIndexMeta) -> Result<(), CoreError>;
    fn check_compatible(
        &self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
    ) -> Result<(), CoreError>;
    fn upsert_batch(
        &mut self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
        records: &[VectorRecord],
        created_at_utc: &str,
    ) -> Result<(), CoreError>;
    fn search(
        &self,
        repo_id: &str,
        query_vector: &[f32],
        top_k: usize,
        object_type_filter: Option<EmbeddingObjectType>,
    ) -> Result<Vec<VectorSearchHit>, CoreError>;
    fn delete_repo_vectors(&mut self, repo_id: &str) -> Result<(), CoreError>;
    fn count_embeddings(&self, repo_id: &str) -> Result<u64, CoreError>;
}
```

## 3. Operaciones de Indexación Vectorial

- `index_embeddings(repo_path: &Path, provider: &dyn EmbeddingProvider, rebuild: bool) -> Result<EmbeddingStats, CoreError>`
  - Ejecuta la vectorización idempotente de `commit_message` y `diff_summary` presentes en SQLite.
  - Cuando `rebuild == true`, limpia `embeddings` y `embedding_cache` del repositorio y reescribe `vector_index_meta` con el nuevo espacio vectorial antes de vectorizar.
  - Cuando `rebuild == false`, valida compatibilidad contra `vector_index_meta` (retornando `VectorIndexIncompatible` si no coincide) y reutiliza caché/vectores existentes.
- `embedding_status(repo_path: &Path) -> Result<VectorIndexStatus, CoreError>` (solo lectura; no crea DB ni muta disco).
- Integración en `reindex`:
  - `reindex` sigue siendo no bloqueante y conserva compatibilidad de firma con `SPEC-002`/`SPEC-003`.
  - Durante el job de indexación, siempre puebla `commit_files.diff_summary` truncado.
  - Luego ejecuta la fase vectorial usando el proveedor resuelto desde configuración de entorno (si está configurado). Si no hay proveedor externo configurado o falla transitoriamente, la fase relacional termina en `Completed` sin perder commits ni linaje.

## 4. Nuevos Errores Tipados (`CoreError`)

Todos serializan en `ErrorEnvelope` con `api_version = "0.4.0"`, código en inglés y mensaje en español sin secretos:

- `EmbeddingProviderNotConfigured { provider: String, missing_vars: Vec<String> }`
- `EmbeddingDimensionMismatch { expected_dims: usize, actual_dims: usize }`
- `EmbeddingProviderError { provider: String, message: String, retryable: bool }`
- `VectorStoreError { operation: String, message: String }`
- `VectorIndexIncompatible { repo_id: String, stored_provider: String, stored_model: String, stored_dims: usize, requested_provider: String, requested_model: String, requested_dims: usize }`

## 5. Variables de Entorno Reconocidas

| Variable | Uso | Default |
|---|---|---|
| `GITTRACER_EMBEDDING_PROVIDER` | Identificador del proveedor (`deterministic-local`, `none`, etc.) | `deterministic-local` (tests) / sin proveedor externo obligatorio |
| `GITTRACER_EMBEDDING_MODEL` | Identificador del modelo | `hash-sha256-v1` (para `deterministic-local`) |
| `GITTRACER_EMBEDDING_DIMS` | Dimensionalidad esperada (`usize > 0`) | `64` (para `deterministic-local`) |

- Prohibido persistir API keys en SQLite o imprimirlas en mensajes de error/logs.
