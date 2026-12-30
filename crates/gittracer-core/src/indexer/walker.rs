use std::collections::BTreeMap;
use std::path::Path;

use git2::{Commit, Delta, DiffFindOptions, DiffOptions, ErrorCode, Oid, Repository, Sort};

use crate::db::{CommitFileWriteRecord, CommitWriteRecord};
use crate::error::CoreError;
use crate::indexer::diff_summary::{extract_delta_diff_summary, DeltaSummaryRequest};
use crate::model::{DiffSummaryLimits, IndexState, StaleReason};
use crate::normalize::normalize_repo_relative_path;
use crate::repo::map_git_error;
use crate::time_utc::format_unix_seconds_utc;

/// Default similarity percentage passed to `git2::DiffFindOptions::rename_threshold`.
pub const DEFAULT_RENAME_THRESHOLD: u16 = 50;

/// Read-only ancestry evaluation between `last_indexed_commit` and the repository `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AncestryEvaluation {
    pub index_state: IndexState,
    pub stale_reason: Option<StaleReason>,
    pub head_hash: Option<String>,
}

/// Evaluates whether the persisted `last_indexed_commit` is up to date (`Indexed`),
/// strictly behind (`Behind`), or diverged/missing (`Stale`) using `git2` only.
pub fn evaluate_index_ancestry(
    repo: &Repository,
    git_dir: &Path,
    last_indexed_commit: Option<&str>,
    has_completed_job: bool,
) -> Result<AncestryEvaluation, CoreError> {
    let head_hash = read_head_oid_if_born(repo, git_dir)?;

    match (head_hash.as_deref(), last_indexed_commit) {
        (None, None) => Ok(AncestryEvaluation {
            index_state: if has_completed_job {
                IndexState::Indexed
            } else {
                IndexState::Behind
            },
            stale_reason: None,
            head_hash: None,
        }),
        (None, Some(_)) => Ok(AncestryEvaluation {
            index_state: IndexState::Stale,
            stale_reason: Some(StaleReason::UnbornHeadMismatch),
            head_hash: None,
        }),
        (Some(head_hex), None) => Ok(AncestryEvaluation {
            index_state: IndexState::Behind,
            stale_reason: None,
            head_hash: Some(head_hex.to_owned()),
        }),
        (Some(head_hex), Some(last_hex)) => {
            if head_hex == last_hex {
                return Ok(AncestryEvaluation {
                    index_state: IndexState::Indexed,
                    stale_reason: None,
                    head_hash: Some(head_hex.to_owned()),
                });
            }

            let head_oid = Oid::from_str(head_hex)
                .map_err(|err| map_git_error(&err, git_dir, "parse_head_oid"))?;
            let Ok(last_oid) = Oid::from_str(last_hex) else {
                return Ok(AncestryEvaluation {
                    index_state: IndexState::Stale,
                    stale_reason: Some(StaleReason::LastCommitMissing),
                    head_hash: Some(head_hex.to_owned()),
                });
            };

            match repo.find_commit(last_oid) {
                Ok(_) => {}
                Err(err) if err.code() == ErrorCode::NotFound => {
                    return Ok(AncestryEvaluation {
                        index_state: IndexState::Stale,
                        stale_reason: Some(StaleReason::LastCommitMissing),
                        head_hash: Some(head_hex.to_owned()),
                    });
                }
                Err(err) => return Err(map_git_error(&err, git_dir, "lookup_last_indexed_commit")),
            }

            let is_descendant = repo
                .graph_descendant_of(head_oid, last_oid)
                .map_err(|err| map_git_error(&err, git_dir, "check_graph_descendant"))?;

            if is_descendant {
                Ok(AncestryEvaluation {
                    index_state: IndexState::Behind,
                    stale_reason: None,
                    head_hash: Some(head_hex.to_owned()),
                })
            } else {
                Ok(AncestryEvaluation {
                    index_state: IndexState::Stale,
                    stale_reason: Some(StaleReason::HistoryDivergedOrRewritten),
                    head_hash: Some(head_hex.to_owned()),
                })
            }
        }
    }
}

