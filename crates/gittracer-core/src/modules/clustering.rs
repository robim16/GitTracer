use std::collections::{HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::time_utc::parse_iso8601_to_unix_seconds;

/// Commit metadata and touched file identities inside a single module, used for deterministic clustering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleClusterInput {
    pub commit_hash: String,
    pub authored_at_utc: String,
    pub file_ids: Vec<String>,
    pub file_basenames: Vec<String>,
}

/// Persisted-ready deterministic cluster produced by [`build_module_clusters`].
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedCluster {
    pub cluster_id: String,
    pub module_id: String,
    pub label: String,
    pub window_days: u32,
    pub members: Vec<ComputedClusterMember>,
}

/// Single weighted commit membership inside a [`ComputedCluster`].
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedClusterMember {
    pub commit_hash: String,
    pub score: f64,
}

/// Derives a deterministic cluster identifier `clu-<sha256_16>` from `(module_id, sorted_commit_hashes)`.
#[must_use]
pub fn derive_cluster_id(module_id: &str, commit_hashes: &[String]) -> String {
    let mut sorted = commit_hashes.to_vec();
    sorted.sort();

    let mut hasher = Sha256::new();
    hasher.update(module_id.as_bytes());
    hasher.update(b":cluster:");
    for hash in &sorted {
        hasher.update(hash.as_bytes());
        hasher.update(b",");
    }
    let digest = hasher.finalize();

    let mut hex_prefix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        hex_prefix.push(hex_nibble(byte >> 4));
        hex_prefix.push(hex_nibble(byte & 0x0f));
    }
    format!("clu-{hex_prefix}")
}

/// Groups related commits belonging to the same module using deterministic single-linkage:
/// a commit joins an active group when:
/// 1. Its timestamp is within `window_days` UTC days of the most recent commit in the group, AND
/// 2. It shares at least one `file_id` with any member already in the group.
///
/// Only groups with at least 2 commits are returned.
#[must_use]
pub fn build_module_clusters(
    module_id: &str,
    module_name: &str,
    inputs: &[ModuleClusterInput],
    window_days: u32,
) -> Vec<ComputedCluster> {
    if inputs.len() < 2 || window_days == 0 {
        return Vec::new();
    }

    let window_seconds = i64::from(window_days).saturating_mul(86_400);

    let mut items: Vec<(i64, &ModuleClusterInput, HashSet<&str>)> = inputs
        .iter()
        .map(|item| {
            let unix = parse_iso8601_to_unix_seconds(&item.authored_at_utc, false).unwrap_or(0);
            let fids: HashSet<&str> = item.file_ids.iter().map(String::as_str).collect();
            (unix, item, fids)
        })
        .collect();

    items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.commit_hash.cmp(&b.1.commit_hash))
    });

    struct Group<'a> {
        last_unix: i64,
        members: Vec<(i64, &'a ModuleClusterInput, HashSet<&'a str>)>,
        union_files: HashSet<&'a str>,
        file_counts: HashMap<&'a str, usize>,
        basename_by_fid: HashMap<&'a str, &'a str>,
    }

    let mut groups: Vec<Group<'_>> = Vec::new();

    for (unix, item, fids) in items {
        let mut matched_idx: Option<usize> = None;
        for (idx, group) in groups.iter().enumerate().rev() {
            if unix.saturating_sub(group.last_unix) <= window_seconds
                && fids.iter().any(|fid| group.union_files.contains(fid))
            {
                matched_idx = Some(idx);
                break;
            }
        }

        if let Some(idx) = matched_idx {
            let group = &mut groups[idx];
            group.last_unix = group.last_unix.max(unix);
            for (fid, base) in item.file_ids.iter().zip(item.file_basenames.iter()) {
                group
                    .basename_by_fid
                    .entry(fid.as_str())
                    .or_insert(base.as_str());
            }
            for fid in &fids {
                group.union_files.insert(*fid);
                *group.file_counts.entry(*fid).or_insert(0) += 1;
            }
            group.members.push((unix, item, fids));
        } else {
            let mut union_files = HashSet::new();
            let mut file_counts = HashMap::new();
            for fid in &fids {
                union_files.insert(*fid);
                file_counts.insert(*fid, 1);
            }
            let mut basename_by_fid = HashMap::new();
            for (fid, base) in item.file_ids.iter().zip(item.file_basenames.iter()) {
                basename_by_fid.entry(fid.as_str()).or_insert(base.as_str());
            }
            groups.push(Group {
                last_unix: unix,
                members: vec![(unix, item, fids)],
                union_files,
                file_counts,
                basename_by_fid,
            });
        }
    }

    let mut clusters: Vec<ComputedCluster> = Vec::new();
    for group in groups {
        if group.members.len() < 2 {
            continue;
        }

        let hashes: Vec<String> = group
            .members
            .iter()
            .map(|(_, item, _)| item.commit_hash.clone())
            .collect();
        let cluster_id = derive_cluster_id(module_id, &hashes);

        let top_shared_file = group
            .file_counts
            .iter()
            .filter(|(_, count)| **count >= 2)
            .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
            .and_then(|(fid, _)| group.basename_by_fid.get(fid).copied());

        let label = match top_shared_file {
            Some(file_name) => {
                format!(
                    "{module_name} · {file_name} ({} commits)",
                    group.members.len()
                )
            }
            None => format!(
                "{module_name} · {} commits relacionados",
                group.members.len()
            ),
        };

        let first_unix = group.members.first().map_or(0, |(u, _, _)| *u);
        let span = group.last_unix.saturating_sub(first_unix);
        let shared_fids: HashSet<&str> = group
            .file_counts
            .iter()
            .filter(|(_, count)| **count >= 2)
            .map(|(fid, _)| *fid)
            .collect();

        let members: Vec<ComputedClusterMember> = group
            .members
            .iter()
            .enumerate()
            .map(|(i, (unix, item, fids))| {
                let temporal_proximity = if i == 0 {
                    1.0
                } else {
                    let prev_unix = group.members[i - 1].0;
                    let delta = unix.saturating_sub(prev_unix).max(0) as f64;
                    let denom = (window_seconds.max(1)) as f64;
                    (1.0 - (delta / denom)).clamp(0.0, 1.0)
                };
                let _ = span;
                let overlap_ratio = if shared_fids.is_empty() || fids.is_empty() {
                    0.0
                } else {
                    let hit = fids
                        .iter()
                        .filter(|fid| shared_fids.contains(**fid))
                        .count();
                    (hit as f64 / fids.len() as f64).clamp(0.0, 1.0)
                };
                let score = ((0.5 * temporal_proximity) + (0.5 * overlap_ratio)).clamp(0.0, 1.0);
                let rounded = (score * 1000.0).round() / 1000.0;
                ComputedClusterMember {
                    commit_hash: item.commit_hash.clone(),
                    score: rounded,
                }
            })
            .collect();

        clusters.push(ComputedCluster {
            cluster_id,
            module_id: module_id.to_owned(),
            label,
            window_days,
            members,
        });
    }

    clusters
}

