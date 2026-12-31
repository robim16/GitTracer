use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use rusqlite::Connection;

use crate::error::CoreError;
use crate::model::{
    PreviewWarning, PreviewWarningCode, WorktreeEntry, WorktreeEntryKind, WorktreeSummary,
};

/// Builds a [`PreviewWarningCode::DirtyWorktree`] warning when the working tree has changes.
#[must_use]
pub fn dirty_worktree_warning(
    worktree: &WorktreeSummary,
    target_paths: &HashSet<String>,
) -> Option<PreviewWarning> {
    if worktree.is_clean {
        return None;
    }

    let mut dirty_paths: BTreeSet<String> = BTreeSet::new();
    let mut conflicting_targets: BTreeSet<String> = BTreeSet::new();
    for entry in &worktree.entries {
        dirty_paths.insert(entry.path.clone());
        if target_paths.contains(&entry.path) || entry.status == WorktreeEntryKind::Conflicted {
            conflicting_targets.insert(entry.path.clone());
        }
    }

    let message = if !conflicting_targets.is_empty() {
        format!(
            "El working tree tiene cambios sin commitear o conflictos que afectan rutas objetivo ({}). Aplicar será rechazado hasta limpiarlas.",
            conflicting_targets.into_iter().collect::<Vec<_>>().join(", ")
        )
    } else {
        format!(
            "El working tree tiene cambios sin commitear en otras rutas no relacionadas ({}). Se preservarán intactas al aplicar.",
            dirty_paths.iter().cloned().collect::<Vec<_>>().join(", ")
        )
    };

    Some(PreviewWarning {
        code: PreviewWarningCode::DirtyWorktree,
        message,
        related_paths: dirty_paths.into_iter().collect(),
    })
}

/// Returns blocking target paths that are dirty/staged/conflicted in `worktree`.
#[must_use]
pub fn blocking_dirty_paths(
    worktree: &WorktreeSummary,
    target_paths: &HashSet<String>,
) -> Vec<String> {
    let mut blocked: BTreeSet<String> = BTreeSet::new();
    for entry in &worktree.entries {
        let is_target_dirty = target_paths.contains(&entry.path)
            && matches!(
                entry.status,
                WorktreeEntryKind::Staged
                    | WorktreeEntryKind::Modified
                    | WorktreeEntryKind::Untracked
            );
        if entry.status == WorktreeEntryKind::Conflicted || is_target_dirty {
            blocked.insert(entry.path.clone());
        }
    }
    blocked.into_iter().collect()
}

/// Returns `true` when any [`WorktreeEntry`] is conflicted.
#[must_use]
pub fn has_index_conflicts(entries: &[WorktreeEntry]) -> bool {
    entries
        .iter()
        .any(|entry| entry.status == WorktreeEntryKind::Conflicted)
}

