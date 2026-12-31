use git2::{Commit, Oid, Repository};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::queries::{query_file_history, resolve_commit_hash_strict};
use crate::error::{AmbiguousDateCandidate, CoreError};
use crate::model::{ChangeType, FileHistoryEntry, RestoreTarget};
use crate::normalize::validate_commit_hash;
use crate::time_utc::parse_iso8601_to_unix_seconds;

/// Resolved historical file target for `preview_restore_file`.
#[derive(Debug, Clone)]
pub struct ResolvedRestorePoint {
    pub file_id: String,
    pub requested_path: String,
    pub current_path: String,
    pub historical_path: String,
    pub target_commit_hash: String,
    pub target_spec: String,
    pub is_deleted_in_head: bool,
}

/// Parses a CLI `--to <date|commit>` value into a typed [`RestoreTarget`].
///
/// Accepts `YYYY-MM-DD`, ISO-8601 timestamps with explicit `Z` or `±HH:MM`, or commit hashes (`7..=40` hex chars).
pub fn parse_restore_target(raw: &str) -> Result<RestoreTarget, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidQuery {
            reason: "El selector '--to' está vacío. Indica un commit hash o fecha ISO-8601 UTC."
                .to_owned(),
        });
    }

    let looks_like_date =
        trimmed.len() >= 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-';

    if looks_like_date {
        // Validate syntax strictly now so invalid dates fail with InvalidDateRange.
        let _ = parse_iso8601_to_unix_seconds(trimmed, true)?;
        return Ok(RestoreTarget::Date {
            value: trimmed.to_owned(),
        });
    }

    let normalized_hash = validate_commit_hash(trimmed)?;
    Ok(RestoreTarget::Commit {
        hash: normalized_hash,
    })
}

/// Resolves `path @ date | commit` following `file_id` lineage in SQLite and verifying existence in `git2`.
pub fn resolve_restore_point(
    repo: &Repository,
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    normalized_path: &str,
    target: &RestoreTarget,
) -> Result<ResolvedRestorePoint, CoreError> {
    let history = query_file_history(conn, repo_id, schema_version, normalized_path, true)?;
    let entries_chronological: Vec<&FileHistoryEntry> = history.entries.iter().rev().collect();
    let earliest_date = entries_chronological
        .first()
        .map(|entry| entry.authored_at.as_str());

    match target {
        RestoreTarget::Commit { hash } => {
            let normalized_hash = validate_commit_hash(hash)?;
            let commit_hash = resolve_git_commit_oid(repo, conn, repo_id, &normalized_hash)?;
            let commit_oid = Oid::from_str(&commit_hash).map_err(|err| CoreError::GitError {
                code: err.raw_code(),
                klass: err.raw_class(),
                message: err.message().to_owned(),
            })?;
            let commit = repo
                .find_commit(commit_oid)
                .map_err(|err| CoreError::GitError {
                    code: err.raw_code(),
                    klass: err.raw_class(),
                    message: err.message().to_owned(),
                })?;

            let historical_path = resolve_path_at_commit(
                conn,
                &history.file_id,
                &history.entries,
                &commit,
                &history.resolved_current_path,
                normalized_path,
                earliest_date,
            )?;

            Ok(ResolvedRestorePoint {
                file_id: history.file_id,
                requested_path: normalized_path.to_owned(),
                current_path: history.resolved_current_path,
                historical_path,
                target_commit_hash: commit_hash,
                target_spec: normalized_hash.chars().take(7).collect(),
                is_deleted_in_head: history.is_deleted,
            })
        }
        RestoreTarget::Date { value } => {
            let trimmed = value.trim();
            let is_date_only = trimmed.len() == 10;

            if is_date_only {
                let day_start = parse_iso8601_to_unix_seconds(trimmed, false)?;
                let day_end = parse_iso8601_to_unix_seconds(trimmed, true)?;

                let same_day: Vec<&FileHistoryEntry> = history
                    .entries
                    .iter()
                    .filter(|entry| {
                        parse_iso8601_to_unix_seconds(&entry.authored_at, false)
                            .is_ok_and(|ts| ts >= day_start && ts <= day_end)
                    })
                    .collect();

                if same_day.len() >= 2 {
                    let candidates = same_day
                        .into_iter()
                        .map(|entry| AmbiguousDateCandidate {
                            commit_hash: entry.commit_hash.clone(),
                            timestamp_utc: entry.authored_at.clone(),
                            message_subject: entry.message_subject.clone(),
                        })
                        .collect();
                    return Err(CoreError::AmbiguousDate {
                        path: normalized_path.to_owned(),
                        date: trimmed.to_owned(),
                        candidates,
                    });
                }

                let selected = if same_day.len() == 1 {
                    same_day[0]
                } else {
                    find_latest_entry_at_or_before(&history.entries, day_end).ok_or_else(|| {
                        path_not_found_with_hint(normalized_path, trimmed, earliest_date)
                    })?
                };

                if selected.change_type == ChangeType::Del {
                    return Err(path_not_found_with_hint(
                        normalized_path,
                        trimmed,
                        earliest_date,
                    ));
                }

                Ok(ResolvedRestorePoint {
                    file_id: history.file_id,
                    requested_path: normalized_path.to_owned(),
                    current_path: history.resolved_current_path,
                    historical_path: selected.path_at_commit.clone(),
                    target_commit_hash: selected.commit_hash.clone(),
                    target_spec: trimmed.to_owned(),
                    is_deleted_in_head: history.is_deleted,
                })
            } else {
                let target_unix = parse_iso8601_to_unix_seconds(trimmed, false)?;
                let selected = find_latest_entry_at_or_before(&history.entries, target_unix)
                    .ok_or_else(|| {
                        path_not_found_with_hint(normalized_path, trimmed, earliest_date)
                    })?;

                if selected.change_type == ChangeType::Del {
                    return Err(path_not_found_with_hint(
                        normalized_path,
                        trimmed,
                        earliest_date,
                    ));
                }

                Ok(ResolvedRestorePoint {
                    file_id: history.file_id,
                    requested_path: normalized_path.to_owned(),
                    current_path: history.resolved_current_path,
                    historical_path: selected.path_at_commit.clone(),
                    target_commit_hash: selected.commit_hash.clone(),
                    target_spec: trimmed.to_owned(),
                    is_deleted_in_head: history.is_deleted,
                })
            }
        }
    }
}

