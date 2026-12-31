use std::path::Path;

use git2::{DiffOptions, MergeFileInput, MergeFileOptions, Oid, Patch, Repository, Tree};

use crate::error::CoreError;
use crate::repo::map_git_error;

/// In-memory blob snapshot `(oid, bytes)` for a path inside a Git tree.
#[derive(Debug, Clone)]
pub struct BlobSnapshot {
    pub oid: Oid,
    pub content: Vec<u8>,
}

/// Result of computing a 3-way reverse-patch in memory for a single file.
#[derive(Debug, Clone)]
pub enum ReversePatchOutcome {
    Clean(Option<Vec<u8>>),
    Conflict,
}

/// Result of rendering a unified diff in memory between two optional byte buffers.
#[derive(Debug, Clone)]
pub struct ComputedFileDiff {
    pub additions: usize,
    pub deletions: usize,
    pub unified_diff: String,
}

/// Reads a blob at `rel_path` from `tree` entirely in memory (`None` when absent).
pub fn read_tree_blob(
    repo: &Repository,
    tree: &Tree<'_>,
    rel_path: &str,
) -> Result<Option<BlobSnapshot>, CoreError> {
    let entry = match tree.get_path(Path::new(rel_path)) {
        Ok(entry) => entry,
        Err(err) if err.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(err) => {
            return Err(map_git_error(
                &err,
                Path::new(rel_path),
                "lookup_tree_entry",
            ))
        }
    };

    if entry.kind() != Some(git2::ObjectType::Blob) {
        return Ok(None);
    }

    let blob = repo
        .find_blob(entry.id())
        .map_err(|err| map_git_error(&err, Path::new(rel_path), "read_tree_blob"))?;
    Ok(Some(BlobSnapshot {
        oid: blob.id(),
        content: blob.content().to_vec(),
    }))
}

/// Computes a 3-way reverse-patch for a single file entirely in memory without touching disk or index.
///
/// - `parent_blob`: file content in `C^1` at `old_path_at_commit` (`None` if added in `C`).
/// - `commit_blob`: file content in `C` at `path_at_commit` (`None` if deleted in `C`).
/// - `head_blob`: current file content in `HEAD` at `current_path` (`None` if deleted in `HEAD`).
pub fn compute_reverse_patch_in_memory(
    _repo: &Repository,
    display_path: &str,
    parent_blob: Option<&[u8]>,
    commit_blob: Option<&[u8]>,
    head_blob: Option<&[u8]>,
) -> Result<ReversePatchOutcome, CoreError> {
    match (parent_blob, commit_blob, head_blob) {
        // File was added in C: reverting deletes it if unchanged since C.
        (None, Some(c), Some(h)) => {
            if h == c {
                Ok(ReversePatchOutcome::Clean(None))
            } else {
                Ok(ReversePatchOutcome::Conflict)
            }
        }
        (None, Some(_), None) => Ok(ReversePatchOutcome::Clean(None)),

        // File was deleted in C: reverting restores parent content if still absent or identical.
        (Some(p), None, None) => Ok(ReversePatchOutcome::Clean(Some(p.to_vec()))),
        (Some(p), None, Some(h)) => {
            if h == p {
                Ok(ReversePatchOutcome::Clean(Some(p.to_vec())))
            } else {
                Ok(ReversePatchOutcome::Conflict)
            }
        }

        // File was modified or renamed in C.
        (Some(p), Some(c), Some(h)) => {
            if h == c {
                return Ok(ReversePatchOutcome::Clean(Some(p.to_vec())));
            }
            if h == p {
                return Ok(ReversePatchOutcome::Clean(Some(p.to_vec())));
            }

            let path = Path::new(display_path);
            let mut ancestor = MergeFileInput::new();
            ancestor.content(c).path(path);
            let mut ours = MergeFileInput::new();
            ours.content(h).path(path);
            let mut theirs = MergeFileInput::new();
            theirs.content(p).path(path);
            let mut opts = MergeFileOptions::new();

            let merged = git2::merge_file(&ancestor, &ours, &theirs, Some(&mut opts))
                .map_err(|err| map_git_error(&err, path, "merge_file_reverse"))?;

            if merged.is_automergeable() {
                Ok(ReversePatchOutcome::Clean(Some(merged.content().to_vec())))
            } else {
                Ok(ReversePatchOutcome::Conflict)
            }
        }
        (Some(_), Some(_), None) => Ok(ReversePatchOutcome::Conflict),

        // Degenerate no-op.
        (None, None, h) => Ok(ReversePatchOutcome::Clean(h.map(<[u8]>::to_vec))),
    }
}

/// Computes a unified diff and line counts between two optional byte buffers using `git2`.
pub fn compute_unified_diff(
    _repo: &Repository,
    rel_path: &str,
    old_bytes: Option<&[u8]>,
    new_bytes: Option<&[u8]>,
) -> Result<ComputedFileDiff, CoreError> {
    if old_bytes == new_bytes {
        return Ok(ComputedFileDiff {
            additions: 0,
            deletions: 0,
            unified_diff: String::new(),
        });
    }

    let old_buf = old_bytes.unwrap_or(&[]);
    let new_buf = new_bytes.unwrap_or(&[]);
    let path = Path::new(rel_path);

    let mut opts = DiffOptions::new();
    opts.context_lines(3);

    let mut patch = Patch::from_buffers(old_buf, Some(path), new_buf, Some(path), Some(&mut opts))
        .map_err(|err| map_git_error(&err, path, "patch_from_buffers"))?;

    let mut additions = 0_usize;
    let mut deletions = 0_usize;
    let mut output = String::new();

    let mut line_cb = |_delta: git2::DiffDelta<'_>,
                       _hunk: Option<git2::DiffHunk<'_>>,
                       line: git2::DiffLine<'_>|
     -> bool {
        let origin = line.origin();
        let content = String::from_utf8_lossy(line.content());
        match origin {
            '+' => {
                additions += 1;
                output.push('+');
                output.push_str(&content);
            }
            '-' => {
                deletions += 1;
                output.push('-');
                output.push_str(&content);
            }
            ' ' => {
                output.push(' ');
                output.push_str(&content);
            }
            'H' | 'F' => {
                output.push_str(&content);
            }
            _ => {}
        }
        true
    };

    patch
        .print(&mut line_cb)
        .map_err(|err| map_git_error(&err, path, "patch_print"))?;

    Ok(ComputedFileDiff {
        additions,
        deletions,
        unified_diff: output,
    })
}
