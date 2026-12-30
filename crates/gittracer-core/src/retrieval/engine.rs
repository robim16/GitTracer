use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;

use crate::data_dir::resolve_index_db_path;
use crate::db::queries::{
    count_commits_for_repo, load_commit_files_for_repo, load_filtered_commits,
    resolve_file_ids_for_path, StoredCommitFileForRetrieval, StoredCommitForRetrieval,
};
use crate::db::{open_read_only_if_exists, read_db_summary, vector_repo};
use crate::error::{CoreError, VectorIndexMismatch};
use crate::indexer::walker::evaluate_index_ancestry;
use crate::model::{
    ConfidenceLevel, EmbeddingObjectType, Evidence, EvidenceGranularity, IndexJobStatus,
    IndexState, PartialScores, RetrievalFilters, RetrievalIndexState, RetrievalResult,
    RetrievalStatus, SignalWeights, StaleReason,
};
use crate::normalize::{host_path_to_string, normalize_repo_relative_path};
use crate::repo::{discover_non_bare_repo, DiscoveredRepo};
use crate::time_utc::parse_iso8601_to_unix_seconds;
use crate::vector::{
    validate_query_vector, EmbeddingProvider, SqliteVectorStore, VectorStore,
    DETERMINISTIC_PROVIDER_ID,
};
use crate::version::CORE_API_VERSION;

use super::scoring::{
    classify_confidence, classify_evidence_source, combine_scores, compare_evidence_desc,
    lexical_structural_score, renormalize_weights, temporal_proximity_score, tokenize_for_match,
    MIN_RELEVANCE_FLOOR,
};
use super::validation::{
    normalize_author_filter, validate_date_range, validate_limit, validate_query,
};

/// Minimum normalized cosine similarity required to retain a candidate with zero lexical overlap
/// when using a true semantic embedding provider.
const MIN_VECTOR_ONLY_SCORE: f64 = 0.45;

/// Maximum byte budget for a single `Evidence.fragment` snippet returned to callers.
const MAX_FRAGMENT_BYTES: usize = 360;

/// Context returned after verifying index readiness and vector space compatibility.
pub(crate) struct RetrievalContext {
    pub repo_id: String,
    pub schema_version: u32,
    pub conn: Connection,
    pub index_state: RetrievalIndexState,
    pub stale_reason: Option<StaleReason>,
    pub vector_active: bool,
}

/// Grouped vector similarity scores keyed by commit hash and `commit_hash:path_at_commit`.
pub(crate) struct VectorScoreMaps {
    pub commit_scores: HashMap<String, f64>,
    pub file_scores: HashMap<String, f64>,
}

/// Opens a repository's SQLite index strictly read-only, evaluates staleness, checks vector space
/// compatibility against `provider`, and classifies [`RetrievalIndexState`].
pub(crate) fn open_retrieval_context(
    repo_path: &Path,
    provider: &dyn EmbeddingProvider,
) -> Result<RetrievalContext, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;

    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    let (is_stale, stale_reason) = evaluate_staleness(&conn, &discovered, schema_version)?;
    let commit_count = count_commits_for_repo(&conn, &discovered.repo_id)?;

    if commit_count == 0 {
        return Ok(RetrievalContext {
            repo_id: discovered.repo_id,
            schema_version,
            conn,
            index_state: RetrievalIndexState::Empty,
            stale_reason,
            vector_active: false,
        });
    }

    let mut vector_active = false;
    if schema_version >= 4 {
        if let Some(meta) = vector_repo::get_vector_meta(&conn, &discovered.repo_id)? {
            if meta.provider_id != provider.provider_id()
                || meta.model != provider.model()
                || meta.dims != provider.dims()
            {
                return Err(CoreError::VectorIndexIncompatible(Box::new(
                    VectorIndexMismatch {
                        repo_id: discovered.repo_id,
                        stored_provider: meta.provider_id,
                        stored_model: meta.model,
                        stored_dims: meta.dims,
                        requested_provider: provider.provider_id().to_owned(),
                        requested_model: provider.model().to_owned(),
                        requested_dims: provider.dims(),
                    },
                )));
            }
            vector_active = vector_repo::count_embeddings(&conn, &discovered.repo_id)? > 0;
        }
    }

    let index_state = if is_stale {
        RetrievalIndexState::Stale
    } else if !vector_active {
        RetrievalIndexState::NoVectors
    } else {
        RetrievalIndexState::Fresh
    };

    Ok(RetrievalContext {
        repo_id: discovered.repo_id,
        schema_version,
        conn,
        index_state,
        stale_reason,
        vector_active,
    })
}