/// Resolves a commit hash (full or prefix `7..=40`) against SQLite index and verifies it exists in `git2`.
pub fn resolve_git_commit_oid(
    repo: &Repository,
    conn: &Connection,
    repo_id: &str,
    normalized_hash: &str,
) -> Result<String, CoreError> {
    if let Ok(full_hash) = resolve_commit_hash_strict(conn, repo_id, normalized_hash) {
        return Ok(full_hash);
    }

    // Fallback to libgit2 object prefix lookup in case caller gave a short hash of a valid commit,
    // while still requiring the commit to exist in SQLite index.
    let obj = repo
        .revparse_single(normalized_hash)
        .map_err(|_| CoreError::CommitNotFound {
            hash: normalized_hash.to_owned(),
        })?;
    let commit = obj.into_commit().map_err(|_| CoreError::CommitNotFound {
        hash: normalized_hash.to_owned(),
    })?;
    let full = commit.id().to_string();
    resolve_commit_hash_strict(conn, repo_id, &full)
}

/// Looks up the current active path in `files` for a given `file_id`, if any.
pub fn current_path_for_file_id(
    conn: &Connection,
    repo_id: &str,
    file_id: &str,
) -> Result<Option<(String, bool)>, CoreError> {
    conn.query_row(
        "SELECT current_path, is_deleted FROM files WHERE repo_id = ?1 AND file_id = ?2;",
        params![repo_id, file_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0)),
    )
    .optional()
    .map_err(|err| CoreError::IoError {
        operation: "current_path_for_file_id".to_owned(),
        message: err.to_string(),
    })
}

fn find_latest_entry_at_or_before(
    entries_desc: &[FileHistoryEntry],
    target_unix: i64,
) -> Option<&FileHistoryEntry> {
    entries_desc.iter().find(|entry| {
        parse_iso8601_to_unix_seconds(&entry.authored_at, false).is_ok_and(|ts| ts <= target_unix)
    })
}

