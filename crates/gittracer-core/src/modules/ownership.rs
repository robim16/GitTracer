use std::collections::{HashMap, HashSet};

use crate::model::OwnershipEntry;

/// Single file-touch observation used to compute objective ownership metrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipObservation {
    pub commit_hash: String,
    pub author_name: String,
    pub author_email: String,
    pub authored_at_utc: String,
    pub path_at_commit: String,
}

/// Aggregated ownership calculation output independent of SQLite/Git I/O.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedOwnership {
    pub total_commits: u64,
    pub total_file_touches: u64,
    pub authors: Vec<OwnershipEntry>,
}

struct AuthorAccumulator {
    author_email: String,
    display_name: String,
    latest_commit_key: (String, String),
    first_commit_at_utc: String,
    last_commit_at_utc: String,
    commits: HashSet<String>,
    file_touches: u64,
}

/// Computes objective ownership statistics grouped by normalized lowercase `author_email`.
///
/// Formula:
/// - `commit_share_pct = unique_commits / total_commits * 100.0` (0.0 when empty)
/// - `file_touch_share_pct = files_touched / total_file_touches * 100.0` (0.0 when empty)
/// - `ownership_score = 0.5 * commit_share_pct + 0.5 * file_touch_share_pct`
///
/// Results are sorted deterministically by `ownership_score DESC`, `unique_commits DESC`,
/// `author_email ASC`.
#[must_use]
pub fn compute_ownership(observations: &[OwnershipObservation]) -> ComputedOwnership {
    if observations.is_empty() {
        return ComputedOwnership {
            total_commits: 0,
            total_file_touches: 0,
            authors: Vec::new(),
        };
    }

    let mut all_commits: HashSet<&str> = HashSet::new();
    let mut by_email: HashMap<String, AuthorAccumulator> = HashMap::new();
    let mut total_file_touches: u64 = 0;

    for obs in observations {
        let email = obs.author_email.trim().to_ascii_lowercase();
        all_commits.insert(obs.commit_hash.as_str());
        total_file_touches += 1;

        let commit_key = (obs.authored_at_utc.clone(), obs.commit_hash.clone());
        match by_email.get_mut(&email) {
            Some(acc) => {
                acc.commits.insert(obs.commit_hash.clone());
                acc.file_touches += 1;
                if obs.authored_at_utc < acc.first_commit_at_utc {
                    acc.first_commit_at_utc = obs.authored_at_utc.clone();
                }
                if obs.authored_at_utc > acc.last_commit_at_utc {
                    acc.last_commit_at_utc = obs.authored_at_utc.clone();
                }
                if commit_key > acc.latest_commit_key {
                    acc.latest_commit_key = commit_key;
                    acc.display_name = obs.author_name.clone();
                }
            }
            None => {
                let mut commits = HashSet::new();
                commits.insert(obs.commit_hash.clone());
                by_email.insert(
                    email.clone(),
                    AuthorAccumulator {
                        author_email: email,
                        display_name: obs.author_name.clone(),
                        latest_commit_key: commit_key,
                        first_commit_at_utc: obs.authored_at_utc.clone(),
                        last_commit_at_utc: obs.authored_at_utc.clone(),
                        commits,
                        file_touches: 1,
                    },
                );
            }
        }
    }

    let total_commits = u64::try_from(all_commits.len()).unwrap_or(0);
    let total_commits_f = total_commits as f64;
    let total_touches_f = total_file_touches as f64;

    let mut authors: Vec<OwnershipEntry> = by_email
        .into_values()
        .map(|acc| {
            let unique_commits = u64::try_from(acc.commits.len()).unwrap_or(0);
            let commit_share_pct = if total_commits > 0 {
                (unique_commits as f64 / total_commits_f) * 100.0
            } else {
                0.0
            };
            let file_touch_share_pct = if total_file_touches > 0 {
                (acc.file_touches as f64 / total_touches_f) * 100.0
            } else {
                0.0
            };
            let ownership_score = 0.5 * commit_share_pct + 0.5 * file_touch_share_pct;

            OwnershipEntry {
                author_email: acc.author_email,
                display_name: acc.display_name,
                unique_commits,
                files_touched: acc.file_touches,
                commit_share_pct: round_2(commit_share_pct),
                file_touch_share_pct: round_2(file_touch_share_pct),
                ownership_score: round_2(ownership_score),
                first_commit_at_utc: acc.first_commit_at_utc,
                last_commit_at_utc: acc.last_commit_at_utc,
            }
        })
        .collect();

    authors.sort_by(|a, b| {
        b.ownership_score
            .total_cmp(&a.ownership_score)
            .then_with(|| b.unique_commits.cmp(&a.unique_commits))
            .then_with(|| a.author_email.cmp(&b.author_email))
    });

    ComputedOwnership {
        total_commits,
        total_file_touches,
        authors,
    }
}

