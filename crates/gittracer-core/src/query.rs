use std::path::Path;

use crate::data_dir::resolve_index_db_path;
use crate::db::queries::{query_commit_summary, query_file_history};
use crate::db::{open_read_only_if_exists, read_db_summary};
use crate::error::CoreError;
use crate::indexer::walker::evaluate_index_ancestry;
use crate::model::{CommitSummary, FileHistoryResult, IndexJobStatus, IndexState, StaleReason};
use crate::normalize::{host_path_to_string, normalize_repo_relative_path, validate_commit_hash};
use crate::repo::{discover_non_bare_repo, DiscoveredRepo};
use crate::version::CORE_API_VERSION;

/// Queries the chronological lineage of a file in strictly read-only mode.
///
/// When `follow_renames` is `true`, resolves the most recent `file_id` associated with `file_path`
/// in `file_path_history` (or `files`) and returns its full rename lineage ordered newest-first.
/// When `follow_renames` is `false`, returns only events whose `path_at_commit` matches `file_path`.
/// Never fails on a `stale` index; instead returns `is_stale: true` and `stale_reason`.
pub fn file_history(
    repo_path: &Path,
    file_path: &str,
    follow_renames: bool,
) -> Result<FileHistoryResult, CoreError> {
    let normalized_path = normalize_repo_relative_path(file_path)?;
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;

    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    let (is_stale, stale_reason) = evaluate_staleness(&conn, &discovered, schema_version)?;

    let resolved = query_file_history(
        &conn,
        &discovered.repo_id,
        schema_version,
        &normalized_path,
        follow_renames,
    )?;

    let total_entries = resolved.entries.len();
    Ok(FileHistoryResult {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        file_id: resolved.file_id,
        requested_path: normalized_path,
        resolved_current_path: resolved.resolved_current_path,
        is_deleted: resolved.is_deleted,
        follow_renames,
        is_stale,
        stale_reason,
        total_entries,
        has_multiple_lineages_for_path: resolved.has_multiple_lineages_for_path,
        entries: resolved.entries,
    })
}

/// Queries the structured metadata and affected files of a commit by full hash or unique prefix
/// (`7..=40` hex characters) in strictly read-only mode.
/// Never fails on a `stale` index; instead returns `is_stale: true` and `stale_reason`.
pub fn commit_summary(repo_path: &Path, commit_hash: &str) -> Result<CommitSummary, CoreError> {
    let normalized_hash = validate_commit_hash(commit_hash)?;
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;

    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    let (is_stale, stale_reason) = evaluate_staleness(&conn, &discovered, schema_version)?;

    let stored =
        query_commit_summary(&conn, &discovered.repo_id, schema_version, &normalized_hash)?;

    Ok(CommitSummary {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        hash: stored.hash,
        parent_hashes: stored.parent_hashes,
        is_merge: stored.is_merge,
        author_name: stored.author_name,
        author_email: stored.author_email,
        authored_at: stored.authored_at,
        message_subject: stored.message_subject,
        message_body: stored.message_body,
        is_stale,
        stale_reason,
        files: stored.files,
    })
}

fn evaluate_staleness(
    conn: &rusqlite::Connection,
    discovered: &DiscoveredRepo,
    schema_version: u32,
) -> Result<(bool, Option<StaleReason>), CoreError> {
    let summary = read_db_summary(conn, &discovered.repo_id, schema_version)?;
    let has_completed_job = summary
        .last_job
        .as_ref()
        .is_some_and(|job| job.status == IndexJobStatus::Completed)
        || (schema_version == 1 && summary.indexed_commits_count > 0);
    let ancestry = evaluate_index_ancestry(
        &discovered.repo,
        &discovered.git_dir,
        summary.last_indexed_commit.as_deref(),
        has_completed_job,
    )?;
    Ok((
        ancestry.index_state == IndexState::Stale,
        ancestry.stale_reason,
    ))
}
