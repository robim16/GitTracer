pub mod apply;
pub mod commit_msg;
pub mod diff_engine;
pub mod resolve;
pub mod warnings;

use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use git2::{Oid, Tree};
use sha2::{Digest, Sha256};

use crate::data_dir::resolve_index_db_path;
use crate::db::open_read_write_and_migrate;
use crate::db::preview_repo::{insert_pending_preview, StoredPendingPreview};
use crate::db::queries::query_commit_summary;
use crate::error::CoreError;
use crate::model::{
    ApplyOptions, ApplyResult, DiffPreview, DiffPreviewStats, FileDiff, FileTargetSnapshot,
    OperationKind, PreviewSnapshot, PreviewStatus, PreviewWarning, RestoreTarget,
    DEFAULT_PREVIEW_TTL_SECONDS,
};
use crate::mutation::apply::execute_apply;
use crate::mutation::diff_engine::{
    compute_reverse_patch_in_memory, compute_unified_diff, read_tree_blob, ReversePatchOutcome,
};
use crate::mutation::resolve::{
    current_path_for_file_id, resolve_git_commit_oid, resolve_restore_point,
};
use crate::mutation::warnings::{
    conflict_detected_warning, dirty_worktree_warning, no_changes_warning, related_tests_warning,
    rename_detected_warning,
};
use crate::normalize::{host_path_to_string, normalize_repo_relative_path, validate_commit_hash};
use crate::repo::{discover_non_bare_repo, map_git_error, read_head_state, read_worktree_summary};
use crate::time_utc::{format_unix_seconds_utc, now_utc_iso8601, parse_iso8601_to_unix_seconds};
use crate::version::CORE_API_VERSION;

static PREVIEW_NONCE: AtomicU64 = AtomicU64::new(1);

/// Generates a strictly read-only [`DiffPreview`] for restoring `file_path` to `target`
/// (`commit` or `date`), following rename lineage (`file_id`).
///
/// Never mutates the working tree, Git index, or references.
pub fn preview_restore_file(
    repo_path: &Path,
    file_path: &str,
    target: &RestoreTarget,
) -> Result<DiffPreview, CoreError> {
    preview_restore_file_with_clock(
        repo_path,
        file_path,
        target,
        &now_utc_iso8601(),
        DEFAULT_PREVIEW_TTL_SECONDS,
    )
}

