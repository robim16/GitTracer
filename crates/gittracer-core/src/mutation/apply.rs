use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use git2::{Oid, Repository, Tree};

use crate::db::preview_repo::{get_pending_preview, mark_preview_consumed};
use crate::db::queries::query_commit_summary;
use crate::error::CoreError;
use crate::model::{ApplyOptions, ApplyResult, OperationKind, PreviewSnapshot, PreviewStatus};
use crate::mutation::commit_msg::{format_mutation_commit_message, CommitMessageInput};
use crate::mutation::diff_engine::{
    compute_reverse_patch_in_memory, read_tree_blob, ReversePatchOutcome,
};
use crate::mutation::warnings::{blocking_dirty_paths, has_index_conflicts};
use crate::repo::{map_git_error, read_head_state, read_worktree_summary, DiscoveredRepo};
use crate::time_utc::parse_iso8601_to_unix_seconds;
use crate::version::CORE_API_VERSION;

/// Revalidates a persisted preview directly against `git2` and applies it atomically
/// as a new commit on the current branch or a newly created branch.
pub(crate) fn execute_apply(
    discovered: &DiscoveredRepo,
    conn: &mut rusqlite::Connection,
    schema_version: u32,
    expected_kind: OperationKind,
    preview_id: &str,
    options: &ApplyOptions,
    now_utc: &str,
) -> Result<ApplyResult, CoreError> {
    let stored = get_pending_preview(conn, &discovered.repo_id, preview_id)?.ok_or_else(|| {
        CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: "No se encontró el preview indicado para este repositorio.".to_owned(),
        }
    })?;

    if stored.operation_kind != expected_kind {
        return Err(CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: format!(
                "El preview corresponde a la operación '{}' y no a '{}'.",
                stored.operation_kind.as_str(),
                expected_kind.as_str()
            ),
        });
    }

    if stored.status == PreviewStatus::Consumed {
        return Err(CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: "Este preview_id ya fue consumido previamente.".to_owned(),
        });
    }

    let now_unix = parse_iso8601_to_unix_seconds(now_utc, false)?;
    let expires_unix = parse_iso8601_to_unix_seconds(&stored.expires_at_utc, false)?;
    if now_unix > expires_unix {
        return Err(CoreError::PreviewExpired {
            preview_id: preview_id.to_owned(),
            expires_at_utc: stored.expires_at_utc,
        });
    }

    let snapshot: PreviewSnapshot =
        serde_json::from_str(&stored.snapshot_json).map_err(|err| CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: format!("Snapshot interno inválido: {err}"),
        })?;

    let head_state = read_head_state(&discovered.repo, &discovered.git_dir)?;
    let current_head_hash = head_state
        .head_commit
        .as_ref()
        .map(|h| h.hash.clone())
        .ok_or_else(|| CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: "El repositorio no tiene un commit HEAD válido.".to_owned(),
        })?;

    if current_head_hash != snapshot.head_commit_hash {
        return Err(CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: format!(
                "HEAD avanzó desde el preview (esperado: {}, actual: {}). Genera un nuevo preview.",
                &snapshot.head_commit_hash[..7.min(snapshot.head_commit_hash.len())],
                &current_head_hash[..7.min(current_head_hash.len())]
            ),
        });
    }

    // Validate create_branch does not exist yet.
    let target_branch_name = options
        .create_branch
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    if let Some(branch_name) = target_branch_name {
        if discovered
            .repo
            .find_branch(branch_name, git2::BranchType::Local)
            .is_ok()
        {
            return Err(CoreError::ApplyRejected {
                preview_id: preview_id.to_owned(),
                reason: format!("La rama '{branch_name}' ya existe."),
            });
        }
        let ref_name = format!("refs/heads/{branch_name}");
        if !git2::Reference::is_valid_name(&ref_name) {
            return Err(CoreError::ApplyRejected {
                preview_id: preview_id.to_owned(),
                reason: format!("El nombre de rama '{branch_name}' no es válido para Git."),
            });
        }
    }

    let target_paths_set: HashSet<String> = snapshot
        .files
        .iter()
        .map(|f| f.current_path.clone())
        .collect();

    let worktree = read_worktree_summary(&discovered.repo, &discovered.canonical_root)?;
    if has_index_conflicts(&worktree.entries) {
        return Err(CoreError::DirtyWorktree {
            paths: worktree.entries.into_iter().map(|e| e.path).collect(),
            reason: "Existen conflictos sin resolver en el índice Git.".to_owned(),
        });
    }

    let blocked = blocking_dirty_paths(&worktree, &target_paths_set);
    if !blocked.is_empty() {
        return Err(CoreError::DirtyWorktree {
            paths: blocked,
            reason: "Las rutas objetivo tienen cambios locales sin commitear. No se realiza stash silencioso.".to_owned(),
        });
    }

    let head_oid = Oid::from_str(&current_head_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_head_oid"))?;
    let head_commit = discovered
        .repo
        .find_commit(head_oid)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "find_head_commit"))?;
    let head_tree = head_commit
        .tree()
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_head_tree"))?;

    // Revalidate every target blob and recompute desired result directly from git2.
    let mut updates: Vec<(String, Option<Vec<u8>>)> = Vec::with_capacity(snapshot.files.len());
    let mut rename_notes: Vec<(String, String)> = Vec::new();
    let mut applied_paths: Vec<String> = Vec::new();
    let mut has_effective_change = false;

    let target_commit_oid = Oid::from_str(&snapshot.target_commit_hash)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "parse_target_oid"))?;
    let target_commit = discovered
        .repo
        .find_commit(target_commit_oid)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "find_target_commit"))?;
    let target_tree = target_commit
        .tree()
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "load_target_tree"))?;

    let parent_tree_opt: Option<Tree<'_>> = if expected_kind == OperationKind::PartialRevert {
        if target_commit.parent_count() > 0 {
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
        }
    } else {
        None
    };

    let commit_meta_opt = if expected_kind == OperationKind::PartialRevert {
        Some(query_commit_summary(
            conn,
            &discovered.repo_id,
            schema_version,
            &snapshot.target_commit_hash,
        )?)
    } else {
        None
    };

    for file_snap in &snapshot.files {
        let head_blob = read_tree_blob(&discovered.repo, &head_tree, &file_snap.current_path)?;
        let actual_head_oid = head_blob.as_ref().map(|b| b.oid.to_string());
        if actual_head_oid != file_snap.head_blob_oid {
            return Err(CoreError::ApplyRejected {
                preview_id: preview_id.to_owned(),
                reason: format!(
                    "El contenido de '{}' cambió respecto al snapshot del preview. Genera un nuevo preview.",
                    file_snap.current_path
                ),
            });
        }

        if file_snap.has_conflict {
            return Err(CoreError::ApplyRejected {
                preview_id: preview_id.to_owned(),
                reason: format!(
                    "El preview contiene un conflicto en '{}'. No se realizaron cambios en el repositorio.",
                    file_snap.current_path
                ),
            });
        }

        let new_bytes: Option<Vec<u8>> = match expected_kind {
            OperationKind::Restore => {
                let hist_path = file_snap
                    .historical_path
                    .as_deref()
                    .unwrap_or(file_snap.current_path.as_str());
                let hist_blob = read_tree_blob(&discovered.repo, &target_tree, hist_path)?.ok_or_else(|| {
                    CoreError::ApplyRejected {
                        preview_id: preview_id.to_owned(),
                        reason: format!(
                            "El blob histórico de '{hist_path}' ya no está disponible en el commit objetivo."
                        ),
                    }
                })?;
                if let Some(ref expected_oid) = file_snap.target_blob_oid {
                    if hist_blob.oid.to_string() != *expected_oid {
                        return Err(CoreError::ApplyRejected {
                            preview_id: preview_id.to_owned(),
                            reason: format!(
                                "El blob objetivo de '{}' difiere del preview.",
                                file_snap.current_path
                            ),
                        });
                    }
                }
                Some(hist_blob.content)
            }
            OperationKind::PartialRevert => {
                let commit_file = commit_meta_opt
                    .as_ref()
                    .and_then(|meta| meta.files.iter().find(|f| f.file_id == file_snap.file_id));
                let (path_at_commit, old_path_at_commit) = match commit_file {
                    Some(cf) => (
                        cf.path_at_commit.as_str(),
                        cf.old_path_at_commit
                            .as_deref()
                            .unwrap_or(cf.path_at_commit.as_str()),
                    ),
                    None => (
                        file_snap
                            .historical_path
                            .as_deref()
                            .unwrap_or(file_snap.current_path.as_str()),
                        file_snap
                            .historical_path
                            .as_deref()
                            .unwrap_or(file_snap.current_path.as_str()),
                    ),
                };

                let parent_blob = match parent_tree_opt.as_ref() {
                    Some(tree) => read_tree_blob(&discovered.repo, tree, old_path_at_commit)?,
                    None => None,
                };
                let commit_blob = read_tree_blob(&discovered.repo, &target_tree, path_at_commit)?;

                match compute_reverse_patch_in_memory(
                    &discovered.repo,
                    &file_snap.current_path,
                    parent_blob.as_ref().map(|b| b.content.as_slice()),
                    commit_blob.as_ref().map(|b| b.content.as_slice()),
                    head_blob.as_ref().map(|b| b.content.as_slice()),
                )? {
                    ReversePatchOutcome::Clean(bytes) => bytes,
                    ReversePatchOutcome::Conflict => {
                        return Err(CoreError::ApplyRejected {
                            preview_id: preview_id.to_owned(),
                            reason: format!(
                                "Conflicto al aplicar el reverse-patch en '{}'. Abortado atómicamente sin marcadores de conflicto.",
                                file_snap.current_path
                            ),
                        });
                    }
                }
            }
        };

        let old_bytes = head_blob.as_ref().map(|b| b.content.as_slice());
        if old_bytes != new_bytes.as_deref() {
            has_effective_change = true;
        }

        if let Some(ref hist) = file_snap.historical_path {
            if hist != &file_snap.current_path {
                rename_notes.push((hist.clone(), file_snap.current_path.clone()));
            }
        }
        applied_paths.push(file_snap.current_path.clone());
        updates.push((file_snap.current_path.clone(), new_bytes));
    }

    if !has_effective_change {
        return Err(CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: "El preview no produce cambios efectivos; no se creará un commit vacío."
                .to_owned(),
        });
    }

    // Build a selective new tree starting from HEAD, modifying ONLY target paths.
    let new_tree_oid = build_tree_with_updates(&discovered.repo, &head_tree, &updates)?;
    let new_tree = discovered
        .repo
        .find_tree(new_tree_oid)
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "find_new_tree"))?;

    let commit_message = format_mutation_commit_message(&CommitMessageInput {
        operation_kind: expected_kind,
        target_spec: &snapshot.target_spec,
        target_commit_hash: &snapshot.target_commit_hash,
        applied_paths: &applied_paths,
        rename_notes: &rename_notes,
        user_message: options.message.as_deref(),
        preview_id,
    });

    let signature = discovered
        .repo
        .signature()
        .or_else(|_| git2::Signature::now("gitTracer", "assistant@gittracer.local"))
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "build_signature"))?;

    // Determine target ref & create commit without mutating unrelated refs/index.
    let (new_commit_oid, branch_name, created_branch) = if let Some(new_branch) = target_branch_name
    {
        let oid = discovered
            .repo
            .commit(
                None,
                &signature,
                &signature,
                &commit_message,
                &new_tree,
                &[&head_commit],
            )
            .map_err(|err| {
                map_git_error(&err, &discovered.canonical_root, "create_commit_branch")
            })?;
        let new_commit = discovered
            .repo
            .find_commit(oid)
            .map_err(|err| map_git_error(&err, &discovered.canonical_root, "find_new_commit"))?;
        discovered
            .repo
            .branch(new_branch, &new_commit, false)
            .map_err(|err| map_git_error(&err, &discovered.canonical_root, "create_branch"))?;
        discovered
            .repo
            .set_head(&format!("refs/heads/{new_branch}"))
            .map_err(|err| {
                map_git_error(&err, &discovered.canonical_root, "set_head_new_branch")
            })?;
        (oid, new_branch.to_owned(), true)
    } else {
        let oid = discovered
            .repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                &commit_message,
                &new_tree,
                &[&head_commit],
            )
            .map_err(|err| map_git_error(&err, &discovered.canonical_root, "create_commit_head"))?;
        let current_branch = head_state.head_branch.unwrap_or_else(|| "HEAD".to_owned());
        (oid, current_branch, false)
    };

    // Materialize ONLY the target paths on disk and in the Git index, preserving unrelated dirty/staged/untracked files.
    let mut index = discovered
        .repo
        .index()
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "open_git_index"))?;

    for (rel_path, content_opt) in &updates {
        let abs_path = discovered.canonical_root.join(rel_path);
        match content_opt {
            Some(bytes) => {
                if let Some(parent) = abs_path.parent() {
                    fs::create_dir_all(parent).map_err(|err| CoreError::IoError {
                        operation: "create_target_parent_dir".to_owned(),
                        message: err.to_string(),
                    })?;
                }
                fs::write(&abs_path, bytes).map_err(|err| CoreError::IoError {
                    operation: "write_target_file".to_owned(),
                    message: err.to_string(),
                })?;
                index
                    .add_path(Path::new(rel_path))
                    .map_err(|err| map_git_error(&err, &abs_path, "index_add_target"))?;
            }
            None => {
                if abs_path.exists() {
                    fs::remove_file(&abs_path).map_err(|err| CoreError::IoError {
                        operation: "remove_target_file".to_owned(),
                        message: err.to_string(),
                    })?;
                }
                let _ = index.remove_path(Path::new(rel_path));
            }
        }
    }
    index
        .write()
        .map_err(|err| map_git_error(&err, &discovered.canonical_root, "write_git_index"))?;

    // Mark preview consumed atomically (single-use idempotency).
    let consumed = mark_preview_consumed(conn, &discovered.repo_id, preview_id, now_utc)?;
    if !consumed {
        return Err(CoreError::ApplyRejected {
            preview_id: preview_id.to_owned(),
            reason: "El preview ya fue consumido concurrentemente.".to_owned(),
        });
    }

    Ok(ApplyResult {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: discovered.repo_id.clone(),
        preview_id: preview_id.to_owned(),
        operation_kind: expected_kind,
        commit_hash: new_commit_oid.to_string(),
        branch_name,
        created_branch,
        applied_paths,
        commit_message,
    })
}