/// Core hybrid retrieval pipeline implementing `explain_query` (`RN-01..RN-08`).
pub(crate) fn explain_query_internal(
    repo_path: &Path,
    natural_language: &str,
    filters: Option<&RetrievalFilters>,
    provider: &dyn EmbeddingProvider,
) -> Result<RetrievalResult, CoreError> {
    let query = validate_query(natural_language)?;
    let limit = validate_limit(filters.and_then(|f| f.limit))?;
    let (from_bound, to_bound) = validate_date_range(
        filters.and_then(|f| f.from.as_deref()),
        filters.and_then(|f| f.to.as_deref()),
    )?;
    let normalized_path = filters
        .and_then(|f| f.path.as_deref())
        .map(normalize_repo_relative_path)
        .transpose()?;
    let follow_renames = filters.is_none_or(|f| f.follow_renames);
    let author_lower = normalize_author_filter(filters.and_then(|f| f.author.as_deref()));

    let mut ctx = open_retrieval_context(repo_path, provider)?;

    if ctx.index_state == RetrievalIndexState::Empty {
        return Ok(RetrievalResult {
            api_version: CORE_API_VERSION.to_owned(),
            repo_id: ctx.repo_id,
            query,
            items: Vec::new(),
            confidence: ConfidenceLevel::Low,
            status: RetrievalStatus::IncompleteIndex,
            message: "índice incompleto: el repositorio aún no contiene commits indexados."
                .to_owned(),
            index_state: RetrievalIndexState::Empty,
            stale_reason: ctx.stale_reason,
            weights_used: SignalWeights::default(),
            total_candidates: 0,
        });
    }

    let resolved_file_ids: Option<HashSet<String>> = match normalized_path.as_deref() {
        Some(path) => Some(
            resolve_file_ids_for_path(
                &ctx.conn,
                &ctx.repo_id,
                ctx.schema_version,
                path,
                follow_renames,
            )?
            .into_iter()
            .collect(),
        ),
        None => None,
    };

    let lineage_active = resolved_file_ids.is_some();
    let weights_used = renormalize_weights(
        SignalWeights::default(),
        ctx.vector_active,
        lineage_active,
        true,
    );

    let filtered_commits = load_filtered_commits(
        &ctx.conn,
        &ctx.repo_id,
        author_lower.as_deref(),
        from_bound.as_ref().map(|b| b.iso_utc.as_str()),
        to_bound.as_ref().map(|b| b.iso_utc.as_str()),
    )?;

    let all_commit_files = load_commit_files_for_repo(&ctx.conn, &ctx.repo_id)?;
    let mut files_by_commit: HashMap<String, Vec<StoredCommitFileForRetrieval>> = HashMap::new();
    for file_row in all_commit_files {
        files_by_commit
            .entry(file_row.commit_hash.clone())
            .or_default()
            .push(file_row);
    }

    let candidate_commits: Vec<StoredCommitForRetrieval> = filtered_commits
        .into_iter()
        .filter(
            |commit| match (&resolved_file_ids, normalized_path.as_deref()) {
                (None, _) => true,
                (Some(file_ids), Some(path)) => {
                    files_by_commit.get(&commit.hash).is_some_and(|rows| {
                        rows.iter().any(|row| {
                            if follow_renames {
                                file_ids.contains(&row.file_id)
                            } else {
                                row.path_at_commit == path
                            }
                        })
                    })
                }
                (Some(file_ids), None) => files_by_commit
                    .get(&commit.hash)
                    .is_some_and(|rows| rows.iter().any(|row| file_ids.contains(&row.file_id))),
            },
        )
        .collect();

    if candidate_commits.is_empty() {
        return Ok(RetrievalResult {
            api_version: CORE_API_VERSION.to_owned(),
            repo_id: ctx.repo_id,
            query,
            items: Vec::new(),
            confidence: ConfidenceLevel::Low,
            status: RetrievalStatus::NotFound,
            message: "no encontrado: ningún commit coincide con los filtros indicados.".to_owned(),
            index_state: ctx.index_state,
            stale_reason: ctx.stale_reason,
            weights_used,
            total_candidates: 0,
        });
    }

    let vector_maps = if ctx.vector_active {
        let query_vec = embed_query_vector(provider, &query)?;
        load_vector_score_maps(&mut ctx.conn, &ctx.repo_id, &query_vec)?
    } else {
        VectorScoreMaps {
            commit_scores: HashMap::new(),
            file_scores: HashMap::new(),
        }
    };
    let commit_vec_scores = vector_maps.commit_scores;
    let file_vec_scores = vector_maps.file_scores;

    let (min_unix, max_unix) = compute_unix_span(&candidate_commits);
    let reference_unix = to_bound
        .as_ref()
        .map(|b| b.unix_seconds)
        .unwrap_or(max_unix);
    let span_seconds = (max_unix.saturating_sub(min_unix)).max(
        reference_unix
            .abs_diff(min_unix)
            .try_into()
            .unwrap_or(i64::MAX),
    );

    let query_tokens = tokenize_for_match(&query);
    let mut evidences: Vec<Evidence> = Vec::new();

    for commit in &candidate_commits {
        let commit_unix = parse_iso8601_to_unix_seconds(&commit.authored_at, false).unwrap_or(0);
        let temp_score = temporal_proximity_score(commit_unix, reference_unix, span_seconds);
        let commit_vec = commit_vec_scores.get(&commit.hash).copied().unwrap_or(0.0);

        let files = files_by_commit
            .get(&commit.hash)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        if let Some(ref file_ids) = resolved_file_ids {
            let matching_files: Vec<&StoredCommitFileForRetrieval> = files
                .iter()
                .filter(|row| {
                    if follow_renames {
                        file_ids.contains(&row.file_id)
                    } else {
                        normalized_path.as_deref() == Some(row.path_at_commit.as_str())
                    }
                })
                .collect();

            for file_row in matching_files {
                let file_key = format!("{}:{}", commit.hash, file_row.path_at_commit);
                let file_vec = file_vec_scores.get(&file_key).copied().unwrap_or(0.0);
                let vec_score = commit_vec.max(file_vec);
                let struct_score = lexical_structural_score(
                    &query_tokens,
                    &commit.message_subject,
                    &commit.message_body,
                    Some(&file_row.path_at_commit),
                    file_row.diff_summary.as_deref(),
                );

                if !passes_relevance_gate(
                    provider.provider_id(),
                    ctx.vector_active,
                    vec_score,
                    struct_score,
                ) {
                    continue;
                }

                let partial = PartialScores {
                    vector: vec_score,
                    structural: struct_score,
                    lineage: 1.0,
                    temporal: temp_score,
                };
                let score = combine_scores(partial, weights_used);
                if score < MIN_RELEVANCE_FLOOR {
                    continue;
                }

                let fragment = build_fragment(
                    &commit.message_subject,
                    &commit.message_body,
                    file_row.diff_summary.as_deref(),
                );
                evidences.push(Evidence {
                    commit_hash: commit.hash.clone(),
                    commit_time: commit.authored_at.clone(),
                    author_name: commit.author_name.clone(),
                    author_email: commit.author_email.clone(),
                    is_merge: commit.is_merge,
                    path_at_commit: Some(file_row.path_at_commit.clone()),
                    file_id: Some(file_row.file_id.clone()),
                    granularity: EvidenceGranularity::CommitFile,
                    source: classify_evidence_source(partial, ctx.vector_active),
                    fragment,
                    score,
                    partial_scores: partial,
                });
            }
        } else {
            let msg_struct = lexical_structural_score(
                &query_tokens,
                &commit.message_subject,
                &commit.message_body,
                None,
                None,
            );

            let mut best_file: Option<(&StoredCommitFileForRetrieval, f64, f64)> = None;
            for file_row in files {
                let file_key = format!("{}:{}", commit.hash, file_row.path_at_commit);
                let f_vec = file_vec_scores.get(&file_key).copied().unwrap_or(0.0);
                let f_struct = lexical_structural_score(
                    &query_tokens,
                    &commit.message_subject,
                    &commit.message_body,
                    Some(&file_row.path_at_commit),
                    file_row.diff_summary.as_deref(),
                );
                let f_combined = f_vec * weights_used.vector + f_struct * weights_used.structural;
                let replace = match best_file {
                    None => true,
                    Some((prev_row, prev_vec, prev_struct)) => {
                        let prev_combined =
                            prev_vec * weights_used.vector + prev_struct * weights_used.structural;
                        f_combined > prev_combined
                            || ((f_combined - prev_combined).abs() <= f64::EPSILON
                                && file_row.path_at_commit < prev_row.path_at_commit)
                    }
                };
                if replace {
                    best_file = Some((file_row, f_vec, f_struct));
                }
            }

            let (chosen_path, chosen_file_id, chosen_diff, granularity, vec_score, struct_score) =
                match best_file {
                    Some((row, f_vec, f_struct)) if f_vec > commit_vec || f_struct > msg_struct => {
                        (
                            Some(row.path_at_commit.clone()),
                            Some(row.file_id.clone()),
                            row.diff_summary.as_deref(),
                            EvidenceGranularity::CommitFile,
                            commit_vec.max(f_vec),
                            msg_struct.max(f_struct),
                        )
                    }
                    _ => (
                        None,
                        None,
                        None,
                        EvidenceGranularity::Commit,
                        commit_vec,
                        msg_struct,
                    ),
                };

            if !passes_relevance_gate(
                provider.provider_id(),
                ctx.vector_active,
                vec_score,
                struct_score,
            ) {
                continue;
            }

            let partial = PartialScores {
                vector: vec_score,
                structural: struct_score,
                lineage: 0.0,
                temporal: temp_score,
            };
            let score = combine_scores(partial, weights_used);
            if score < MIN_RELEVANCE_FLOOR {
                continue;
            }

            let fragment =
                build_fragment(&commit.message_subject, &commit.message_body, chosen_diff);
            evidences.push(Evidence {
                commit_hash: commit.hash.clone(),
                commit_time: commit.authored_at.clone(),
                author_name: commit.author_name.clone(),
                author_email: commit.author_email.clone(),
                is_merge: commit.is_merge,
                path_at_commit: chosen_path,
                file_id: chosen_file_id,
                granularity,
                source: classify_evidence_source(partial, ctx.vector_active),
                fragment,
                score,
                partial_scores: partial,
            });
        }
    }

    evidences.sort_by(compare_evidence_desc);
    let total_candidates = evidences.len();
    evidences.truncate(limit);

    let confidence = classify_confidence(evidences.first(), ctx.index_state);
    let (status, message) = if evidences.is_empty() {
        if ctx.index_state == RetrievalIndexState::NoVectors {
            (
                RetrievalStatus::IncompleteIndex,
                "índice incompleto: no hay embeddings generados ni coincidencias estructurales suficientes.".to_owned(),
            )
        } else {
            (
                RetrievalStatus::NotFound,
                "no encontrado: no se halló evidencia verificable para la consulta.".to_owned(),
            )
        }
    } else if ctx.index_state == RetrievalIndexState::NoVectors {
        (
            RetrievalStatus::IncompleteIndex,
            "índice incompleto: resultados basados en coincidencias estructurales (sin embeddings).".to_owned(),
        )
    } else if ctx.index_state == RetrievalIndexState::Stale {
        (
            RetrievalStatus::Ok,
            format!(
                "Se encontraron {} evidencias verificables sobre índice desactualizado (stale); confianza acotada como máximo a media.",
                evidences.len()
            ),
        )
    } else {
        (
            RetrievalStatus::Ok,
            format!(
                "Se encontraron {} evidencias verificables.",
                evidences.len()
            ),
        )
    };

    Ok(RetrievalResult {
        api_version: CORE_API_VERSION.to_owned(),
        repo_id: ctx.repo_id,
        query,
        items: evidences,
        confidence,
        status,
        message,
        index_state: ctx.index_state,
        stale_reason: ctx.stale_reason,
        weights_used,
        total_candidates,
    })
}