/// Deterministic-clock variant of [`preview_restore_file`] for contract and expiration tests.
pub fn preview_restore_file_with_clock(
    repo_path: &Path,
    file_path: &str,
    target: &RestoreTarget,
    now_utc: &str,
    ttl_seconds: i64,
) -> Result<DiffPreview, CoreError> {
    let normalized_path = normalize_repo_relative_path(file_path)?;
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    if !db_path.is_file() {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    }

    let (conn, schema_version) = open_read_write_and_migrate(&db_path, false)?;
    let head_state = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let head_commit_hash = head_state
        .head_commit
        .as_ref()
        .map(|h| h.hash.clone())
        .ok_or_else(|| CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        })?;

    let resolved = resolve_restore_point(
        &discovered.repo,
        &conn,
        &discovered.repo_id,
        schema_version,
        &normalized_path,
        target,
    )?;

    let head_oid = Oid::from_str(&head_commit_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_head_oid"))?;
    let head_tree = discovered
        .repo
        .find_commit(head_oid)
        .and_then(|c| c.tree())
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_head_tree"))?;

    let target_oid = Oid::from_str(&resolved.target_commit_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_target_oid"))?;
    let target_tree = discovered
        .repo
        .find_commit(target_oid)
        .and_then(|c| c.tree())
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_target_tree"))?;

    let hist_blob = read_tree_blob(&discovered.repo, &target_tree, &resolved.historical_path)?
        .ok_or_else(|| CoreError::PathNotFound {
            path: format!(
                "{} (blob ausente en {})",
                resolved.historical_path, resolved.target_commit_hash
            ),
        })?;

    let head_blob = read_tree_blob(&discovered.repo, &head_tree, &resolved.current_path)?;
    let diff = compute_unified_diff(
        &discovered.repo,
        &resolved.current_path,
        head_blob.as_ref().map(|b| b.content.as_slice()),
        Some(hist_blob.content.as_slice()),
    )?;

    let mut warnings: Vec<PreviewWarning> = Vec::new();
    let mut renames: Vec<(String, String)> = Vec::new();
    if resolved.historical_path != resolved.current_path {
        renames.push((
            resolved.historical_path.clone(),
            resolved.current_path.clone(),
        ));
    }
    if let Some(w) = rename_detected_warning(&renames) {
        warnings.push(w);
    }

    let target_paths_vec = vec![resolved.current_path.clone()];
    let target_paths_set: HashSet<String> = target_paths_vec.iter().cloned().collect();
    let worktree = read_worktree_summary(&discovered.repo, &discovered.canonical_root)?;
    if let Some(w) = dirty_worktree_warning(&worktree, &target_paths_set) {
        warnings.push(w);
    }
    if let Some(w) = related_tests_warning(
        &conn,
        &discovered.repo_id,
        &target_paths_vec,
        std::slice::from_ref(&resolved.file_id),
    )? {
        warnings.push(w);
    }
    if diff.additions == 0 && diff.deletions == 0 && diff.unified_diff.is_empty() {
        warnings.push(no_changes_warning(&target_paths_vec));
    }

    let file_diff = FileDiff {
        requested_path: resolved.requested_path.clone(),
        historical_path: (resolved.historical_path != resolved.current_path)
            .then_some(resolved.historical_path.clone()),
        current_path: resolved.current_path.clone(),
        file_id: resolved.file_id.clone(),
        additions: diff.additions,
        deletions: diff.deletions,
        unified_diff: diff.unified_diff,
        has_conflict: false,
        is_deleted_after: false,
    };

    let snapshot = PreviewSnapshot {
        head_commit_hash: head_commit_hash.clone(),
        target_commit_hash: resolved.target_commit_hash.clone(),
        target_spec: resolved.target_spec.clone(),
        files: vec![FileTargetSnapshot {
            requested_path: resolved.requested_path,
            historical_path: Some(resolved.historical_path),
            current_path: resolved.current_path,
            file_id: resolved.file_id,
            head_blob_oid: head_blob.map(|b| b.oid.to_string()),
            target_blob_oid: Some(hist_blob.oid.to_string()),
            has_conflict: false,
        }],
    };

    persist_and_return_preview(
        &conn,
        &discovered.repo_id,
        OperationKind::Restore,
        head_commit_hash,
        resolved.target_commit_hash,
        resolved.target_spec,
        vec![file_diff],
        warnings,
        snapshot,
        now_utc,
        ttl_seconds,
    )
}

/// Generates a strictly read-only [`DiffPreview`] for partially reverting `commit_hash`
/// scoped exclusively to `paths`.
///
/// Never mutates the working tree, Git index, or references.
pub fn preview_partial_revert(
    repo_path: &Path,
    commit_hash: &str,
    paths: &[String],
) -> Result<DiffPreview, CoreError> {
    preview_partial_revert_with_clock(
        repo_path,
        commit_hash,
        paths,
        &now_utc_iso8601(),
        DEFAULT_PREVIEW_TTL_SECONDS,
    )
}

/// Deterministic-clock variant of [`preview_partial_revert`] for contract and expiration tests.
pub fn preview_partial_revert_with_clock(
    repo_path: &Path,
    commit_hash: &str,
    paths: &[String],
    now_utc: &str,
    ttl_seconds: i64,
) -> Result<DiffPreview, CoreError> {
    let normalized_hash = validate_commit_hash(commit_hash)?;
    let normalized_paths = normalize_and_dedup_paths(paths)?;

    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    if !db_path.is_file() {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    }

    let (conn, schema_version) = open_read_write_and_migrate(&db_path, false)?;
    let head_state = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let head_commit_hash = head_state
        .head_commit
        .as_ref()
        .map(|h| h.hash.clone())
        .ok_or_else(|| CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        })?;

    let full_commit_hash = resolve_git_commit_oid(
        &discovered.repo,
        &conn,
        &discovered.repo_id,
        &normalized_hash,
    )?;
    let commit_summary = query_commit_summary(
        &conn,
        &discovered.repo_id,
        schema_version,
        &full_commit_hash,
    )?;

    let head_oid = Oid::from_str(&head_commit_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_head_oid"))?;
    let head_tree = discovered
        .repo
        .find_commit(head_oid)
        .and_then(|c| c.tree())
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_head_tree"))?;

    let target_oid = Oid::from_str(&full_commit_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_target_oid"))?;
    let target_commit = discovered
        .repo
        .find_commit(target_oid)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "find_target_commit"))?;
    let target_tree = target_commit
        .tree()
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_target_tree"))?;

    let parent_tree_opt: Option<Tree<'_>> = if target_commit.parent_count() > 0 {
        Some(
            target_commit
                .parent(0)
                .map_err(|err| {
                    map_git_error(&err, &discovered.canonical_root, "find_parent_commit")
                })?
                .tree()
                .map_err(|err| {
                    map_git_error(&err, &discovered.canonical_root, "load_parent_tree")
                })?,
        )
    } else {
        None
    };

    let mut file_diffs: Vec<FileDiff> = Vec::with_capacity(normalized_paths.len());
    let mut snapshot_files: Vec<FileTargetSnapshot> = Vec::with_capacity(normalized_paths.len());
    let mut renames: Vec<(String, String)> = Vec::new();
    let mut conflict_paths: Vec<String> = Vec::new();
    let mut target_paths_vec: Vec<String> = Vec::new();
    let mut target_file_ids: Vec<String> = Vec::new();
    let mut seen_file_ids: HashSet<String> = HashSet::new();

    for req_path in normalized_paths {
        // Match requested path against commit's path_at_commit, old_path_at_commit, or current path in HEAD via file_id.
        let mut matched_cf = None;
        for cf in &commit_summary.files {
            if cf.path_at_commit == req_path || cf.old_path_at_commit.as_deref() == Some(&req_path)
            {
                matched_cf = Some(cf);
                break;
            }
            if let Some((cur, _)) =
                current_path_for_file_id(&conn, &discovered.repo_id, &cf.file_id)?
            {
                if cur == req_path {
                    matched_cf = Some(cf);
                    break;
                }
            }
        }

        let cf = matched_cf.ok_or_else(|| CoreError::PathNotFound {
            path: format!(
                "{req_path} (no fue modificado por el commit {})",
                &full_commit_hash[..7.min(full_commit_hash.len())]
            ),
        })?;

        if !seen_file_ids.insert(cf.file_id.clone()) {
            continue;
        }

        let current_path = current_path_for_file_id(&conn, &discovered.repo_id, &cf.file_id)?
            .map(|(p, _)| p)
            .unwrap_or_else(|| cf.path_at_commit.clone());

        if cf.path_at_commit != current_path {
            renames.push((cf.path_at_commit.clone(), current_path.clone()));
        } else if let Some(ref old_p) = cf.old_path_at_commit {
            if old_p != &current_path {
                renames.push((old_p.clone(), current_path.clone()));
            }
        }

        let old_path_at_commit = cf
            .old_path_at_commit
            .as_deref()
            .unwrap_or(cf.path_at_commit.as_str());

        let parent_blob = match parent_tree_opt.as_ref() {
            Some(tree) => read_tree_blob(&discovered.repo, tree, old_path_at_commit)?,
            None => None,
        };
        let commit_blob = read_tree_blob(&discovered.repo, &target_tree, &cf.path_at_commit)?;
        let head_blob = read_tree_blob(&discovered.repo, &head_tree, &current_path)?;

        let outcome = compute_reverse_patch_in_memory(
            &discovered.repo,
            &current_path,
            parent_blob.as_ref().map(|b| b.content.as_slice()),
            commit_blob.as_ref().map(|b| b.content.as_slice()),
            head_blob.as_ref().map(|b| b.content.as_slice()),
        )?;

        let (has_conflict, is_deleted_after, diff) = match outcome {
            ReversePatchOutcome::Clean(new_bytes) => {
                let d = compute_unified_diff(
                    &discovered.repo,
                    &current_path,
                    head_blob.as_ref().map(|b| b.content.as_slice()),
                    new_bytes.as_deref(),
                )?;
                (false, new_bytes.is_none(), d)
            }
            ReversePatchOutcome::Conflict => {
                conflict_paths.push(current_path.clone());
                let empty_diff = crate::mutation::diff_engine::ComputedFileDiff {
                    additions: 0,
                    deletions: 0,
                    unified_diff: String::new(),
                };
                (true, false, empty_diff)
            }
        };

        target_paths_vec.push(current_path.clone());
        target_file_ids.push(cf.file_id.clone());

        file_diffs.push(FileDiff {
            requested_path: req_path.clone(),
            historical_path: (cf.path_at_commit != current_path)
                .then_some(cf.path_at_commit.clone()),
            current_path: current_path.clone(),
            file_id: cf.file_id.clone(),
            additions: diff.additions,
            deletions: diff.deletions,
            unified_diff: diff.unified_diff,
            has_conflict,
            is_deleted_after,
        });

        snapshot_files.push(FileTargetSnapshot {
            requested_path: req_path,
            historical_path: Some(cf.path_at_commit.clone()),
            current_path,
            file_id: cf.file_id.clone(),
            head_blob_oid: head_blob.map(|b| b.oid.to_string()),
            target_blob_oid: None,
            has_conflict,
        });
    }

    let mut warnings: Vec<PreviewWarning> = Vec::new();
    if let Some(w) = rename_detected_warning(&renames) {
        warnings.push(w);
    }
    let target_paths_set: HashSet<String> = target_paths_vec.iter().cloned().collect();
    let worktree = read_worktree_summary(&discovered.repo, &discovered.canonical_root)?;
    if let Some(w) = dirty_worktree_warning(&worktree, &target_paths_set) {
        warnings.push(w);
    }
    if let Some(w) = related_tests_warning(
        &conn,
        &discovered.repo_id,
        &target_paths_vec,
        &target_file_ids,
    )? {
        warnings.push(w);
    }
    if let Some(w) = conflict_detected_warning(&conflict_paths) {
        warnings.push(w);
    }
    let total_changes: usize = file_diffs.iter().map(|f| f.additions + f.deletions).sum();
    if total_changes == 0 && conflict_paths.is_empty() {
        warnings.push(no_changes_warning(&target_paths_vec));
    }

    let short_target: String = full_commit_hash.chars().take(7).collect();
    let snapshot = PreviewSnapshot {
        head_commit_hash: head_commit_hash.clone(),
        target_commit_hash: full_commit_hash.clone(),
        target_spec: short_target.clone(),
        files: snapshot_files,
    };

    persist_and_return_preview(
        &conn,
        &discovered.repo_id,
        OperationKind::PartialRevert,
        head_commit_hash,
        full_commit_hash,
        short_target,
        file_diffs,
        warnings,
        snapshot,
        now_utc,
        ttl_seconds,
    )
}

