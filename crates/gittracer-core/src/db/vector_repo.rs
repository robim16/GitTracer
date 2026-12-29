use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::error::CoreError;
use crate::model::{EmbeddingObjectType, VectorIndexMeta, VectorRecord};
use crate::vector::validation::encode_f32_le;

/// Persisted embedding row read from SQLite for exact similarity search.
#[derive(Debug, Clone)]
pub struct StoredVectorRow {
    pub object_type: EmbeddingObjectType,
    pub object_key: String,
    pub dims: usize,
    pub vector_blob: Vec<u8>,
}

/// Candidate text object extracted from relational tables for vectorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTextObject {
    pub object_type: EmbeddingObjectType,
    pub object_key: String,
    pub text: String,
}

/// Reads the active vector space metadata for `repo_id` from `vector_index_meta`.
pub fn get_vector_meta(
    conn: &Connection,
    repo_id: &str,
) -> Result<Option<VectorIndexMeta>, CoreError> {
    conn.query_row(
        r#"
        SELECT repo_id, provider_id, model, dims, updated_at
        FROM vector_index_meta
        WHERE repo_id = ?1;
        "#,
        [repo_id],
        |row| {
            let dims_raw: i64 = row.get(3)?;
            Ok(VectorIndexMeta {
                repo_id: row.get(0)?,
                provider_id: row.get(1)?,
                model: row.get(2)?,
                dims: usize::try_from(dims_raw).unwrap_or(0),
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|err| CoreError::VectorStoreError {
        operation: "get_vector_meta".to_owned(),
        message: err.to_string(),
    })
}

/// Upserts `vector_index_meta` for `repo_id`.
pub fn set_vector_meta(conn: &Connection, meta: &VectorIndexMeta) -> Result<(), CoreError> {
    let dims_i64 = i64::try_from(meta.dims).map_err(|_| CoreError::VectorStoreError {
        operation: "set_vector_meta".to_owned(),
        message: format!("Dimensiones fuera de rango: {}.", meta.dims),
    })?;
    conn.execute(
        r#"
        INSERT INTO vector_index_meta (repo_id, provider_id, model, dims, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(repo_id) DO UPDATE SET
            provider_id = excluded.provider_id,
            model = excluded.model,
            dims = excluded.dims,
            updated_at = excluded.updated_at;
        "#,
        params![
            meta.repo_id,
            meta.provider_id,
            meta.model,
            dims_i64,
            meta.updated_at
        ],
    )
    .map_err(|err| CoreError::VectorStoreError {
        operation: "set_vector_meta".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Idempotently upserts a batch of validated vectors into `embeddings` and `embedding_cache`
/// inside a single immediate SQLite transaction.
pub fn upsert_vector_batch(
    conn: &mut Connection,
    repo_id: &str,
    provider_id: &str,
    model: &str,
    dims: usize,
    records: &[VectorRecord],
    created_at_utc: &str,
) -> Result<(), CoreError> {
    let dims_i64 = i64::try_from(dims).map_err(|_| CoreError::VectorStoreError {
        operation: "upsert_vector_batch".to_owned(),
        message: format!("Dimensiones fuera de rango: {dims}."),
    })?;

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::VectorStoreError {
            operation: "begin_upsert_vector_batch".to_owned(),
            message: err.to_string(),
        })?;

    {
        let mut emb_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO embeddings (
                    repo_id, object_type, object_key, content_hash,
                    provider_id, model, dims, vector_blob, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(repo_id, object_type, object_key, provider_id, model) DO UPDATE SET
                    content_hash = excluded.content_hash,
                    dims = excluded.dims,
                    vector_blob = excluded.vector_blob,
                    created_at = excluded.created_at;
                "#,
            )
            .map_err(|err| CoreError::VectorStoreError {
                operation: "prepare_upsert_embedding".to_owned(),
                message: err.to_string(),
            })?;

        let mut cache_stmt = tx
            .prepare_cached(
                r#"
                INSERT INTO embedding_cache (
                    repo_id, content_hash, provider_id, model, dims, vector_blob, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(repo_id, content_hash, provider_id, model, dims) DO NOTHING;
                "#,
            )
            .map_err(|err| CoreError::VectorStoreError {
                operation: "prepare_upsert_embedding_cache".to_owned(),
                message: err.to_string(),
            })?;

        for record in records {
            let blob = encode_f32_le(&record.vector);
            emb_stmt
                .execute(params![
                    repo_id,
                    record.object_type.as_str(),
                    record.object_key,
                    record.content_hash,
                    provider_id,
                    model,
                    dims_i64,
                    blob,
                    created_at_utc,
                ])
                .map_err(|err| CoreError::VectorStoreError {
                    operation: "execute_upsert_embedding".to_owned(),
                    message: err.to_string(),
                })?;

            cache_stmt
                .execute(params![
                    repo_id,
                    record.content_hash,
                    provider_id,
                    model,
                    dims_i64,
                    blob,
                    created_at_utc,
                ])
                .map_err(|err| CoreError::VectorStoreError {
                    operation: "execute_upsert_embedding_cache".to_owned(),
                    message: err.to_string(),
                })?;
        }
    }

    tx.commit().map_err(|err| CoreError::VectorStoreError {
        operation: "commit_upsert_vector_batch".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Looks up a cached vector blob by `(repo_id, content_hash, provider_id, model, dims)`.
pub fn lookup_cached_vector(
    conn: &Connection,
    repo_id: &str,
    content_hash: &str,
    provider_id: &str,
    model: &str,
    dims: usize,
) -> Result<Option<Vec<u8>>, CoreError> {
    let dims_i64 = i64::try_from(dims).unwrap_or(0);
    conn.query_row(
        r#"
        SELECT vector_blob FROM embedding_cache
        WHERE repo_id = ?1 AND content_hash = ?2 AND provider_id = ?3 AND model = ?4 AND dims = ?5;
        "#,
        params![repo_id, content_hash, provider_id, model, dims_i64],
        |row| row.get(0),
    )
    .optional()
    .map_err(|err| CoreError::VectorStoreError {
        operation: "lookup_cached_vector".to_owned(),
        message: err.to_string(),
    })
}

/// Looks up an existing embedding `content_hash` for `(repo_id, object_type, object_key, provider_id, model)`.
pub fn lookup_existing_embedding_hash(
    conn: &Connection,
    repo_id: &str,
    object_type: EmbeddingObjectType,
    object_key: &str,
    provider_id: &str,
    model: &str,
) -> Result<Option<String>, CoreError> {
    conn.query_row(
        r#"
        SELECT content_hash FROM embeddings
        WHERE repo_id = ?1 AND object_type = ?2 AND object_key = ?3 AND provider_id = ?4 AND model = ?5;
        "#,
        params![
            repo_id,
            object_type.as_str(),
            object_key,
            provider_id,
            model
        ],
        |row| row.get(0),
    )
    .optional()
    .map_err(|err| CoreError::VectorStoreError {
        operation: "lookup_existing_embedding_hash".to_owned(),
        message: err.to_string(),
    })
}

/// Lists all persisted vectors for a repository, optionally filtered by `object_type`.
pub fn list_vectors_for_repo(
    conn: &Connection,
    repo_id: &str,
    object_type_filter: Option<EmbeddingObjectType>,
) -> Result<Vec<StoredVectorRow>, CoreError> {
    let mut rows_out = Vec::new();
    let map_err = |err: rusqlite::Error| CoreError::VectorStoreError {
        operation: "list_vectors_for_repo".to_owned(),
        message: err.to_string(),
    };

    if let Some(filter) = object_type_filter {
        let mut stmt = conn
            .prepare(
                r#"
                SELECT object_type, object_key, dims, vector_blob
                FROM embeddings
                WHERE repo_id = ?1 AND object_type = ?2;
                "#,
            )
            .map_err(map_err)?;
        let iter = stmt
            .query_map(params![repo_id, filter.as_str()], map_stored_vector_row)
            .map_err(map_err)?;
        for item in iter {
            rows_out.push(item.map_err(map_err)?);
        }
    } else {
        let mut stmt = conn
            .prepare(
                r#"
                SELECT object_type, object_key, dims, vector_blob
                FROM embeddings
                WHERE repo_id = ?1;
                "#,
            )
            .map_err(map_err)?;
        let iter = stmt
            .query_map([repo_id], map_stored_vector_row)
            .map_err(map_err)?;
        for item in iter {
            rows_out.push(item.map_err(map_err)?);
        }
    }

    Ok(rows_out)
}

fn map_stored_vector_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredVectorRow> {
    let obj_type_raw: String = row.get(0)?;
    let obj_type =
        EmbeddingObjectType::parse(&obj_type_raw).unwrap_or(EmbeddingObjectType::CommitMessage);
    let dims_raw: i64 = row.get(2)?;
    Ok(StoredVectorRow {
        object_type: obj_type,
        object_key: row.get(1)?,
        dims: usize::try_from(dims_raw).unwrap_or(0),
        vector_blob: row.get(3)?,
    })
}

/// Deletes all vector metadata, embeddings, and cache entries belonging to `repo_id`.
pub fn delete_repo_vectors(conn: &mut Connection, repo_id: &str) -> Result<(), CoreError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::VectorStoreError {
            operation: "begin_delete_repo_vectors".to_owned(),
            message: err.to_string(),
        })?;

    tx.execute("DELETE FROM embeddings WHERE repo_id = ?1;", [repo_id])
        .map_err(|err| CoreError::VectorStoreError {
            operation: "delete_embeddings".to_owned(),
            message: err.to_string(),
        })?;
    tx.execute("DELETE FROM embedding_cache WHERE repo_id = ?1;", [repo_id])
        .map_err(|err| CoreError::VectorStoreError {
            operation: "delete_embedding_cache".to_owned(),
            message: err.to_string(),
        })?;
    tx.execute(
        "DELETE FROM vector_index_meta WHERE repo_id = ?1;",
        [repo_id],
    )
    .map_err(|err| CoreError::VectorStoreError {
        operation: "delete_vector_index_meta".to_owned(),
        message: err.to_string(),
    })?;

    tx.commit().map_err(|err| CoreError::VectorStoreError {
        operation: "commit_delete_repo_vectors".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Counts rows in `embeddings` for `repo_id`.
pub fn count_embeddings(conn: &Connection, repo_id: &str) -> Result<u64, CoreError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM embeddings WHERE repo_id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::VectorStoreError {
            operation: "count_embeddings".to_owned(),
            message: err.to_string(),
        })?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Counts rows in `embedding_cache` for `repo_id`.
pub fn count_cache_entries(conn: &Connection, repo_id: &str) -> Result<u64, CoreError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM embedding_cache WHERE repo_id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::VectorStoreError {
            operation: "count_cache_entries".to_owned(),
            message: err.to_string(),
        })?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Collects all non-empty `commit_message` and `diff_summary` text objects from SQLite for `repo_id`.
pub fn collect_indexable_text_objects(
    conn: &Connection,
    repo_id: &str,
) -> Result<(Vec<PendingTextObject>, u64), CoreError> {
    let mut objects = Vec::new();
    let mut skipped_empty: u64 = 0;

    {
        let mut stmt = conn
            .prepare(
                r#"
                SELECT hash, message_subject, message_body
                FROM commits
                WHERE repo_id = ?1
                ORDER BY authored_at ASC, hash ASC;
                "#,
            )
            .map_err(|err| CoreError::VectorStoreError {
                operation: "prepare_collect_commit_messages".to_owned(),
                message: err.to_string(),
            })?;
        let rows = stmt
            .query_map([repo_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| CoreError::VectorStoreError {
                operation: "query_collect_commit_messages".to_owned(),
                message: err.to_string(),
            })?;
        for row in rows {
            let (hash, subject, body) = row.map_err(|err| CoreError::VectorStoreError {
                operation: "read_commit_message_row".to_owned(),
                message: err.to_string(),
            })?;
            let combined = if body.trim().is_empty() {
                subject.trim().to_owned()
            } else if subject.trim().is_empty() {
                body.trim().to_owned()
            } else {
                format!("{}\n{}", subject.trim(), body.trim())
            };
            if combined.is_empty() {
                skipped_empty += 1;
            } else {
                objects.push(PendingTextObject {
                    object_type: EmbeddingObjectType::CommitMessage,
                    object_key: hash,
                    text: combined,
                });
            }
        }
    }

    {
        let mut stmt = conn
            .prepare(
                r#"
                SELECT cf.commit_hash, cf.path_at_commit, cf.diff_summary
                FROM commit_files cf
                INNER JOIN commits c ON c.hash = cf.commit_hash
                WHERE c.repo_id = ?1 AND cf.diff_summary IS NOT NULL
                ORDER BY cf.commit_hash ASC, cf.path_at_commit ASC;
                "#,
            )
            .map_err(|err| CoreError::VectorStoreError {
                operation: "prepare_collect_diff_summaries".to_owned(),
                message: err.to_string(),
            })?;
        let rows = stmt
            .query_map([repo_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| CoreError::VectorStoreError {
                operation: "query_collect_diff_summaries".to_owned(),
                message: err.to_string(),
            })?;
        for row in rows {
            let (hash, path, summary) = row.map_err(|err| CoreError::VectorStoreError {
                operation: "read_diff_summary_row".to_owned(),
                message: err.to_string(),
            })?;
            let trimmed = summary.trim();
            if trimmed.is_empty() {
                skipped_empty += 1;
            } else {
                objects.push(PendingTextObject {
                    object_type: EmbeddingObjectType::DiffSummary,
                    object_key: format!("{hash}:{path}"),
                    text: trimmed.to_owned(),
                });
            }
        }
    }

    Ok((objects, skipped_empty))
}

/// Counts total non-empty indexable text objects minus existing embeddings for `repo_id`.
pub fn count_pending_embeddings(conn: &Connection, repo_id: &str) -> Result<u64, CoreError> {
    let total_commits: i64 = conn
        .query_row(
            r#"
            SELECT COUNT(*) FROM commits
            WHERE repo_id = ?1
              AND (TRIM(message_subject) != '' OR TRIM(message_body) != '');
            "#,
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::VectorStoreError {
            operation: "count_indexable_commit_messages".to_owned(),
            message: err.to_string(),
        })?;
    let total_diffs: i64 = conn
        .query_row(
            r#"
            SELECT COUNT(*) FROM commit_files cf
            INNER JOIN commits c ON c.hash = cf.commit_hash
            WHERE c.repo_id = ?1
              AND cf.diff_summary IS NOT NULL
              AND TRIM(cf.diff_summary) != '';
            "#,
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| CoreError::VectorStoreError {
            operation: "count_indexable_diff_summaries".to_owned(),
            message: err.to_string(),
        })?;

    let existing = count_embeddings(conn, repo_id)?;
    let total = u64::try_from(total_commits.saturating_add(total_diffs)).unwrap_or(0);
    Ok(total.saturating_sub(existing))
}