fn build_tree_with_updates(
    repo: &Repository,
    base_tree: &Tree<'_>,
    updates: &[(String, Option<Vec<u8>>)],
) -> Result<Oid, CoreError> {
    let mut root_map: HashMap<String, Option<Oid>> = HashMap::with_capacity(updates.len());
    for (rel_path, content_opt) in updates {
        let oid_opt = match content_opt {
            Some(bytes) => {
                let oid = repo
                    .blob(bytes)
                    .map_err(|err| map_git_error(&err, Path::new(rel_path), "write_blob"))?;
                Some(oid)
            }
            None => None,
        };
        root_map.insert(rel_path.clone(), oid_opt);
    }

    let mut grouped: Vec<(Vec<String>, Option<Oid>)> = root_map
        .into_iter()
        .map(|(path, oid)| {
            let parts = path.split('/').map(str::to_owned).collect();
            (parts, oid)
        })
        .collect();
    grouped.sort_by(|a, b| a.0.cmp(&b.0));

    build_subtree(repo, Some(base_tree), &grouped, 0)
}

type SubtreeEntry = (Vec<String>, Option<Oid>);

fn build_subtree(
    repo: &Repository,
    base_tree: Option<&Tree<'_>>,
    entries: &[SubtreeEntry],
    depth: usize,
) -> Result<Oid, CoreError> {
    let mut builder = repo
        .treebuilder(base_tree)
        .map_err(|err| map_git_error(&err, Path::new("."), "create_treebuilder"))?;

    let mut subdirs: HashMap<String, Vec<SubtreeEntry>> = HashMap::new();
    for (parts, oid_opt) in entries {
        if depth + 1 == parts.len() {
            let name = &parts[depth];
            match oid_opt {
                Some(oid) => {
                    let mode = base_tree
                        .and_then(|t| t.get_name(name))
                        .map_or(0o100644, |entry| entry.filemode());
                    builder
                        .insert(name, *oid, mode)
                        .map_err(|err| map_git_error(&err, Path::new(name), "insert_tree_blob"))?;
                }
                None => {
                    let _ = builder.remove(name);
                }
            }
        } else {
            let dir = parts[depth].clone();
            subdirs
                .entry(dir)
                .or_default()
                .push((parts.clone(), *oid_opt));
        }
    }

    for (dir_name, child_entries) in subdirs {
        let existing_sub_tree = match base_tree.and_then(|t| t.get_name(&dir_name)) {
            Some(entry) if entry.kind() == Some(git2::ObjectType::Tree) => Some(
                repo.find_tree(entry.id())
                    .map_err(|err| map_git_error(&err, Path::new(&dir_name), "find_subtree"))?,
            ),
            _ => None,
        };
        let sub_oid = build_subtree(repo, existing_sub_tree.as_ref(), &child_entries, depth + 1)?;
        let sub_tree = repo
            .find_tree(sub_oid)
            .map_err(|err| map_git_error(&err, Path::new(&dir_name), "load_new_subtree"))?;
        if sub_tree.is_empty() {
            let _ = builder.remove(&dir_name);
        } else {
            builder
                .insert(&dir_name, sub_oid, 0o040000)
                .map_err(|err| map_git_error(&err, Path::new(&dir_name), "insert_subtree"))?;
        }
    }

    builder
        .write()
        .map_err(|err| map_git_error(&err, Path::new("."), "write_treebuilder"))
}