pub(crate) fn embed_query_vector(
    provider: &dyn EmbeddingProvider,
    text: &str,
) -> Result<Vec<f32>, CoreError> {
    let mut vectors = provider.embed_batch(&[text])?;
    let Some(query_vec) = vectors.pop() else {
        return Err(CoreError::EmbeddingProviderError {
            provider: provider.provider_id().to_owned(),
            message: "El proveedor no devolvió ningún vector para la consulta.".to_owned(),
            retryable: true,
        });
    };
    validate_query_vector(provider.dims(), &query_vec)?;
    Ok(query_vec)
}

pub(crate) fn load_vector_score_maps(
    conn: &mut Connection,
    repo_id: &str,
    query_vec: &[f32],
) -> Result<VectorScoreMaps, CoreError> {
    let store = SqliteVectorStore::new(conn);
    let hits = store.search(repo_id, query_vec, usize::MAX, None)?;

    let mut commit_scores = HashMap::new();
    let mut file_scores = HashMap::new();
    for hit in hits {
        let normalized = f64::from(hit.score).clamp(0.0, 1.0);
        match hit.object_type {
            EmbeddingObjectType::CommitMessage => {
                commit_scores.insert(hit.object_key, normalized);
            }
            EmbeddingObjectType::DiffSummary => {
                file_scores.insert(hit.object_key, normalized);
            }
            EmbeddingObjectType::ModuleBlob => {}
        }
    }
    Ok(VectorScoreMaps {
        commit_scores,
        file_scores,
    })
}

