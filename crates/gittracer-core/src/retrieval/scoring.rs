use std::cmp::Ordering;
use std::collections::HashSet;

use crate::model::{
    ConfidenceLevel, Evidence, EvidenceSource, PartialScores, RetrievalIndexState, SignalWeights,
    CONFIDENCE_HIGH_THRESHOLD, CONFIDENCE_MEDIUM_THRESHOLD, STRONG_SIGNAL_THRESHOLD,
};

/// Minimum final score for an item to be surfaced as verifiable evidence in `explain_query`.
/// Candidates with zero semantic and zero structural relevance are filtered out to prevent noise.
pub const MIN_RELEVANCE_FLOOR: f64 = 0.05;

/// Extracts deduplicated lowercase alphanumeric tokens from text for bounded lexical scoring.
#[must_use]
pub fn tokenize_for_match(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in
        text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '/' && c != '.' && c != '-')
    {
        let trimmed = raw.trim_matches(|c: char| c == '.' || c == '-' || c == '/');
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if seen.insert(lower.clone()) {
            out.push(lower);
        }
        // Also emit path segments when a token contains `/` so queries like "gamma.txt" match `pkg/core/gamma.txt`.
        if trimmed.contains('/') {
            for seg in trimmed.split('/').filter(|s| !s.is_empty()) {
                let seg_trimmed = seg.trim_matches(|c: char| c == '.' || c == '-');
                if seg_trimmed.is_empty() {
                    continue;
                }
                let seg_lower = seg_trimmed.to_lowercase();
                if seen.insert(seg_lower.clone()) {
                    out.push(seg_lower);
                }
            }
        }
    }
    out
}

/// Computes a bounded `[0.0, 1.0]` structural/lexical match score for a commit/file candidate.
#[must_use]
pub fn lexical_structural_score(
    query_tokens: &[String],
    message_subject: &str,
    message_body: &str,
    path_at_commit: Option<&str>,
    diff_summary: Option<&str>,
) -> f64 {
    if query_tokens.is_empty() {
        return 0.0;
    }

    let subject_lower = message_subject.to_lowercase();
    let body_lower = message_body.to_lowercase();
    let path_lower = path_at_commit.map(str::to_lowercase).unwrap_or_default();
    let diff_lower = diff_summary.map(str::to_lowercase).unwrap_or_default();

    let mut total: f64 = 0.0;
    for token in query_tokens {
        let token_score = if subject_lower.contains(token)
            || (!path_lower.is_empty() && path_lower.contains(token))
        {
            1.0
        } else if !body_lower.is_empty() && body_lower.contains(token) {
            0.8
        } else if !diff_lower.is_empty() && diff_lower.contains(token) {
            0.65
        } else {
            0.0
        };
        total += token_score;
    }

    (total / (query_tokens.len() as f64)).clamp(0.0, 1.0)
}

/// Computes normalized `[0.0, 1.0]` temporal proximity relative to `reference_unix` over `span_seconds`.
#[must_use]
pub fn temporal_proximity_score(commit_unix: i64, reference_unix: i64, span_seconds: i64) -> f64 {
    if span_seconds <= 0 {
        return 1.0;
    }
    let distance = commit_unix.abs_diff(reference_unix) as f64;
    let span = span_seconds as f64;
    (1.0 - (distance / span)).clamp(0.0, 1.0)
}

/// Renormalizes hybrid fusion weights over the signals active for the current query (`RN-01`).
#[must_use]
pub fn renormalize_weights(
    base: SignalWeights,
    vector_active: bool,
    lineage_active: bool,
    temporal_active: bool,
) -> SignalWeights {
    let v = if vector_active { base.vector } else { 0.0 };
    let s = base.structural;
    let l = if lineage_active { base.lineage } else { 0.0 };
    let t = if temporal_active { base.temporal } else { 0.0 };
    let sum = v + s + l + t;

    if sum <= f64::EPSILON {
        return base;
    }

    SignalWeights {
        vector: v / sum,
        structural: s / sum,
        lineage: l / sum,
        temporal: t / sum,
    }
}

/// Combines partial signal scores using the effective normalized weights and clamps to `[0.0, 1.0]`.
#[must_use]
pub fn combine_scores(partial: PartialScores, weights: SignalWeights) -> f64 {
    let raw = partial.vector * weights.vector
        + partial.structural * weights.structural
        + partial.lineage * weights.lineage
        + partial.temporal * weights.temporal;
    if raw.is_nan() {
        0.0
    } else {
        raw.clamp(0.0, 1.0)
    }
}