/// Collects the ordered list of commit OIDs reachable from `HEAD` (`hide_base` excluded if provided).
/// Returns `(ordered_oids, target_head_hash)`.
pub fn collect_walk_oids(
    repo: &Repository,
    git_dir: &Path,
    hide_base: Option<&str>,
) -> Result<(Vec<Oid>, Option<String>), CoreError> {
    let Some(head_hex) = read_head_oid_if_born(repo, git_dir)? else {
        return Ok((Vec::new(), None));
    };

    if let Some(base_hex) = hide_base {
        if base_hex == head_hex {
            return Ok((Vec::new(), Some(head_hex)));
        }
    }

    let mut revwalk = repo
        .revwalk()
        .map_err(|err| map_git_error(&err, git_dir, "create_revwalk"))?;
    revwalk
        .set_sorting(Sort::TOPOLOGICAL | Sort::TIME | Sort::REVERSE)
        .map_err(|err| map_git_error(&err, git_dir, "sort_revwalk"))?;
    revwalk
        .push_head()
        .map_err(|err| map_git_error(&err, git_dir, "push_head_revwalk"))?;

    if let Some(base_hex) = hide_base {
        let base_oid = Oid::from_str(base_hex)
            .map_err(|err| map_git_error(&err, git_dir, "parse_hide_oid"))?;
        revwalk
            .hide(base_oid)
            .map_err(|err| map_git_error(&err, git_dir, "hide_last_indexed_oid"))?;
    }

    let mut oids = Vec::new();
    for step in revwalk {
        let oid = step.map_err(|err| map_git_error(&err, git_dir, "step_revwalk"))?;
        oids.push(oid);
    }

    Ok((oids, Some(head_hex)))
}

/// Extracts metadata and normalized file changes for a single commit via `git2` (without shell-out).
/// Multi-parent merge commits diff against their first parent (`parents[0]`).
pub fn extract_commit_record(
    repo: &Repository,
    git_dir: &Path,
    oid: Oid,
) -> Result<CommitWriteRecord, CoreError> {
    let commit = repo
        .find_commit(oid)
        .map_err(|err| map_git_error(&err, git_dir, "find_commit"))?;

    let hash = commit.id().to_string();
    let author = commit.author();
    let author_name = String::from_utf8_lossy(author.name_bytes()).into_owned();
    let author_email = String::from_utf8_lossy(author.email_bytes()).into_owned();
    let authored_at_utc = format_unix_seconds_utc(commit.time().seconds());

    let raw_message = String::from_utf8_lossy(commit.message_bytes()).into_owned();
    let (message_subject, message_body) = split_commit_message(&raw_message);

    let parent_count = commit.parent_count();
    let is_merge = parent_count >= 2;
    let mut parent_hashes = Vec::with_capacity(parent_count);
    for idx in 0..parent_count {
        let parent_id = commit
            .parent_id(idx)
            .map_err(|err| map_git_error(&err, git_dir, "read_commit_parent_id"))?;
        parent_hashes.push(parent_id.to_string());
    }

    let files = extract_commit_files(repo, git_dir, &commit)?;

    Ok(CommitWriteRecord {
        hash,
        author_name,
        author_email,
        authored_at_utc,
        message_subject,
        message_body,
        parent_hashes,
        is_merge,
        files,
    })
}