/// Applies a previously generated [`OperationKind::Restore`] preview after revalidating with `git2`.
pub fn apply_restore(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
) -> Result<ApplyResult, CoreError> {
    apply_restore_with_clock(repo_path, preview_id, options, &now_utc_iso8601())
}

/// Deterministic-clock variant of [`apply_restore`] for contract and expiration tests.
pub fn apply_restore_with_clock(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
    now_utc: &str,
) -> Result<ApplyResult, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    if !db_path.is_file() {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    }
    let (mut conn, schema_version) = open_read_write_and_migrate(&db_path, false)?;
    execute_apply(
        &discovered,
        &mut conn,
        schema_version,
        OperationKind::Restore,
        preview_id,
        options,
        now_utc,
    )
}

/// Applies a previously generated [`OperationKind::PartialRevert`] preview after revalidating with `git2`.
pub fn apply_partial_revert(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
) -> Result<ApplyResult, CoreError> {
    apply_partial_revert_with_clock(repo_path, preview_id, options, &now_utc_iso8601())
}

/// Deterministic-clock variant of [`apply_partial_revert`] for contract and expiration tests.
pub fn apply_partial_revert_with_clock(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
    now_utc: &str,
) -> Result<ApplyResult, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    if !db_path.is_file() {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    }
    let (mut conn, schema_version) = open_read_write_and_migrate(&db_path, false)?;
    execute_apply(
        &discovered,
        &mut conn,
        schema_version,
        OperationKind::PartialRevert,
        preview_id,
        options,
        now_utc,
    )
}