/// Classifies the contributing source label of an [`Evidence`] item.
#[must_use]
pub fn classify_evidence_source(partial: PartialScores, vector_active: bool) -> EvidenceSource {
    let has_vector = vector_active && partial.vector > 0.0;
    let has_structure = partial.structural > 0.0 || partial.lineage > 0.0;
    match (has_vector, has_structure) {
        (true, true) => EvidenceSource::Hybrid,
        (true, false) => EvidenceSource::Vector,
        (false, _) => EvidenceSource::Structure,
    }
}

/// Classifies retrieval confidence from the top evidence item and observed index state (`RN-02`).
#[must_use]
pub fn classify_confidence(
    top_item: Option<&Evidence>,
    index_state: RetrievalIndexState,
) -> ConfidenceLevel {
    let Some(top) = top_item else {
        return ConfidenceLevel::Low;
    };

    if index_state == RetrievalIndexState::Empty {
        return ConfidenceLevel::Low;
    }

    let has_strong_signal = top.partial_scores.vector >= STRONG_SIGNAL_THRESHOLD
        || top.partial_scores.structural >= STRONG_SIGNAL_THRESHOLD;

    if top.score >= CONFIDENCE_HIGH_THRESHOLD && has_strong_signal {
        if index_state == RetrievalIndexState::Stale {
            ConfidenceLevel::Medium
        } else {
            ConfidenceLevel::High
        }
    } else if top.score >= CONFIDENCE_MEDIUM_THRESHOLD {
        ConfidenceLevel::Medium
    } else {
        ConfidenceLevel::Low
    }
}

/// Comparable ranking key used for deterministic descending tie-breaking.
#[derive(Debug, Clone, Copy)]
pub struct RankKey<'a> {
    pub score: f64,
    pub structural_plus_lineage: f64,
    pub commit_time: &'a str,
    pub commit_hash: &'a str,
}

/// Deterministic tie-breaker for [`Evidence`] ranking:
/// 1. `score` descending
/// 2. `structural + lineage` descending
/// 3. `commit_time` (UTC ISO-8601) descending
/// 4. `commit_hash` ascending
/// 5. `path_at_commit` ascending
#[must_use]
pub fn compare_evidence_desc(a: &Evidence, b: &Evidence) -> Ordering {
    compare_rank_keys_desc(
        RankKey {
            score: a.score,
            structural_plus_lineage: a.partial_scores.structural + a.partial_scores.lineage,
            commit_time: &a.commit_time,
            commit_hash: &a.commit_hash,
        },
        RankKey {
            score: b.score,
            structural_plus_lineage: b.partial_scores.structural + b.partial_scores.lineage,
            commit_time: &b.commit_time,
            commit_hash: &b.commit_hash,
        },
    )
    .then_with(|| a.path_at_commit.cmp(&b.path_at_commit))
}

/// Deterministic tie-breaker comparing two [`RankKey`] values.
#[must_use]
pub fn compare_rank_keys_desc(a: RankKey<'_>, b: RankKey<'_>) -> Ordering {
    let score_ord = compare_f64_desc(a.score, b.score);
    if score_ord != Ordering::Equal {
        return score_ord;
    }
    let sl_ord = compare_f64_desc(a.structural_plus_lineage, b.structural_plus_lineage);
    if sl_ord != Ordering::Equal {
        return sl_ord;
    }
    b.commit_time
        .cmp(a.commit_time)
        .then_with(|| a.commit_hash.cmp(b.commit_hash))
}

