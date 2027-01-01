use std::path::Path;

use git2::{Delta, DiffFindOptions, DiffOptions, ErrorCode, Oid, Patch, Repository};

use crate::data_dir::resolve_index_db_path;
use crate::db::queries::{query_commit_summary, query_file_history, query_indexed_files};
use crate::db::{open_read_only_if_exists, read_db_summary};
use crate::error::CoreError;
use crate::indexer::walker::{evaluate_index_ancestry, DEFAULT_RENAME_THRESHOLD};
use crate::model::{
    ChangeType, CommitDiff, CommitSummary, DiffFileEntry, DiffHunk, DiffLine, DiffLineKind,
    FileHistoryResult, IndexJobStatus, IndexState, IndexedFileSummary, StaleReason,
};
use crate::normalize::{host_path_to_string, normalize_repo_relative_path, validate_commit_hash};
use crate::repo::{discover_non_bare_repo, map_git_error, DiscoveredRepo};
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

/// Lists all indexed file lineages stored in local SQLite for `repo_path` in strictly read-only
/// mode so desktop/CLI clients can populate file pickers without scanning `.git` or the filesystem.
pub fn list_indexed_files(repo_path: &Path) -> Result<Vec<IndexedFileSummary>, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    query_indexed_files(&conn, &discovered.repo_id, schema_version)
}

/// Extracts the structured diff of `commit_hash` (full SHA or unique prefix `7..=40`) against
/// its first parent (or empty tree for root commits) via `git2`, strictly read-only.
pub fn commit_diff(repo_path: &Path, commit_hash: &str) -> Result<CommitDiff, CoreError> {
    let normalized_hash = validate_commit_hash(commit_hash)?;
    let discovered = discover_non_bare_repo(repo_path)?;
    let commit = resolve_git2_commit(&discovered.repo, &discovered.git_dir, &normalized_hash)?;

    let full_hash = commit.id().to_string();
    let parent_count = commit.parent_count();
    let is_merge = parent_count >= 2;
    let commit_tree = commit
        .tree()
        .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_tree"))?;

    let (parent_hash, parent_tree) = if parent_count == 0 {
        (None, None)
    } else {
        let first_parent = commit
            .parent(0)
            .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_first_parent"))?;
        let parent_id = first_parent.id().to_string();
        let tree = first_parent
            .tree()
            .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_parent_tree"))?;
        (Some(parent_id), Some(tree))
    };

    let mut diff_opts = DiffOptions::new();
    diff_opts
        .include_typechange(true)
        .ignore_submodules(true)
        .context_lines(3);

    let mut diff = discovered
        .repo
        .diff_tree_to_tree(
            parent_tree.as_ref(),
            Some(&commit_tree),
            Some(&mut diff_opts),
        )
        .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_tree_to_tree"))?;

    if parent_tree.is_some() {
        let mut find_opts = DiffFindOptions::new();
        find_opts
            .renames(true)
            .copies(false)
            .rename_threshold(DEFAULT_RENAME_THRESHOLD)
            .renames_from_rewrites(true);
        diff.find_similar(Some(&mut find_opts))
            .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_find_similar"))?;
    }

    let mut files: Vec<DiffFileEntry> = Vec::with_capacity(diff.deltas().len());
    let mut total_additions: u64 = 0;
    let mut total_deletions: u64 = 0;
    let mut total_lines: u64 = 0;
    let mut total_bytes: u64 = 0;

    for (delta_idx, delta) in diff.deltas().enumerate() {
        let old_path = delta
            .old_file()
            .path()
            .map(|p| normalize_diff_path(&p.to_string_lossy()));
        let new_path = delta
            .new_file()
            .path()
            .map(|p| normalize_diff_path(&p.to_string_lossy()));

        let change_type = match delta.status() {
            Delta::Added | Delta::Copied => ChangeType::Add,
            Delta::Deleted => ChangeType::Del,
            Delta::Renamed => ChangeType::Rename,
            _ => ChangeType::Mod,
        };

        let is_binary = delta.old_file().is_binary() || delta.new_file().is_binary();
        let mut additions: u64 = 0;
        let mut deletions: u64 = 0;
        let mut hunks: Vec<DiffHunk> = Vec::new();

        if !is_binary {
            if let Some(patch) = Patch::from_diff(&diff, delta_idx)
                .map_err(|err| map_git_error(&err, &discovered.git_dir, "commit_diff_patch"))?
            {
                let hunk_count = patch.num_hunks();
                hunks.reserve(hunk_count);
                for hunk_idx in 0..hunk_count {
                    let (raw_hunk, line_count) = patch.hunk(hunk_idx).map_err(|err| {
                        map_git_error(&err, &discovered.git_dir, "commit_diff_hunk")
                    })?;
                    let header = String::from_utf8_lossy(raw_hunk.header())
                        .trim_end_matches(['\r', '\n'])
                        .to_owned();
                    let mut lines = Vec::with_capacity(line_count);
                    for line_idx in 0..line_count {
                        let raw_line = patch.line_in_hunk(hunk_idx, line_idx).map_err(|err| {
                            map_git_error(&err, &discovered.git_dir, "commit_diff_line")
                        })?;
                        let kind = match raw_line.origin() {
                            '+' => {
                                additions = additions.saturating_add(1);
                                DiffLineKind::Addition
                            }
                            '-' => {
                                deletions = deletions.saturating_add(1);
                                DiffLineKind::Deletion
                            }
                            ' ' => DiffLineKind::Context,
                            _ => DiffLineKind::Header,
                        };
                        let content = String::from_utf8_lossy(raw_line.content())
                            .trim_end_matches(['\r', '\n'])
                            .to_owned();
                        total_bytes = total_bytes.saturating_add(content.len() as u64 + 1);
                        total_lines = total_lines.saturating_add(1);
                        lines.push(DiffLine {
                            kind,
                            old_lineno: raw_line.old_lineno(),
                            new_lineno: raw_line.new_lineno(),
                            content,
                        });
                    }
                    total_bytes = total_bytes.saturating_add(header.len() as u64 + 1);
                    total_lines = total_lines.saturating_add(1);
                    hunks.push(DiffHunk {
                        header,
                        old_start: raw_hunk.old_start(),
                        old_lines: raw_hunk.old_lines(),
                        new_start: raw_hunk.new_start(),
                        new_lines: raw_hunk.new_lines(),
                        lines,
                    });
                }
            }
        }

        total_additions = total_additions.saturating_add(additions);
        total_deletions = total_deletions.saturating_add(deletions);

        let (kept_old, kept_new) = match change_type {
            ChangeType::Add => (None, new_path),
            ChangeType::Del => (old_path, None),
            ChangeType::Rename | ChangeType::Mod => (old_path, new_path),
        };

        files.push(DiffFileEntry {
            old_path: kept_old,
            new_path: kept_new,
            change_type,
            additions,
            deletions,
            is_binary,
            hunks,
        });
    }

    files.sort_by(|a, b| {
        let key_a = a
            .new_path
            .as_deref()
            .or(a.old_path.as_deref())
            .unwrap_or("");
        let key_b = b
            .new_path
            .as_deref()
            .or(b.old_path.as_deref())
            .unwrap_or("");
        key_a.cmp(key_b)
    });

    Ok(CommitDiff {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id,
        commit_hash: full_hash,
        parent_hash,
        is_merge,
        total_additions,
        total_deletions,
        total_lines,
        total_bytes,
        files,
    })
}

