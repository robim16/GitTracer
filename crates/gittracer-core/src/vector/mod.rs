pub mod config;
pub mod deterministic;
pub mod sqlite_store;
pub mod validation;

use std::path::Path;

use rusqlite::Connection;

use crate::data_dir::resolve_index_db_path;
use crate::db::{open_read_only_if_exists, open_read_write_and_migrate, vector_repo};
use crate::error::CoreError;
use crate::model::{
    EmbeddingObjectType, EmbeddingStats, VectorIndexMeta, VectorIndexStatus, VectorRecord,
    VectorSearchHit,
};
use crate::normalize::host_path_to_string;
use crate::repo::discover_non_bare_repo;
use crate::time_utc::now_utc_iso8601;
use crate::version::CORE_API_VERSION;

pub use self::config::{
    EmbeddingConfig, ENV_EMBEDDING_DIMS, ENV_EMBEDDING_MODEL, ENV_EMBEDDING_PROVIDER,
};
pub use self::deterministic::{
    DeterministicLocalProvider, DEFAULT_DETERMINISTIC_MODEL, DEFAULT_EMBEDDING_DIMS,
    DETERMINISTIC_PROVIDER_ID,
};
pub use self::sqlite_store::SqliteVectorStore;
pub use self::validation::{
    compute_content_hash, cosine_similarity, decode_f32_le, encode_f32_le,
    normalize_embedding_text, validate_and_normalize_vector, validate_query_vector,
};

/// Default batch size sent per [`EmbeddingProvider::embed_batch`] invocation.
pub const EMBEDDING_BATCH_SIZE: usize = 32;

/// Vendor-agnostic contract for generating normalized embedding vectors from minimal text fragments.
pub trait EmbeddingProvider: Send + Sync {
    /// Stable provider identifier (e.g. `"deterministic-local"`).
    fn provider_id(&self) -> &str;

    /// Model identifier within the provider.
    fn model(&self) -> &str;

    /// Fixed vector dimensionality produced by this provider.
    fn dims(&self) -> usize;

    /// Embeds a batch of minimal text fragments, returning one vector per input in matching order.
    fn embed_batch(&self, inputs: &[&str]) -> Result<Vec<Vec<f32>>, CoreError>;
}

/// Abstract local vector storage contract encapsulating backend implementation (`sqlite-vec` / SQLite).
pub trait VectorStore {
    /// Verifies that the underlying vector storage structures are initialized.
    fn init(&mut self) -> Result<(), CoreError>;

    /// Reads the active vector space metadata for `repo_id`.
    fn get_meta(&self, repo_id: &str) -> Result<Option<VectorIndexMeta>, CoreError>;

    /// Writes or updates the active vector space metadata for `repo_id`.
    fn set_meta(&mut self, meta: &VectorIndexMeta) -> Result<(), CoreError>;

    /// Verifies compatibility against persisted vector metadata, returning `VectorIndexIncompatible` on mismatch.
    fn check_compatible(
        &self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
    ) -> Result<(), CoreError>;

    /// Idempotently upserts a batch of validated vectors into storage and local content cache.
    fn upsert_batch(
        &mut self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
        records: &[VectorRecord],
        created_at_utc: &str,
    ) -> Result<(), CoreError>;

    /// Searches top-`k` nearest neighbors ordered deterministically by descending cosine similarity.
    fn search(
        &self,
        repo_id: &str,
        query_vector: &[f32],
        top_k: usize,
        object_type_filter: Option<EmbeddingObjectType>,
    ) -> Result<Vec<VectorSearchHit>, CoreError>;

    /// Deletes all vector metadata, embeddings, and cache entries associated with `repo_id`.
    fn delete_repo_vectors(&mut self, repo_id: &str) -> Result<(), CoreError>;

    /// Returns the total count of persisted embeddings for `repo_id`.
    fn count_embeddings(&self, repo_id: &str) -> Result<u64, CoreError>;
}

/// Runs idempotent batched vector indexing for an already-indexed repository.
///
/// When `rebuild` is `true`, clears existing vectors and cache for the repository and updates
/// `vector_index_meta` to the provider's space before embedding. When `rebuild` is `false`,
/// rejects mismatched `(provider_id, model, dims)` with [`CoreError::VectorIndexIncompatible`].
pub fn index_embeddings(
    repo_path: &Path,
    provider: &dyn EmbeddingProvider,
    rebuild: bool,
) -> Result<EmbeddingStats, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    if !db_path.exists() {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    }

    let (mut conn, _) = open_read_write_and_migrate(&db_path, false)?;
    run_embedding_pipeline(&mut conn, &discovered.repo_id, provider, rebuild)
}