fn resolve_path_at_commit(
    _conn: &Connection,
    _file_id: &str,
    entries_desc: &[FileHistoryEntry],
    commit: &Commit<'_>,
    current_path: &str,
    requested_path: &str,
    earliest_date: Option<&str>,
) -> Result<String, CoreError> {
    let commit_hash = commit.id().to_string();
    let tree = commit.tree().map_err(|err| CoreError::GitError {
        code: err.raw_code(),
        klass: err.raw_class(),
        message: err.message().to_owned(),
    })?;

    // 1. Exact lineage entry on that exact commit.
    if let Some(entry) = entries_desc.iter().find(|e| e.commit_hash == commit_hash) {
        if entry.change_type == ChangeType::Del {
            return Err(path_not_found_with_hint(
                requested_path,
                &commit_hash,
                earliest_date,
            ));
        }
        if tree_contains_path(&tree, &entry.path_at_commit) {
            return Ok(entry.path_at_commit.clone());
        }
    }

    // 2. Any path recorded in the file's lineage (newest-first) that exists in the target commit tree.
    let mut candidate_paths: Vec<String> = Vec::new();
    for entry in entries_desc {
        if !candidate_paths.contains(&entry.path_at_commit) {
            candidate_paths.push(entry.path_at_commit.clone());
        }
        if let Some(ref old_path) = entry.old_path_at_commit {
            if !candidate_paths.contains(old_path) {
                candidate_paths.push(old_path.clone());
            }
        }
    }
    if !candidate_paths.iter().any(|p| p == current_path) {
        candidate_paths.push(current_path.to_owned());
    }
    if !candidate_paths.iter().any(|p| p == requested_path) {
        candidate_paths.push(requested_path.to_owned());
    }

    // Prefer the path active in the most recent lineage commit <= target commit timestamp.
    let target_unix = commit.time().seconds();
    if let Some(latest_before) = find_latest_entry_at_or_before(entries_desc, target_unix) {
        if latest_before.change_type != ChangeType::Del
            && tree_contains_path(&tree, &latest_before.path_at_commit)
        {
            return Ok(latest_before.path_at_commit.clone());
        }
    }

    for candidate in candidate_paths {
        if tree_contains_path(&tree, &candidate) {
            return Ok(candidate);
        }
    }

    Err(path_not_found_with_hint(
        requested_path,
        &commit_hash,
        earliest_date,
    ))
}

fn tree_contains_path(tree: &git2::Tree<'_>, rel_path: &str) -> bool {
    tree.get_path(std::path::Path::new(rel_path))
        .is_ok_and(|entry| entry.kind() == Some(git2::ObjectType::Blob))
}

fn path_not_found_with_hint(
    requested_path: &str,
    target_spec: &str,
    earliest_date: Option<&str>,
) -> CoreError {
    let hint = match earliest_date {
        Some(earliest) => format!(
            "{requested_path} (no existía en '{target_spec}'; primera aparición indexada: {earliest})"
        ),
        None => format!("{requested_path} (no existía en '{target_spec}')"),
    };
    CoreError::PathNotFound { path: hint }
}

#[cfg(test)]
mod tests {
    use super::parse_restore_target;
    use crate::model::RestoreTarget;

    #[test]
    fn parses_commit_date_only_and_rfc3339_targets() {
        assert_eq!(
            parse_restore_target("ABCDEF0").expect("short hash"),
            RestoreTarget::Commit {
                hash: "abcdef0".to_owned()
            }
        );
        assert_eq!(
            parse_restore_target("2026-03-01").expect("date only"),
            RestoreTarget::Date {
                value: "2026-03-01".to_owned()
            }
        );
        assert_eq!(
            parse_restore_target("2026-03-01T10:00:00Z").expect("rfc3339"),
            RestoreTarget::Date {
                value: "2026-03-01T10:00:00Z".to_owned()
            }
        );
        assert!(parse_restore_target("").is_err());
        assert!(parse_restore_target("2026-02-30").is_err());
        assert!(parse_restore_target("not-a-hash").is_err());
    }
}
