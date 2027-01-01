use rusqlite::{params, Connection, OptionalExtension};

use crate::error::CoreError;
use crate::model::{OperationKind, PreviewStatus};

/// Persisted row from `pending_previews` (`data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPendingPreview {
    pub preview_id: String,
    pub repo_id: String,
    pub operation_kind: OperationKind,
    pub status: PreviewStatus,
    pub head_commit_hash: String,
    pub target_commit_hash: String,
    pub target_spec: String,
    pub snapshot_json: String,
    pub preview_json: String,
    pub created_at_utc: String,
    pub expires_at_utc: String,
    pub consumed_at_utc: Option<String>,
}

/// Inserts a newly generated preview record in `pending` state.
pub fn insert_pending_preview(
    conn: &Connection,
    record: &StoredPendingPreview,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO pending_previews (
            preview_id, repo_id, operation_kind, status,
            head_commit_hash, target_commit_hash, target_spec,
            snapshot_json, preview_json,
            created_at_utc, expires_at_utc, consumed_at_utc
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12);
        "#,
        params![
            record.preview_id,
            record.repo_id,
            record.operation_kind.as_str(),
            record.status.as_str(),
            record.head_commit_hash,
            record.target_commit_hash,
            record.target_spec,
            record.snapshot_json,
            record.preview_json,
            record.created_at_utc,
            record.expires_at_utc,
            record.consumed_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "insert_pending_preview".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

/// Loads a preview record scoped to `(repo_id, preview_id)`.
pub fn get_pending_preview(
    conn: &Connection,
    repo_id: &str,
    preview_id: &str,
) -> Result<Option<StoredPendingPreview>, CoreError> {
    conn.query_row(
        r#"
        SELECT preview_id, repo_id, operation_kind, status,
               head_commit_hash, target_commit_hash, target_spec,
               snapshot_json, preview_json,
               created_at_utc, expires_at_utc, consumed_at_utc
        FROM pending_previews
        WHERE repo_id = ?1 AND preview_id = ?2;
        "#,
        params![repo_id, preview_id],
        |row| {
            let op_raw: String = row.get(2)?;
            let status_raw: String = row.get(3)?;
            let operation_kind = OperationKind::parse(&op_raw).unwrap_or(OperationKind::Restore);
            let status = PreviewStatus::parse(&status_raw).unwrap_or(PreviewStatus::Consumed);
            Ok(StoredPendingPreview {
                preview_id: row.get(0)?,
                repo_id: row.get(1)?,
                operation_kind,
                status,
                head_commit_hash: row.get(4)?,
                target_commit_hash: row.get(5)?,
                target_spec: row.get(6)?,
                snapshot_json: row.get(7)?,
                preview_json: row.get(8)?,
                created_at_utc: row.get(9)?,
                expires_at_utc: row.get(10)?,
                consumed_at_utc: row.get(11)?,
            })
        },
    )
    .optional()
    .map_err(|err| CoreError::IoError {
        operation: "get_pending_preview".to_owned(),
        message: err.to_string(),
    })
}

/// Atomically transitions a `pending` preview to `consumed`.
/// Returns `true` if the transition succeeded, or `false` if already consumed or missing.
pub fn mark_preview_consumed(
    conn: &Connection,
    repo_id: &str,
    preview_id: &str,
    consumed_at_utc: &str,
) -> Result<bool, CoreError> {
    let changed = conn
        .execute(
            r#"
            UPDATE pending_previews
            SET status = 'consumed',
                consumed_at_utc = ?3
            WHERE repo_id = ?1 AND preview_id = ?2 AND status = 'pending';
            "#,
            params![repo_id, preview_id, consumed_at_utc],
        )
        .map_err(|err| CoreError::IoError {
            operation: "mark_preview_consumed".to_owned(),
            message: err.to_string(),
        })?;
    Ok(changed == 1)
}