/// Runs the batched embedding pipeline directly against an open read/write SQLite connection.
pub(crate) fn run_embedding_pipeline(
    conn: &mut Connection,
    repo_id: &str,
    provider: &dyn EmbeddingProvider,
    rebuild: bool,
) -> Result<EmbeddingStats, CoreError> {
    let provider_id = provider.provider_id();
    let model = provider.model();
    let dims = provider.dims();

    if dims == 0 {
        return Err(CoreError::EmbeddingDimensionMismatch {
            expected_dims: 1,
            actual_dims: 0,
        });
    }

    let mut store = SqliteVectorStore::new(conn);
    store.init()?;

    if rebuild {
        store.delete_repo_vectors(repo_id)?;
    } else {
        store.check_compatible(repo_id, provider_id, model, dims)?;
    }

    let meta = VectorIndexMeta {
        repo_id: repo_id.to_owned(),
        provider_id: provider_id.to_owned(),
        model: model.to_owned(),
        dims,
        updated_at: now_utc_iso8601(),
    };
    store.set_meta(&meta)?;

    let (candidates, skipped_empty_count) =
        vector_repo::collect_indexable_text_objects(store.connection(), repo_id)?;

    let mut cached_count: u64 = 0;
    let mut embedded_count: u64 = 0;
    let mut to_embed: Vec<(EmbeddingObjectType, String, String, String)> = Vec::new();
    let mut cache_hits: Vec<VectorRecord> = Vec::new();

    for item in candidates {
        let normalized = normalize_embedding_text(&item.text);
        if normalized.is_empty() {
            continue;
        }
        let content_hash = compute_content_hash(&normalized);

        if !rebuild {
            if let Some(existing_hash) = store.lookup_existing_hash(
                repo_id,
                item.object_type,
                &item.object_key,
                provider_id,
                model,
            )? {
                if existing_hash == content_hash {
                    cached_count += 1;
                    continue;
                }
            }
        }

        if let Some(cached_vec) =
            store.lookup_cache(repo_id, &content_hash, provider_id, model, dims)?
        {
            cache_hits.push(VectorRecord {
                object_type: item.object_type,
                object_key: item.object_key,
                content_hash,
                vector: cached_vec,
            });
            cached_count += 1;
        } else {
            to_embed.push((item.object_type, item.object_key, content_hash, normalized));
        }
    }

    if !cache_hits.is_empty() {
        let now_utc = now_utc_iso8601();
        for chunk in cache_hits.chunks(EMBEDDING_BATCH_SIZE) {
            store.upsert_batch(repo_id, provider_id, model, dims, chunk, &now_utc)?;
        }
    }

    for chunk in to_embed.chunks(EMBEDDING_BATCH_SIZE) {
        let texts: Vec<&str> = chunk.iter().map(|(_, _, _, t)| t.as_str()).collect();
        let raw_vectors = provider.embed_batch(&texts)?;

        if raw_vectors.len() != chunk.len() {
            return Err(CoreError::EmbeddingProviderError {
                provider: provider_id.to_owned(),
                message: format!(
                    "El proveedor devolvió {} vectores para un lote de {} entradas.",
                    raw_vectors.len(),
                    chunk.len()
                ),
                retryable: true,
            });
        }

        let mut records = Vec::with_capacity(chunk.len());
        for ((object_type, object_key, content_hash, _), raw_vec) in
            chunk.iter().zip(raw_vectors.iter())
        {
            let validated = validate_and_normalize_vector(provider_id, dims, raw_vec)?;
            records.push(VectorRecord {
                object_type: *object_type,
                object_key: object_key.clone(),
                content_hash: content_hash.clone(),
                vector: validated,
            });
        }

        let now_utc = now_utc_iso8601();
        store.upsert_batch(repo_id, provider_id, model, dims, &records, &now_utc)?;
        embedded_count += u64::try_from(records.len()).unwrap_or(0);
    }

    let pending_count = vector_repo::count_pending_embeddings(store.connection(), repo_id)?;

    Ok(EmbeddingStats {
        embedded_count,
        cached_count,
        pending_count,
        skipped_empty_count,
        provider_id: provider_id.to_owned(),
        model: model.to_owned(),
        dims,
    })
}

/// Reads the local vector index status strictly in read-only mode without creating files.
pub fn embedding_status(repo_path: &Path) -> Result<VectorIndexStatus, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let checked_at_utc = now_utc_iso8601();

    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Ok(VectorIndexStatus {
            api_version: CORE_API_VERSION.to_owned(),
            repo_id: discovered.repo_id,
            db_exists: false,
            schema_version: None,
            meta: None,
            embeddings_count: 0,
            cache_entries_count: 0,
            pending_embeddings_count: 0,
            checked_at_utc,
        });
    };

    if schema_version < 4 {
        return Ok(VectorIndexStatus {
            api_version: CORE_API_VERSION.to_owned(),
            repo_id: discovered.repo_id,
            db_exists: true,
            schema_version: Some(schema_version),
            meta: None,
            embeddings_count: 0,
            cache_entries_count: 0,
            pending_embeddings_count: 0,
            checked_at_utc,
        });
    }

    let meta = vector_repo::get_vector_meta(&conn, &discovered.repo_id)?;
    let embeddings_count = vector_repo::count_embeddings(&conn, &discovered.repo_id)?;
    let cache_entries_count = vector_repo::count_cache_entries(&conn, &discovered.repo_id)?;
    let pending_embeddings_count =
        vector_repo::count_pending_embeddings(&conn, &discovered.repo_id)?;

    Ok(VectorIndexStatus {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        db_exists: true,
        schema_version: Some(schema_version),
        meta,
        embeddings_count,
        cache_entries_count,
        pending_embeddings_count,
        checked_at_utc,
    })
}