fn passes_relevance_gate(
    provider_id: &str,
    vector_active: bool,
    vector_score: f64,
    structural_score: f64,
) -> bool {
    if structural_score > 0.0 {
        return true;
    }
    if provider_id == DETERMINISTIC_PROVIDER_ID {
        // Feature-hashing vectors do not capture synonyms; require lexical overlap when no
        // semantic embedding model is configured so bucket collisions never fabricate matches.
        return false;
    }
    vector_active && vector_score >= MIN_VECTOR_ONLY_SCORE
}

pub(crate) fn compute_unix_span(commits: &[StoredCommitForRetrieval]) -> (i64, i64) {
    let mut min_ts = i64::MAX;
    let mut max_ts = i64::MIN;
    for commit in commits {
        let ts = parse_iso8601_to_unix_seconds(&commit.authored_at, false).unwrap_or(0);
        if ts < min_ts {
            min_ts = ts;
        }
        if ts > max_ts {
            max_ts = ts;
        }
    }
    if min_ts == i64::MAX {
        (0, 0)
    } else {
        (min_ts, max_ts)
    }
}

fn build_fragment(subject: &str, body: &str, diff_summary: Option<&str>) -> String {
    let subject_trim = subject.trim();
    let body_trim = body.trim();
    let base = if !body_trim.is_empty() {
        format!("{subject_trim}\n{body_trim}")
    } else {
        subject_trim.to_owned()
    };

    let combined = match diff_summary.map(str::trim).filter(|s| !s.is_empty()) {
        Some(diff) if !base.is_empty() => format!("{base}\n{diff}"),
        Some(diff) => diff.to_owned(),
        None => base,
    };

    truncate_utf8(&combined, MAX_FRAGMENT_BYTES)
}

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input[..end].to_owned();
    out.push_str("...");
    out
}

fn evaluate_staleness(
    conn: &Connection,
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