fn resolve_git2_commit<'repo>(
    repo: &'repo Repository,
    git_dir: &Path,
    normalized_hash: &str,
) -> Result<git2::Commit<'repo>, CoreError> {
    if normalized_hash.len() == 40 {
        let oid = Oid::from_str(normalized_hash).map_err(|_| CoreError::InvalidCommitHash {
            hash: normalized_hash.to_owned(),
            reason: "Hash SHA-1 inválido.".to_owned(),
        })?;
        return repo.find_commit(oid).map_err(|err| {
            if err.code() == ErrorCode::NotFound {
                CoreError::CommitNotFound {
                    hash: normalized_hash.to_owned(),
                }
            } else {
                map_git_error(&err, git_dir, "commit_diff_find_commit")
            }
        });
    }

    let obj = repo
        .revparse_single(normalized_hash)
        .map_err(|err| match err.code() {
            ErrorCode::NotFound => CoreError::CommitNotFound {
                hash: normalized_hash.to_owned(),
            },
            ErrorCode::Ambiguous => CoreError::InvalidCommitHash {
                hash: normalized_hash.to_owned(),
                reason: "El prefijo de hash es ambiguo y coincide con múltiples commits."
                    .to_owned(),
            },
            _ => map_git_error(&err, git_dir, "commit_diff_revparse"),
        })?;

    obj.peel_to_commit().map_err(|_| CoreError::CommitNotFound {
        hash: normalized_hash.to_owned(),
    })
}

fn normalize_diff_path(raw: &str) -> String {
    raw.replace('\\', "/")
}