fn compare_f64_desc(a: f64, b: f64) -> Ordering {
    let na = if a == 0.0 || a.is_nan() { 0.0 } else { a };
    let nb = if b == 0.0 || b.is_nan() { 0.0 } else { b };
    nb.total_cmp(&na)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EvidenceGranularity;

    #[test]
    fn renormalize_weights_sums_to_one_across_signal_combinations() {
        let base = SignalWeights::default();
        for (v, l, t) in [
            (true, true, true),
            (true, false, true),
            (false, true, true),
            (false, false, true),
            (false, false, false),
        ] {
            let w = renormalize_weights(base, v, l, t);
            let sum = w.vector + w.structural + w.lineage + w.temporal;
            assert!((sum - 1.0).abs() < 1e-6, "sum was {sum} for ({v},{l},{t})");
            if !v {
                assert_eq!(w.vector, 0.0);
            }
            if !l {
                assert_eq!(w.lineage, 0.0);
            }
            if !t {
                assert_eq!(w.temporal, 0.0);
            }
        }
    }

    #[test]
    fn confidence_thresholds_and_stale_cap_follow_rn02() {
        let make_ev = |score: f64, vector: f64, structural: f64| Evidence {
            commit_hash: "a".repeat(40),
            commit_time: "2026-01-01T10:00:00Z".to_owned(),
            author_name: "A".to_owned(),
            author_email: "a@example.com".to_owned(),
            is_merge: false,
            path_at_commit: None,
            file_id: None,
            granularity: EvidenceGranularity::Commit,
            source: EvidenceSource::Hybrid,
            fragment: "msg".to_owned(),
            score,
            partial_scores: PartialScores {
                vector,
                structural,
                lineage: 0.0,
                temporal: 1.0,
            },
        };

        assert_eq!(
            classify_confidence(None, RetrievalIndexState::Fresh),
            ConfidenceLevel::Low
        );
        assert_eq!(
            classify_confidence(Some(&make_ev(0.82, 0.80, 0.70)), RetrievalIndexState::Fresh),
            ConfidenceLevel::High
        );
        // Stale index caps High -> Medium
        assert_eq!(
            classify_confidence(Some(&make_ev(0.82, 0.80, 0.70)), RetrievalIndexState::Stale),
            ConfidenceLevel::Medium
        );
        // High score without any strong semantic or structural signal cannot be High
        assert_eq!(
            classify_confidence(Some(&make_ev(0.76, 0.20, 0.30)), RetrievalIndexState::Fresh),
            ConfidenceLevel::Medium
        );
        assert_eq!(
            classify_confidence(Some(&make_ev(0.45, 0.30, 0.50)), RetrievalIndexState::Fresh),
            ConfidenceLevel::Medium
        );
        assert_eq!(
            classify_confidence(Some(&make_ev(0.44, 0.30, 0.30)), RetrievalIndexState::Fresh),
            ConfidenceLevel::Low
        );
    }

    #[test]
    fn compare_evidence_desc_breaks_ties_deterministically() {
        let base = |hash: &str, time: &str, score: f64, structural: f64, lineage: f64| Evidence {
            commit_hash: hash.to_owned(),
            commit_time: time.to_owned(),
            author_name: "A".to_owned(),
            author_email: "a@example.com".to_owned(),
            is_merge: false,
            path_at_commit: None,
            file_id: None,
            granularity: EvidenceGranularity::Commit,
            source: EvidenceSource::Hybrid,
            fragment: "msg".to_owned(),
            score,
            partial_scores: PartialScores {
                vector: 0.5,
                structural,
                lineage,
                temporal: 0.5,
            },
        };

        let mut items = [
            base("c", "2026-01-03T10:00:00Z", 0.6, 0.2, 0.0),
            base("b", "2026-01-02T10:00:00Z", 0.6, 0.5, 0.0),
            base("d", "2026-01-02T10:00:00Z", 0.6, 0.5, 0.0),
            base("a", "2026-01-01T10:00:00Z", 0.6, 0.5, 0.0),
            base("z", "2026-01-01T10:00:00Z", 0.9, 0.1, 0.0),
        ];

        items.sort_by(compare_evidence_desc);
        let order: Vec<&str> = items.iter().map(|i| i.commit_hash.as_str()).collect();
        assert_eq!(order, vec!["z", "b", "d", "a", "c"]);
    }

    #[test]
    fn lexical_score_weights_subject_and_path_above_body_and_diff() {
        let tokens = tokenize_for_match("pkg/core/gamma.txt milestone");
        assert!(tokens.contains(&"gamma.txt".to_owned()));
        assert!(tokens.contains(&"milestone".to_owned()));

        let high = lexical_structural_score(&["auth".to_owned()], "fix auth bug", "", None, None);
        let mid = lexical_structural_score(
            &["auth".to_owned()],
            "refactor",
            "details about auth",
            None,
            None,
        );
        let low = lexical_structural_score(
            &["auth".to_owned()],
            "refactor",
            "",
            None,
            Some("+ auth_check()"),
        );
        let zero = lexical_structural_score(
            &["nonexistent".to_owned()],
            "refactor",
            "body",
            Some("notes.txt"),
            Some("+ line"),
        );
        assert!(high > mid && mid > low && low > zero);
        assert_eq!(zero, 0.0);
    }
}
