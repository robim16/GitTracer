use std::cmp::Ordering;

use rusqlite::Connection;

use crate::db::vector_repo;
use crate::error::{CoreError, VectorIndexMismatch};
use crate::model::{EmbeddingObjectType, VectorIndexMeta, VectorRecord, VectorSearchHit};

use super::validation::{cosine_similarity, decode_f32_le, validate_query_vector};
use super::VectorStore;

/// Embedded local-first [`VectorStore`] backed by the repository's single `index.db` SQLite file.
///
/// Stores L2-normalized `f32` little-endian `BLOB` vectors under schema `v4` (`vector_index_meta`,
/// `embeddings`, `embedding_cache`) with exact cosine similarity search, keeping
/// `#![forbid(unsafe_code)]` intact and avoiding external services or parallel DB engines.
pub struct SqliteVectorStore<'a> {
    conn: &'a mut Connection,
}

impl<'a> SqliteVectorStore<'a> {
    /// Wraps an open SQLite connection pointing at a repository's `index.db`.
    #[must_use]
    pub fn new(conn: &'a mut Connection) -> Self {
        Self { conn }
    }

    /// Exposes a shared reference to the underlying connection for same-transaction cache queries.
    #[must_use]
    pub fn connection(&self) -> &Connection {
        self.conn
    }

    /// Looks up a cached vector blob decoded into `Vec<f32>`.
    pub fn lookup_cache(
        &self,
        repo_id: &str,
        content_hash: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
    ) -> Result<Option<Vec<f32>>, CoreError> {
        let Some(blob) = vector_repo::lookup_cached_vector(
            self.conn,
            repo_id,
            content_hash,
            provider_id,
            model,
            dims,
        )?
        else {
            return Ok(None);
        };
        let decoded = decode_f32_le(&blob, dims)?;
        Ok(Some(decoded))
    }

    /// Looks up the stored `content_hash` for an already-indexed object.
    pub fn lookup_existing_hash(
        &self,
        repo_id: &str,
        object_type: EmbeddingObjectType,
        object_key: &str,
        provider_id: &str,
        model: &str,
    ) -> Result<Option<String>, CoreError> {
        vector_repo::lookup_existing_embedding_hash(
            self.conn,
            repo_id,
            object_type,
            object_key,
            provider_id,
            model,
        )
    }
}

impl VectorStore for SqliteVectorStore<'_> {
    fn init(&mut self) -> Result<(), CoreError> {
        let required = ["vector_index_meta", "embeddings", "embedding_cache"];
        for table in required {
            let exists: bool = self
                .conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1;",
                    [table],
                    |row| row.get(0),
                )
                .map_err(|err| CoreError::VectorStoreError {
                    operation: "init_check_table".to_owned(),
                    message: err.to_string(),
                })?;
            if !exists {
                return Err(CoreError::VectorStoreError {
                    operation: "init".to_owned(),
                    message: format!(
                        "Falta la tabla vectorial requerida '{table}'. Ejecuta la migración v4 primero."
                    ),
                });
            }
        }
        Ok(())
    }

    fn get_meta(&self, repo_id: &str) -> Result<Option<VectorIndexMeta>, CoreError> {
        vector_repo::get_vector_meta(self.conn, repo_id)
    }

    fn set_meta(&mut self, meta: &VectorIndexMeta) -> Result<(), CoreError> {
        vector_repo::set_vector_meta(self.conn, meta)
    }

    fn check_compatible(
        &self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
    ) -> Result<(), CoreError> {
        let Some(stored) = vector_repo::get_vector_meta(self.conn, repo_id)? else {
            return Ok(());
        };
        if stored.provider_id != provider_id || stored.model != model || stored.dims != dims {
            return Err(CoreError::VectorIndexIncompatible(Box::new(
                VectorIndexMismatch {
                    repo_id: repo_id.to_owned(),
                    stored_provider: stored.provider_id,
                    stored_model: stored.model,
                    stored_dims: stored.dims,
                    requested_provider: provider_id.to_owned(),
                    requested_model: model.to_owned(),
                    requested_dims: dims,
                },
            )));
        }
        Ok(())
    }

    fn upsert_batch(
        &mut self,
        repo_id: &str,
        provider_id: &str,
        model: &str,
        dims: usize,
        records: &[VectorRecord],
        created_at_utc: &str,
    ) -> Result<(), CoreError> {
        if records.is_empty() {
            return Ok(());
        }
        for record in records {
            if record.vector.len() != dims {
                return Err(CoreError::EmbeddingDimensionMismatch {
                    expected_dims: dims,
                    actual_dims: record.vector.len(),
                });
            }
        }
        vector_repo::upsert_vector_batch(
            self.conn,
            repo_id,
            provider_id,
            model,
            dims,
            records,
            created_at_utc,
        )
    }

    fn search(
        &self,
        repo_id: &str,
        query_vector: &[f32],
        top_k: usize,
        object_type_filter: Option<EmbeddingObjectType>,
    ) -> Result<Vec<VectorSearchHit>, CoreError> {
        if top_k == 0 {
            return Ok(Vec::new());
        }

        let Some(meta) = vector_repo::get_vector_meta(self.conn, repo_id)? else {
            return Ok(Vec::new());
        };
        validate_query_vector(meta.dims, query_vector)?;

        let rows = vector_repo::list_vectors_for_repo(self.conn, repo_id, object_type_filter)?;
        let mut scored = Vec::with_capacity(rows.len());
        for row in rows {
            if row.dims != meta.dims {
                return Err(CoreError::EmbeddingDimensionMismatch {
                    expected_dims: meta.dims,
                    actual_dims: row.dims,
                });
            }
            let vec = decode_f32_le(&row.vector_blob, row.dims)?;
            let score = cosine_similarity(query_vector, &vec);
            scored.push(VectorSearchHit {
                object_type: row.object_type,
                object_key: row.object_key,
                score,
            });
        }

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.object_type.cmp(&b.object_type))
                .then_with(|| a.object_key.cmp(&b.object_key))
        });
        scored.truncate(top_k);
        Ok(scored)
    }

    fn delete_repo_vectors(&mut self, repo_id: &str) -> Result<(), CoreError> {
        vector_repo::delete_repo_vectors(self.conn, repo_id)
    }

    fn count_embeddings(&self, repo_id: &str) -> Result<u64, CoreError> {
        vector_repo::count_embeddings(self.conn, repo_id)
    }
}
