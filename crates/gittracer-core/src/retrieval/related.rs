use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::db::queries::{
    load_commit_files_for_repo, load_filtered_commits, resolve_commit_hash_strict,
    resolve_file_ids_for_path, StoredCommitFileForRetrieval,
};
use crate::error::CoreError;
use crate::model::{
    PartialScores, RelatedCommit, RelatedTarget, RetrievalIndexState, SignalWeights,
};
use crate::normalize::{normalize_repo_relative_path, validate_commit_hash};
use crate::time_utc::parse_iso8601_to_unix_seconds;
use crate::vector::EmbeddingProvider;

use super::engine::{
    compute_unix_span, embed_query_vector, load_vector_score_maps, open_retrieval_context,
};
use super::scoring::{
    combine_scores, compare_rank_keys_desc, renormalize_weights, temporal_proximity_score, RankKey,
};
use super::validation::validate_limit;

/// Discovers commits related to a commit hash or a file path (following renames by default),
/// excluding the source commit itself when targeting a commit (`US4`).
pub(crate) fn related_commits_internal(
    repo_path: &Path,
    target: &RelatedTarget,
    limit: Option<usize>,
    provider: &dyn EmbeddingProvider,
) -> Result<Vec<RelatedCommit>, CoreError> {
    let resolved_limit = validate_limit(limit)?;
    let mut ctx = open_retrieval_context(repo_path, provider)?;

    if ctx.index_state == RetrievalIndexState::Empty {
        return match target {
            RelatedTarget::Commit { hash } => {
                let normalized = validate_commit_hash(hash)?;
                Err(CoreError::CommitNotFound { hash: normalized })
            }
            RelatedTarget::Path { path, .. } => {
                let normalized = normalize_repo_relative_path(path)?;
                Err(CoreError::PathNotFound { path: normalized })
            }
        };
    }

    let all_commits = load_filtered_commits(&ctx.conn, &ctx.repo_id, None, None, None)?;
    let all_files = load_commit_files_for_repo(&ctx.conn, &ctx.repo_id)?;
    let mut files_by_commit: HashMap<String, Vec<StoredCommitFileForRetrieval>> = HashMap::new();
    for row in all_files {
        files_by_commit
            .entry(row.commit_hash.clone())
            .or_default()
            .push(row);
    }

    let (excluded_hash, target_file_ids, target_text, reference_unix): (
        Option<String>,
        HashSet<String>,
        String,
        i64,
    ) = match target {
        RelatedTarget::Commit { hash } => {
            let normalized = validate_commit_hash(hash)?;
            let full_hash = resolve_commit_hash_strict(&ctx.conn, &ctx.repo_id, &normalized)?;
            let commit_row = all_commits
                .iter()
                .find(|c| c.hash == full_hash)
                .ok_or_else(|| CoreError::CommitNotFound {
                    hash: full_hash.clone(),
                })?;
            let fids: HashSet<String> = files_by_commit
                .get(&full_hash)
                .map(|rows| rows.iter().map(|r| r.file_id.clone()).collect())
                .unwrap_or_default();
            let text = if commit_row.message_body.trim().is_empty() {
                commit_row.message_subject.trim().to_owned()
            } else {
                format!(
                    "{}\n{}",
                    commit_row.message_subject.trim(),
                    commit_row.message_body.trim()
                )
            };
            let unix = parse_iso8601_to_unix_seconds(&commit_row.authored_at, false).unwrap_or(0);
            (Some(full_hash), fids, text, unix)
        }
        RelatedTarget::Path {
            path,
            follow_renames,
        } => {
            let normalized = normalize_repo_relative_path(path)?;
            let fids: HashSet<String> = resolve_file_ids_for_path(
                &ctx.conn,
                &ctx.repo_id,
                ctx.schema_version,
                &normalized,
                *follow_renames,
            )?
            .into_iter()
            .collect();
            let mut latest_unix = i64::MIN;
            let mut subjects = Vec::new();
            for commit in &all_commits {
                let touches_target = files_by_commit
                    .get(&commit.hash)
                    .is_some_and(|rows| rows.iter().any(|r| fids.contains(&r.file_id)));
                if touches_target {
                    let ts = parse_iso8601_to_unix_seconds(&commit.authored_at, false).unwrap_or(0);
                    if ts > latest_unix {
                        latest_unix = ts;
                    }
                    if subjects.len() < 5 && !commit.message_subject.trim().is_empty() {
                        subjects.push(commit.message_subject.trim().to_owned());
                    }
                }
            }
            let text = if subjects.is_empty() {
                normalized
            } else {
                format!("{normalized}\n{}", subjects.join(" "))
            };
            let ref_ts = if latest_unix == i64::MIN {
                0
            } else {
                latest_unix
            };
            (None, fids, text, ref_ts)
        }
    };

    let (min_unix, max_unix) = compute_unix_span(&all_commits);
    let span_seconds = (max_unix.saturating_sub(min_unix)).max(1);

    let vector_scores = if ctx.vector_active && !target_text.trim().is_empty() {
        let query_vec = embed_query_vector(provider, &target_text)?;
        load_vector_score_maps(&mut ctx.conn, &ctx.repo_id, &query_vec)?.commit_scores
    } else {
        HashMap::new()
    };

    let weights = renormalize_weights(
        SignalWeights {
            vector: 0.45,
            structural: 0.0,
            lineage: 0.40,
            temporal: 0.15,
        },
        ctx.vector_active,
        !target_file_ids.is_empty(),
        true,
    );

    let mut ranked: Vec<RelatedCommit> = Vec::new();
    for commit in &all_commits {
        if excluded_hash.as_deref() == Some(commit.hash.as_str()) {
            continue;
        }

        let mut shared_set: HashSet<String> = HashSet::new();
        if let Some(rows) = files_by_commit.get(&commit.hash) {
            for row in rows {
                if target_file_ids.contains(&row.file_id) {
                    shared_set.insert(row.file_id.clone());
                }
            }
        }
        let mut shared_file_ids: Vec<String> = shared_set.into_iter().collect();
        shared_file_ids.sort();

        let lineage_score = if target_file_ids.is_empty() || shared_file_ids.is_empty() {
            0.0
        } else {
            (shared_file_ids.len() as f64 / target_file_ids.len() as f64).clamp(0.0, 1.0)
        };
        let vector_score = vector_scores.get(&commit.hash).copied().unwrap_or(0.0);
        let commit_unix = parse_iso8601_to_unix_seconds(&commit.authored_at, false).unwrap_or(0);
        let temporal_score = temporal_proximity_score(commit_unix, reference_unix, span_seconds);

        let partial = PartialScores {
            vector: vector_score,
            structural: 0.0,
            lineage: lineage_score,
            temporal: temporal_score,
        };
        let score = combine_scores(partial, weights);

        let mut reasons = Vec::new();
        if !shared_file_ids.is_empty() {
            reasons.push("mismo linaje de archivo".to_owned());
        }
        if ctx.vector_active && vector_score >= 0.45 {
            reasons.push("similitud semántica".to_owned());
        }
        if temporal_score >= 0.70 {
            reasons.push("cercanía temporal".to_owned());
        }

        // Only return commits with at least one meaningful relation signal.
        if shared_file_ids.is_empty() && !(ctx.vector_active && vector_score >= 0.45) {
            continue;
        }

        ranked.push(RelatedCommit {
            commit_hash: commit.hash.clone(),
            commit_time: commit.authored_at.clone(),
            author_name: commit.author_name.clone(),
            author_email: commit.author_email.clone(),
            message_subject: commit.message_subject.clone(),
            shared_file_ids,
            score,
            partial_scores: partial,
            reasons,
        });
    }

    ranked.sort_by(|a, b| {
        compare_rank_keys_desc(
            RankKey {
                score: a.score,
                structural_plus_lineage: a.partial_scores.lineage,
                commit_time: &a.commit_time,
                commit_hash: &a.commit_hash,
            },
            RankKey {
                score: b.score,
                structural_plus_lineage: b.partial_scores.lineage,
                commit_time: &b.commit_time,
                commit_hash: &b.commit_hash,
            },
        )
    });
    ranked.truncate(resolved_limit);
    Ok(ranked)
}