fn normalize_and_dedup_paths(raw_paths: &[String]) -> Result<Vec<String>, CoreError> {
    if raw_paths.is_empty() {
        return Err(CoreError::InvalidPath {
            path: String::new(),
            reason: "Debes especificar al menos una ruta en '--paths'.".to_owned(),
        });
    }

    let mut unique: BTreeSet<String> = BTreeSet::new();
    for raw in raw_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        unique.insert(normalize_repo_relative_path(trimmed)?);
    }

    if unique.is_empty() {
        return Err(CoreError::InvalidPath {
            path: String::new(),
            reason: "Debes especificar al menos una ruta válida en '--paths'.".to_owned(),
        });
    }

    Ok(unique.into_iter().collect())
}

#[allow(clippy::too_many_arguments)]
fn persist_and_return_preview(
    conn: &rusqlite::Connection,
    repo_id: &str,
    operation_kind: OperationKind,
    head_commit_hash: String,
    target_commit_hash: String,
    target_spec: String,
    files: Vec<FileDiff>,
    warnings: Vec<PreviewWarning>,
    snapshot: PreviewSnapshot,
    now_utc: &str,
    ttl_seconds: i64,
) -> Result<DiffPreview, CoreError> {
    let created_unix = parse_iso8601_to_unix_seconds(now_utc, false)?;
    let expires_at_utc = format_unix_seconds_utc(created_unix.saturating_add(ttl_seconds));
    let preview_id = derive_preview_id(
        repo_id,
        operation_kind,
        &head_commit_hash,
        &target_commit_hash,
        &files,
        now_utc,
    );

    let stats = DiffPreviewStats {
        files_affected: files.len(),
        additions: files.iter().map(|f| f.additions).sum(),
        deletions: files.iter().map(|f| f.deletions).sum(),
        has_conflicts: files.iter().any(|f| f.has_conflict),
    };

    let preview = DiffPreview {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: repo_id.to_owned(),
        preview_id: preview_id.clone(),
        operation_kind,
        status: PreviewStatus::Pending,
        created_at_utc: now_utc.to_owned(),
        expires_at_utc: expires_at_utc.clone(),
        head_commit_hash: head_commit_hash.clone(),
        target_commit_hash: target_commit_hash.clone(),
        target_spec: target_spec.clone(),
        stats,
        files,
        warnings,
    };

    let snapshot_json = serde_json::to_string(&snapshot).map_err(|err| CoreError::IoError {
        operation: "serialize_preview_snapshot".to_owned(),
        message: err.to_string(),
    })?;
    let preview_json = serde_json::to_string(&preview).map_err(|err| CoreError::IoError {
        operation: "serialize_diff_preview".to_owned(),
        message: err.to_string(),
    })?;

    insert_pending_preview(
        conn,
        &StoredPendingPreview {
            preview_id,
            repo_id: repo_id.to_owned(),
            operation_kind,
            status: PreviewStatus::Pending,
            head_commit_hash,
            target_commit_hash,
            target_spec,
            snapshot_json,
            preview_json,
            created_at_utc: now_utc.to_owned(),
            expires_at_utc,
            consumed_at_utc: None,
        },
    )?;

    Ok(preview)
}

fn derive_preview_id(
    repo_id: &str,
    operation_kind: OperationKind,
    head_commit_hash: &str,
    target_commit_hash: &str,
    files: &[FileDiff],
    created_at_utc: &str,
) -> String {
    let nonce = PREVIEW_NONCE.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let mut hasher = Sha256::new();
    hasher.update(repo_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(operation_kind.as_str().as_bytes());
    hasher.update(b"\0");
    hasher.update(head_commit_hash.as_bytes());
    hasher.update(b"\0");
    hasher.update(target_commit_hash.as_bytes());
    hasher.update(b"\0");
    for f in files {
        hasher.update(f.current_path.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(created_at_utc.as_bytes());
    hasher.update(nonce.to_le_bytes());
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    let digest = hasher.finalize();

    let mut hex = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex.push(hex_nibble(byte >> 4));
        hex.push(hex_nibble(byte & 0x0f));
    }
    format!("prv-{hex}")
}

const fn hex_nibble(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'a' + (nibble - 10)) as char,
        _ => '0',
    }
}