/// Builds a [`PreviewWarningCode::RenameDetected`] warning describing resolved historical renames.
#[must_use]
pub fn rename_detected_warning(renames: &[(String, String)]) -> Option<PreviewWarning> {
    if renames.is_empty() {
        return None;
    }

    let desc = renames
        .iter()
        .map(|(old_p, new_p)| format!("{old_p} -> {new_p}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut paths: BTreeSet<String> = BTreeSet::new();
    for (old_p, new_p) in renames {
        paths.insert(old_p.clone());
        paths.insert(new_p.clone());
    }

    Some(PreviewWarning {
        code: PreviewWarningCode::RenameDetected,
        message: format!(
            "Se detectó rename en el linaje del archivo ({desc}); los cambios se aplicarán sobre la ruta actual en HEAD sin revertir el rename."
        ),
        related_paths: paths.into_iter().collect(),
    })
}

/// Builds a [`PreviewWarningCode::ConflictDetected`] warning listing files with merge conflicts.
#[must_use]
pub fn conflict_detected_warning(conflict_paths: &[String]) -> Option<PreviewWarning> {
    if conflict_paths.is_empty() {
        return None;
    }

    Some(PreviewWarning {
        code: PreviewWarningCode::ConflictDetected,
        message: format!(
            "Se detectaron conflictos al calcular el reverse-patch en memoria para: {}. Aplicar será abortado de forma atómica sin escribir marcadores de conflicto.",
            conflict_paths.join(", ")
        ),
        related_paths: conflict_paths.to_vec(),
    })
}

/// Builds a [`PreviewWarningCode::NoChanges`] warning when the preview yields zero diff lines.
#[must_use]
pub fn no_changes_warning(paths: &[String]) -> PreviewWarning {
    PreviewWarning {
        code: PreviewWarningCode::NoChanges,
        message: "El contenido objetivo coincide con el estado actual en HEAD; no hay cambios efectivos para aplicar.".to_owned(),
        related_paths: paths.to_vec(),
    }
}

/// Detects likely related test files by naming convention and co-change history in SQLite.
pub fn related_tests_warning(
    conn: &Connection,
    repo_id: &str,
    target_paths: &[String],
    target_file_ids: &[String],
) -> Result<Option<PreviewWarning>, CoreError> {
    let target_set: HashSet<&str> = target_paths.iter().map(String::as_str).collect();
    let stems: Vec<String> = target_paths
        .iter()
        .filter_map(|p| extract_normalized_stem(p))
        .collect();

    let mut matched: BTreeSet<String> = BTreeSet::new();

    // 1. Naming/path convention over active indexed files.
    let mut stmt = conn
        .prepare("SELECT current_path FROM files WHERE repo_id = ?1 AND is_deleted = 0;")
        .map_err(|err| CoreError::IoError {
            operation: "prepare_related_tests_paths".to_owned(),
            message: err.to_string(),
        })?;
    let rows = stmt
        .query_map([repo_id], |row| row.get::<_, String>(0))
        .map_err(|err| CoreError::IoError {
            operation: "query_related_tests_paths".to_owned(),
            message: err.to_string(),
        })?;
    for row in rows {
        let candidate = row.map_err(|err| CoreError::IoError {
            operation: "read_related_test_path".to_owned(),
            message: err.to_string(),
        })?;
        if target_set.contains(candidate.as_str()) {
            continue;
        }
        if is_test_path(&candidate) && matches_any_stem(&candidate, &stems) {
            matched.insert(candidate);
        }
    }

    // 2. Historical co-change with any test file in commits touching target file_ids.
    if !target_file_ids.is_empty() {
        let mut cochange_stmt = conn
            .prepare(
                r#"
                SELECT DISTINCT cf2.path_at_commit
                FROM commit_files cf1
                INNER JOIN commit_files cf2 ON cf1.commit_hash = cf2.commit_hash
                INNER JOIN commits c ON c.hash = cf1.commit_hash
                WHERE c.repo_id = ?1
                  AND cf1.file_id = ?2
                  AND cf2.file_id <> ?2;
                "#,
            )
            .map_err(|err| CoreError::IoError {
                operation: "prepare_cochange_tests".to_owned(),
                message: err.to_string(),
            })?;
        for fid in target_file_ids {
            let co_rows = cochange_stmt
                .query_map(rusqlite::params![repo_id, fid], |row| {
                    row.get::<_, String>(0)
                })
                .map_err(|err| CoreError::IoError {
                    operation: "query_cochange_tests".to_owned(),
                    message: err.to_string(),
                })?;
            for row in co_rows {
                let candidate = row.map_err(|err| CoreError::IoError {
                    operation: "read_cochange_test_path".to_owned(),
                    message: err.to_string(),
                })?;
                if !target_set.contains(candidate.as_str()) && is_test_path(&candidate) {
                    matched.insert(candidate);
                }
            }
        }
    }

    if matched.is_empty() {
        return Ok(None);
    }

    let related_paths: Vec<String> = matched.into_iter().collect();
    Ok(Some(PreviewWarning {
        code: PreviewWarningCode::RelatedTestsLikely,
        message: format!(
            "Se detectaron posibles pruebas relacionadas con los archivos afectados: {}.",
            related_paths.join(", ")
        ),
        related_paths,
    }))
}

fn extract_normalized_stem(path: &str) -> Option<String> {
    let stem = Path::new(path).file_stem()?.to_str()?;
    let lower = stem.to_ascii_lowercase();
    if lower.is_empty() || lower == "mod" || lower == "index" || lower == "lib" {
        return None;
    }
    Some(lower)
}

fn is_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('/').collect();
    let in_test_dir = segments
        .iter()
        .any(|seg| matches!(*seg, "tests" | "test" | "__tests__" | "spec"));
    let file_name = segments.last().copied().unwrap_or("");
    let test_name = file_name.contains("_test.")
        || file_name.contains(".test.")
        || file_name.contains(".spec.")
        || file_name.starts_with("test_");
    in_test_dir || test_name
}

fn matches_any_stem(candidate: &str, stems: &[String]) -> bool {
    if stems.is_empty() {
        return false;
    }
    let lower = candidate.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    stems.iter().any(|stem| file_name.contains(stem.as_str()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{
        blocking_dirty_paths, dirty_worktree_warning, is_test_path, matches_any_stem,
        rename_detected_warning,
    };
    use crate::model::{PreviewWarningCode, WorktreeEntry, WorktreeEntryKind, WorktreeSummary};

    #[test]
    fn dirty_warning_distinguishes_target_vs_unrelated_paths() {
        let wt = WorktreeSummary {
            is_clean: false,
            staged: 1,
            modified: 1,
            untracked: 1,
            entries: vec![
                WorktreeEntry {
                    path: "src/dirty.txt".into(),
                    status: WorktreeEntryKind::Modified,
                },
                WorktreeEntry {
                    path: "src/staged.txt".into(),
                    status: WorktreeEntryKind::Staged,
                },
                WorktreeEntry {
                    path: "notes.tmp".into(),
                    status: WorktreeEntryKind::Untracked,
                },
            ],
        };

        let clean_target: HashSet<String> = ["src/clean.txt".to_owned()].into_iter().collect();
        let w_unrelated = dirty_worktree_warning(&wt, &clean_target).expect("warning expected");
        assert_eq!(w_unrelated.code, PreviewWarningCode::DirtyWorktree);
        assert!(blocking_dirty_paths(&wt, &clean_target).is_empty());

        let dirty_target: HashSet<String> = ["src/dirty.txt".to_owned()].into_iter().collect();
        let w_blocked = dirty_worktree_warning(&wt, &dirty_target).expect("warning expected");
        assert!(w_blocked.message.contains("rechazado"));
        assert_eq!(
            blocking_dirty_paths(&wt, &dirty_target),
            vec!["src/dirty.txt".to_owned()]
        );
    }

    #[test]
    fn test_path_and_stem_matching_work_for_common_conventions() {
        assert!(is_test_path("tests/clean_test.txt"));
        assert!(is_test_path("src/auth.spec.ts"));
        assert!(!is_test_path("src/clean.txt"));

        let stems = vec!["clean".to_owned()];
        assert!(matches_any_stem("tests/clean_test.txt", &stems));
        assert!(!matches_any_stem("tests/other_test.txt", &stems));
    }

    #[test]
    fn rename_warning_includes_old_and_new_paths() {
        let w = rename_detected_warning(&[("src/alpha.txt".into(), "pkg/core/gamma.txt".into())])
            .expect("rename warning");
        assert_eq!(w.code, PreviewWarningCode::RenameDetected);
        assert!(w.message.contains("src/alpha.txt -> pkg/core/gamma.txt"));
        assert_eq!(w.related_paths.len(), 2);
    }
}