fn extract_commit_files(
    repo: &Repository,
    git_dir: &Path,
    commit: &Commit<'_>,
) -> Result<Vec<CommitFileWriteRecord>, CoreError> {
    let commit_tree = commit
        .tree()
        .map_err(|err| map_git_error(&err, git_dir, "read_commit_tree"))?;

    let parent_tree = if commit.parent_count() == 0 {
        None
    } else {
        let first_parent = commit
            .parent(0)
            .map_err(|err| map_git_error(&err, git_dir, "read_first_parent"))?;
        Some(
            first_parent
                .tree()
                .map_err(|err| map_git_error(&err, git_dir, "read_first_parent_tree"))?,
        )
    };

    let mut diff_opts = DiffOptions::new();
    diff_opts.include_typechange(true).ignore_submodules(true);

    let mut diff = repo
        .diff_tree_to_tree(
            parent_tree.as_ref(),
            Some(&commit_tree),
            Some(&mut diff_opts),
        )
        .map_err(|err| map_git_error(&err, git_dir, "diff_tree_to_tree"))?;

    if parent_tree.is_some() {
        let mut find_opts = DiffFindOptions::new();
        find_opts
            .renames(true)
            .copies(false)
            .rename_threshold(DEFAULT_RENAME_THRESHOLD)
            .renames_from_rewrites(true);
        diff.find_similar(Some(&mut find_opts))
            .map_err(|err| map_git_error(&err, git_dir, "find_similar_renames"))?;
    }

    let limits = DiffSummaryLimits::mvp_defaults();
    let mut remaining_commit_bytes = limits.max_bytes_per_commit;
    let mut by_path: BTreeMap<String, CommitFileWriteRecord> = BTreeMap::new();
    for (delta_index, delta) in diff.deltas().enumerate() {
        let status = delta.status();
        let change_type = match status {
            Delta::Added | Delta::Copied => "add",
            Delta::Modified | Delta::Typechange => "mod",
            Delta::Deleted => "del",
            Delta::Renamed => "rename",
            Delta::Untracked
            | Delta::Ignored
            | Delta::Unreadable
            | Delta::Conflicted
            | Delta::Unmodified => {
                continue;
            }
        };

        let raw_bytes = if status == Delta::Deleted {
            delta
                .old_file()
                .path_bytes()
                .or_else(|| delta.new_file().path_bytes())
        } else {
            delta
                .new_file()
                .path_bytes()
                .or_else(|| delta.old_file().path_bytes())
        };

        let Some(bytes) = raw_bytes else {
            continue;
        };
        let raw_str = String::from_utf8_lossy(bytes);
        let normalized_path = normalize_repo_relative_path(&raw_str)?;

        let old_path = if status == Delta::Renamed {
            match delta.old_file().path_bytes() {
                Some(old_bytes) => {
                    let old_raw = String::from_utf8_lossy(old_bytes);
                    Some(normalize_repo_relative_path(&old_raw)?)
                }
                None => None,
            }
        } else {
            None
        };

        let (summary, consumed) = extract_delta_diff_summary(
            &diff,
            &DeltaSummaryRequest {
                delta_index,
                delta: &delta,
                change_type,
                path: &normalized_path,
                old_path: old_path.as_deref(),
                remaining_commit_bytes,
                limits,
            },
        );
        remaining_commit_bytes = remaining_commit_bytes.saturating_sub(consumed);
        let diff_summary = if summary.is_empty() {
            None
        } else {
            Some(summary)
        };

        by_path.insert(
            normalized_path.clone(),
            CommitFileWriteRecord {
                path: normalized_path,
                old_path,
                change_type,
                diff_summary,
            },
        );
    }

    Ok(by_path.into_values().collect())
}

fn read_head_oid_if_born(repo: &Repository, git_dir: &Path) -> Result<Option<String>, CoreError> {
    match repo.head() {
        Ok(reference) => {
            let obj = reference
                .peel(git2::ObjectType::Commit)
                .map_err(|err| map_git_error(&err, git_dir, "peel_head_commit"))?;
            let commit = obj.into_commit().map_err(|_| CoreError::GitError {
                code: -1,
                klass: 0,
                message: "La referencia HEAD no apunta a un objeto commit válido.".to_owned(),
            })?;
            Ok(Some(commit.id().to_string()))
        }
        Err(err) if err.code() == ErrorCode::UnbornBranch => Ok(None),
        Err(err) => Err(map_git_error(&err, git_dir, "read_head")),
    }
}

fn split_commit_message(raw: &str) -> (String, String) {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim_end_matches('\n');
    let mut lines = trimmed.splitn(2, '\n');
    let subject = lines.next().unwrap_or_default().trim().to_owned();
    let body = lines
        .next()
        .map(|rest| rest.trim_start_matches('\n').trim_end().to_owned())
        .unwrap_or_default();
    (subject, body)
}