const fn hex_nibble(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'a' + (nibble - 10)) as char,
        _ => '0',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ci(hash: &str, at: &str, fids: &[&str], bases: &[&str]) -> ModuleClusterInput {
        ModuleClusterInput {
            commit_hash: hash.to_owned(),
            authored_at_utc: at.to_owned(),
            file_ids: fids.iter().map(|s| (*s).to_owned()).collect(),
            file_basenames: bases.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn groups_overlapping_commits_within_window_and_splits_outside_window() {
        let inputs = vec![
            ci(
                "c1",
                "2026-04-02T10:00:00Z",
                &["f1", "f2"],
                &["lib.rs", "tokens.rs"],
            ),
            ci("c2", "2026-04-03T10:00:00Z", &["f2"], &["tokens.rs"]),
            ci("c3", "2026-04-06T10:00:00Z", &["f1"], &["lib.rs"]),
            ci("c4", "2026-04-20T10:00:00Z", &["f1"], &["lib.rs"]),
            ci("c5", "2026-04-22T10:00:00Z", &["f1"], &["lib.rs"]),
            ci("c6", "2026-05-10T10:00:00Z", &["f9"], &["solo.rs"]),
        ];

        let clusters = build_module_clusters("mod-1", "crates/auth", &inputs, 7);
        assert_eq!(clusters.len(), 2);

        let g1_hashes: Vec<&str> = clusters[0]
            .members
            .iter()
            .map(|m| m.commit_hash.as_str())
            .collect();
        assert_eq!(g1_hashes, vec!["c1", "c2", "c3"]);

        let g2_hashes: Vec<&str> = clusters[1]
            .members
            .iter()
            .map(|m| m.commit_hash.as_str())
            .collect();
        assert_eq!(g2_hashes, vec!["c4", "c5"]);

        for c in &clusters {
            assert!(c.cluster_id.starts_with("clu-"));
            assert!(c.label.contains("crates/auth"));
            for m in &c.members {
                assert!((0.0..=1.0).contains(&m.score));
            }
        }
    }

    #[test]
    fn cluster_id_is_deterministic() {
        let a = derive_cluster_id("mod-x", &["b".to_owned(), "a".to_owned()]);
        let b = derive_cluster_id("mod-x", &["a".to_owned(), "b".to_owned()]);
        assert_eq!(a, b);
    }
}