fn round_2(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(commit: &str, name: &str, email: &str, at: &str, path: &str) -> OwnershipObservation {
        OwnershipObservation {
            commit_hash: commit.to_owned(),
            author_name: name.to_owned(),
            author_email: email.to_owned(),
            authored_at_utc: at.to_owned(),
            path_at_commit: path.to_owned(),
        }
    }

    #[test]
    fn empty_observations_return_zero_totals_and_no_nan() {
        let out = compute_ownership(&[]);
        assert_eq!(out.total_commits, 0);
        assert_eq!(out.total_file_touches, 0);
        assert!(out.authors.is_empty());
    }

    #[test]
    fn consolidates_mixed_case_email_and_keeps_distinct_emails_separate() {
        let data = vec![
            obs(
                "c1",
                "Alice Old",
                "alice@gittracer.dev",
                "2026-04-01T10:00:00Z",
                "a.rs",
            ),
            obs(
                "c1",
                "Alice Old",
                "alice@gittracer.dev",
                "2026-04-01T10:00:00Z",
                "b.rs",
            ),
            obs(
                "c2",
                "Alice New",
                "Alice@GitTracer.dev",
                "2026-04-02T10:00:00Z",
                "a.rs",
            ),
            obs(
                "c3",
                "Alice New",
                "alice.alt@external.dev",
                "2026-04-03T10:00:00Z",
                "a.rs",
            ),
        ];

        let out = compute_ownership(&data);
        assert_eq!(out.total_commits, 3);
        assert_eq!(out.total_file_touches, 4);
        assert_eq!(out.authors.len(), 2);

        let primary = &out.authors[0];
        assert_eq!(primary.author_email, "alice@gittracer.dev");
        assert_eq!(primary.display_name, "Alice New");
        assert_eq!(primary.unique_commits, 2);
        assert_eq!(primary.files_touched, 3);
        assert_eq!(primary.first_commit_at_utc, "2026-04-01T10:00:00Z");
        assert_eq!(primary.last_commit_at_utc, "2026-04-02T10:00:00Z");

        let alt = &out.authors[1];
        assert_eq!(alt.author_email, "alice.alt@external.dev");
        assert_eq!(alt.unique_commits, 1);
        assert_eq!(alt.files_touched, 1);

        let score_sum: f64 = out.authors.iter().map(|a| a.ownership_score).sum();
        assert!((score_sum - 100.0).abs() <= 0.02, "sum={score_sum}");
    }

    #[test]
    fn tie_breaks_deterministically_by_email() {
        let data = vec![
            obs(
                "c1",
                "Zed",
                "zed@example.com",
                "2026-04-01T10:00:00Z",
                "a.rs",
            ),
            obs(
                "c2",
                "Ada",
                "ada@example.com",
                "2026-04-02T10:00:00Z",
                "a.rs",
            ),
        ];
        let out = compute_ownership(&data);
        assert_eq!(out.authors[0].author_email, "ada@example.com");
        assert_eq!(out.authors[1].author_email, "zed@example.com");
        assert_eq!(out.authors[0].ownership_score, 50.0);
        assert_eq!(out.authors[1].ownership_score, 50.0);
    }
}
