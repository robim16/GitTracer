use std::collections::{HashMap, HashSet, VecDeque};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::CoreError;
use crate::model::{ChangeType, CommitFileSummary, FileHistoryEntry, IndexedFileSummary};

/// Resolved file metadata returned by lineage lookup.
#[derive(Debug, Clone)]
pub struct ResolvedFileHistory {
    pub file_id: String,
    pub resolved_current_path: String,
    pub is_deleted: bool,
    pub has_multiple_lineages_for_path: bool,
    pub entries: Vec<FileHistoryEntry>,
}

/// Raw commit metadata and affected files fetched from SQLite.
#[derive(Debug, Clone)]
pub struct StoredCommitSummary {
    pub hash: String,
    pub parent_hashes: Vec<String>,
    pub is_merge: bool,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub message_subject: String,
    pub message_body: String,
    pub files: Vec<CommitFileSummary>,
}

struct FileCandidate {
    file_id: String,
    current_path: String,
    is_deleted: bool,
    latest_commit: String,
    latest_authored_at: String,
}

/// Queries the history of `normalized_path` in strictly read-only mode.
pub fn query_file_history(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    normalized_path: &str,
    follow_renames: bool,
) -> Result<ResolvedFileHistory, CoreError> {
    if follow_renames {
        query_history_following_renames(conn, repo_id, schema_version, normalized_path)
    } else {
        query_history_exact_path(conn, repo_id, normalized_path)
    }
}

fn query_history_following_renames(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    normalized_path: &str,
) -> Result<ResolvedFileHistory, CoreError> {
    let mut candidate_ids: HashSet<String> = HashSet::new();

    if schema_version >= 3 {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT file_id FROM file_path_history WHERE repo_id = ?1 AND path = ?2;",
            )
            .map_err(|err| io_err("prepare_lookup_path_history", err))?;
        let rows = stmt
            .query_map(params![repo_id, normalized_path], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|err| io_err("query_lookup_path_history", err))?;
        for row in rows {
            candidate_ids.insert(row.map_err(|err| io_err("read_path_history_file_id", err))?);
        }
    }

    {
        let mut stmt = conn
            .prepare("SELECT DISTINCT file_id FROM files WHERE repo_id = ?1 AND current_path = ?2;")
            .map_err(|err| io_err("prepare_lookup_files_path", err))?;
        let rows = stmt
            .query_map(params![repo_id, normalized_path], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|err| io_err("query_lookup_files_path", err))?;
        for row in rows {
            candidate_ids.insert(row.map_err(|err| io_err("read_files_file_id", err))?);
        }
    }

    if candidate_ids.is_empty() {
        return Err(CoreError::PathNotFound {
            path: normalized_path.to_owned(),
        });
    }

    let has_multiple = candidate_ids.len() > 1;
    let mut candidates: Vec<FileCandidate> = Vec::with_capacity(candidate_ids.len());
    for fid in candidate_ids {
        let meta = fetch_file_candidate(conn, repo_id, schema_version, &fid)?;
        if let Some(candidate) = meta {
            candidates.push(candidate);
        }
    }

    if candidates.is_empty() {
        return Err(CoreError::PathNotFound {
            path: normalized_path.to_owned(),
        });
    }

    let chosen = if candidates.len() == 1 {
        candidates.remove(0)
    } else {
        let topo_ranks = load_topological_ranks(conn, repo_id)?;
        candidates.sort_by(|a, b| {
            b.latest_authored_at
                .cmp(&a.latest_authored_at)
                .then_with(|| {
                    topo_ranks
                        .get(&b.latest_commit)
                        .unwrap_or(&0)
                        .cmp(topo_ranks.get(&a.latest_commit).unwrap_or(&0))
                })
                .then_with(|| b.latest_commit.cmp(&a.latest_commit))
                .then_with(|| b.file_id.cmp(&a.file_id))
        });
        candidates.remove(0)
    };

    let mut entries = fetch_entries_for_file_id(conn, repo_id, schema_version, &chosen.file_id)?;
    sort_entries_descending(conn, repo_id, &mut entries)?;

    Ok(ResolvedFileHistory {
        file_id: chosen.file_id,
        resolved_current_path: chosen.current_path,
        is_deleted: chosen.is_deleted,
        has_multiple_lineages_for_path: has_multiple,
        entries,
    })
}

fn query_history_exact_path(
    conn: &Connection,
    repo_id: &str,
    normalized_path: &str,
) -> Result<ResolvedFileHistory, CoreError> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT c.hash, c.parent_hashes_json, c.is_merge, c.author_name, c.author_email,
                   c.authored_at, c.message_subject, cf.path_at_commit, cf.old_path_at_commit,
                   cf.change_type, cf.file_id
            FROM commit_files cf
            INNER JOIN commits c ON c.hash = cf.commit_hash
            WHERE c.repo_id = ?1 AND cf.path_at_commit = ?2;
            "#,
        )
        .map_err(|err| io_err("prepare_exact_path_history", err))?;

    let mut file_ids: HashSet<String> = HashSet::new();
    let mut rows_with_fid: Vec<(FileHistoryEntry, String)> = Vec::new();
    let rows = stmt
        .query_map(params![repo_id, normalized_path], |row| {
            let parents_json: String = row.get(1)?;
            let is_merge_int: i64 = row.get(2)?;
            let change_type_raw: String = row.get(9)?;
            let fid: String = row.get(10)?;
            Ok((
                FileHistoryEntry {
                    commit_hash: row.get(0)?,
                    parent_hashes: parse_parent_hashes(&parents_json),
                    is_merge: is_merge_int != 0,
                    author_name: row.get(3)?,
                    author_email: row.get(4)?,
                    authored_at: row.get(5)?,
                    message_subject: row.get(6)?,
                    path_at_commit: row.get(7)?,
                    old_path_at_commit: row.get(8)?,
                    change_type: parse_change_type(&change_type_raw),
                },
                fid,
            ))
        })
        .map_err(|err| io_err("query_exact_path_history", err))?;

    for row in rows {
        let (entry, fid) = row.map_err(|err| io_err("read_exact_path_history_row", err))?;
        file_ids.insert(fid.clone());
        rows_with_fid.push((entry, fid));
    }

    if rows_with_fid.is_empty() {
        return Err(CoreError::PathNotFound {
            path: normalized_path.to_owned(),
        });
    }

    let has_ties = {
        let mut seen_times = HashSet::new();
        rows_with_fid
            .iter()
            .any(|(entry, _)| !seen_times.insert(entry.authored_at.as_str()))
    };
    let topo_ranks = if has_ties {
        load_topological_ranks(conn, repo_id)?
    } else {
        HashMap::new()
    };

    rows_with_fid.sort_by(|(a, _), (b, _)| compare_entries_desc(a, b, &topo_ranks));

    let primary_fid = rows_with_fid[0].1.clone();
    let (resolved_current_path, is_deleted) = conn
        .query_row(
            "SELECT current_path, is_deleted FROM files WHERE repo_id = ?1 AND file_id = ?2;",
            params![repo_id, primary_fid],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .optional()
        .map_err(|err| io_err("read_exact_path_file_meta", err))?
        .unwrap_or_else(|| (normalized_path.to_owned(), false));

    let entries = rows_with_fid.into_iter().map(|(e, _)| e).collect();

    Ok(ResolvedFileHistory {
        file_id: primary_fid,
        resolved_current_path,
        is_deleted,
        has_multiple_lineages_for_path: file_ids.len() > 1,
        entries,
    })
}

/// Resolves a commit by full 40-char hash or unique prefix (`7..=40` hex chars) and loads its files.
pub fn query_commit_summary(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    normalized_hash: &str,
) -> Result<StoredCommitSummary, CoreError> {
    let matches: Vec<StoredCommitSummary> = if normalized_hash.len() == 40 {
        let row = conn
            .query_row(
                r#"
                SELECT hash, parent_hashes_json, is_merge, author_name, author_email,
                       authored_at, message_subject, message_body
                FROM commits
                WHERE repo_id = ?1 AND hash = ?2;
                "#,
                params![repo_id, normalized_hash],
                map_commit_summary_row,
            )
            .optional()
            .map_err(|err| io_err("query_commit_exact", err))?;
        row.into_iter().collect()
    } else {
        let pattern = format!("{normalized_hash}%");
        let mut stmt = conn
            .prepare(
                r#"
                SELECT hash, parent_hashes_json, is_merge, author_name, author_email,
                       authored_at, message_subject, message_body
                FROM commits
                WHERE repo_id = ?1 AND hash LIKE ?2
                ORDER BY hash ASC
                LIMIT 2;
                "#,
            )
            .map_err(|err| io_err("prepare_commit_prefix", err))?;
        let rows = stmt
            .query_map(params![repo_id, pattern], map_commit_summary_row)
            .map_err(|err| io_err("query_commit_prefix", err))?;
        let mut collected = Vec::new();
        for row in rows {
            collected.push(row.map_err(|err| io_err("read_commit_prefix_row", err))?);
        }
        collected
    };

    let mut summary = match matches.len() {
        0 => {
            return Err(CoreError::CommitNotFound {
                hash: normalized_hash.to_owned(),
            });
        }
        1 => matches
            .into_iter()
            .next()
            .ok_or_else(|| CoreError::CommitNotFound {
                hash: normalized_hash.to_owned(),
            })?,
        _ => {
            return Err(CoreError::InvalidCommitHash {
                hash: normalized_hash.to_owned(),
                reason: "El prefijo de hash es ambiguo y coincide con múltiples commits."
                    .to_owned(),
            });
        }
    };

    let files_sql = if schema_version >= 3 {
        r#"
        SELECT file_id, path_at_commit, old_path_at_commit, change_type, diff_summary
        FROM commit_files
        WHERE commit_hash = ?1
        ORDER BY path_at_commit ASC;
        "#
    } else {
        r#"
        SELECT file_id, path_at_commit, NULL, change_type, diff_summary
        FROM commit_files
        WHERE commit_hash = ?1
        ORDER BY path_at_commit ASC;
        "#
    };

    let mut stmt = conn
        .prepare(files_sql)
        .map_err(|err| io_err("prepare_commit_files_summary", err))?;
    let rows = stmt
        .query_map([summary.hash.as_str()], |row| {
            let change_type_raw: String = row.get(3)?;
            Ok(CommitFileSummary {
                file_id: row.get(0)?,
                path_at_commit: row.get(1)?,
                old_path_at_commit: row.get(2)?,
                change_type: parse_change_type(&change_type_raw),
                diff_summary: row.get(4)?,
            })
        })
        .map_err(|err| io_err("query_commit_files_summary", err))?;

    for row in rows {
        summary
            .files
            .push(row.map_err(|err| io_err("read_commit_file_summary_row", err))?);
    }

    Ok(summary)
}

fn fetch_file_candidate(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    file_id: &str,
) -> Result<Option<FileCandidate>, CoreError> {
    let sql = if schema_version >= 3 {
        r#"
        SELECT f.file_id, f.current_path, f.is_deleted, f.last_seen_commit,
               COALESCE(c.authored_at, '')
        FROM files f
        LEFT JOIN commits c ON c.hash = f.last_seen_commit
        WHERE f.repo_id = ?1 AND f.file_id = ?2;
        "#
    } else {
        r#"
        SELECT f.file_id, f.current_path, 0, f.last_seen_commit,
               COALESCE(c.authored_at, '')
        FROM files f
        LEFT JOIN commits c ON c.hash = f.last_seen_commit
        WHERE f.repo_id = ?1 AND f.file_id = ?2;
        "#
    };

    conn.query_row(sql, params![repo_id, file_id], |row| {
        Ok(FileCandidate {
            file_id: row.get(0)?,
            current_path: row.get(1)?,
            is_deleted: row.get::<_, i64>(2)? != 0,
            latest_commit: row.get(3)?,
            latest_authored_at: row.get(4)?,
        })
    })
    .optional()
    .map_err(|err| io_err("fetch_file_candidate", err))
}

fn fetch_entries_for_file_id(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    file_id: &str,
) -> Result<Vec<FileHistoryEntry>, CoreError> {
    let sql = if schema_version >= 3 {
        r#"
        SELECT c.hash, c.parent_hashes_json, c.is_merge, c.author_name, c.author_email,
               c.authored_at, c.message_subject, cf.path_at_commit, cf.old_path_at_commit,
               cf.change_type
        FROM commit_files cf
        INNER JOIN commits c ON c.hash = cf.commit_hash
        WHERE c.repo_id = ?1 AND cf.file_id = ?2;
        "#
    } else {
        r#"
        SELECT c.hash, c.parent_hashes_json, c.is_merge, c.author_name, c.author_email,
               c.authored_at, c.message_subject, cf.path_at_commit, NULL,
               cf.change_type
        FROM commit_files cf
        INNER JOIN commits c ON c.hash = cf.commit_hash
        WHERE c.repo_id = ?1 AND cf.file_id = ?2;
        "#
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|err| io_err("prepare_file_entries", err))?;
    let rows = stmt
        .query_map(params![repo_id, file_id], |row| {
            let parents_json: String = row.get(1)?;
            let is_merge_int: i64 = row.get(2)?;
            let change_type_raw: String = row.get(9)?;
            Ok(FileHistoryEntry {
                commit_hash: row.get(0)?,
                parent_hashes: parse_parent_hashes(&parents_json),
                is_merge: is_merge_int != 0,
                author_name: row.get(3)?,
                author_email: row.get(4)?,
                authored_at: row.get(5)?,
                message_subject: row.get(6)?,
                path_at_commit: row.get(7)?,
                old_path_at_commit: row.get(8)?,
                change_type: parse_change_type(&change_type_raw),
            })
        })
        .map_err(|err| io_err("query_file_entries", err))?;

    let mut entries = Vec::new();
    for row in rows {
        entries.push(row.map_err(|err| io_err("read_file_entry_row", err))?);
    }
    Ok(entries)
}

fn sort_entries_descending(
    conn: &Connection,
    repo_id: &str,
    entries: &mut [FileHistoryEntry],
) -> Result<(), CoreError> {
    let has_ties = {
        let mut seen = HashSet::new();
        entries
            .iter()
            .any(|entry| !seen.insert(entry.authored_at.as_str()))
    };
    let topo_ranks = if has_ties {
        load_topological_ranks(conn, repo_id)?
    } else {
        HashMap::new()
    };

    entries.sort_by(|a, b| compare_entries_desc(a, b, &topo_ranks));
    Ok(())
}

fn compare_entries_desc(
    a: &FileHistoryEntry,
    b: &FileHistoryEntry,
    topo_ranks: &HashMap<String, usize>,
) -> std::cmp::Ordering {
    b.authored_at
        .cmp(&a.authored_at)
        .then_with(|| {
            topo_ranks
                .get(&b.commit_hash)
                .unwrap_or(&0)
                .cmp(topo_ranks.get(&a.commit_hash).unwrap_or(&0))
        })
        .then_with(|| b.commit_hash.cmp(&a.commit_hash))
}

/// Computes a deterministic topological depth rank for commits in the repository (roots = 0,
/// children strictly greater than parents) to break timestamp ties consistently.
fn load_topological_ranks(
    conn: &Connection,
    repo_id: &str,
) -> Result<HashMap<String, usize>, CoreError> {
    let mut stmt = conn
        .prepare("SELECT hash, parent_hashes_json FROM commits WHERE repo_id = ?1;")
        .map_err(|err| io_err("prepare_topo_commits", err))?;

    let mut parents_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut in_degree: HashMap<String, usize> = HashMap::new();

    let rows = stmt
        .query_map([repo_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| io_err("query_topo_commits", err))?;

    for row in rows {
        let (hash, parents_json) = row.map_err(|err| io_err("read_topo_commit", err))?;
        let parents = parse_parent_hashes(&parents_json);
        in_degree.entry(hash.clone()).or_insert(0);
        for parent in &parents {
            children_map
                .entry(parent.clone())
                .or_default()
                .push(hash.clone());
        }
        parents_map.insert(hash, parents);
    }

    for (hash, parents) in &parents_map {
        let known_parents = parents
            .iter()
            .filter(|parent| parents_map.contains_key(parent.as_str()))
            .count();
        in_degree.insert(hash.clone(), known_parents);
    }

    let mut queue: VecDeque<String> = in_degree
        .iter()
        .filter_map(|(hash, deg)| if *deg == 0 { Some(hash.clone()) } else { None })
        .collect();
    let mut ranks: HashMap<String, usize> = HashMap::with_capacity(parents_map.len());
    let mut visited_order: usize = 0;

    while let Some(node) = queue.pop_front() {
        ranks.insert(node.clone(), visited_order);
        visited_order += 1;
        if let Some(children) = children_map.get(&node) {
            for child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(child.clone());
                    }
                }
            }
        }
    }

    Ok(ranks)
}

fn map_commit_summary_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredCommitSummary> {
    let parents_json: String = row.get(1)?;
    let is_merge_int: i64 = row.get(2)?;
    Ok(StoredCommitSummary {
        hash: row.get(0)?,
        parent_hashes: parse_parent_hashes(&parents_json),
        is_merge: is_merge_int != 0,
        author_name: row.get(3)?,
        author_email: row.get(4)?,
        authored_at: row.get(5)?,
        message_subject: row.get(6)?,
        message_body: row.get(7)?,
        files: Vec::new(),
    })
}

fn parse_parent_hashes(raw_json: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw_json).unwrap_or_default()
}

fn parse_change_type(raw: &str) -> ChangeType {
    match raw {
        "add" => ChangeType::Add,
        "del" => ChangeType::Del,
        "rename" => ChangeType::Rename,
        _ => ChangeType::Mod,
    }
}

/// Minimal commit projection loaded once per retrieval query to avoid N+1 SQL reads.
#[derive(Debug, Clone)]
pub struct StoredCommitForRetrieval {
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub message_subject: String,
    pub message_body: String,
    pub is_merge: bool,
}

/// Minimal `commit_files` projection loaded once per retrieval query.
#[derive(Debug, Clone)]
pub struct StoredCommitFileForRetrieval {
    pub commit_hash: String,
    pub file_id: String,
    pub path_at_commit: String,
    pub diff_summary: Option<String>,
    pub change_type: ChangeType,
}

/// Counts indexed commits belonging to `repo_id`.
pub fn count_commits_for_repo(conn: &Connection, repo_id: &str) -> Result<u64, CoreError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM commits WHERE repo_id = ?1;",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|err| io_err("count_commits_for_repo", err))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Resolves deterministic `file_id`s associated with a normalized repository-relative path.
///
/// When `follow_renames` is `true`, searches both `file_path_history` and `files` so querying
/// either a current path or any historical path resolves the full lineage `file_id`(s).
/// Returns [`CoreError::PathNotFound`] if no record matches.
pub fn resolve_file_ids_for_path(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
    normalized_path: &str,
    follow_renames: bool,
) -> Result<Vec<String>, CoreError> {
    let mut ids: HashSet<String> = HashSet::new();

    if follow_renames {
        if schema_version >= 3 {
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT file_id FROM file_path_history WHERE repo_id = ?1 AND path = ?2;",
                )
                .map_err(|err| io_err("prepare_resolve_fph_ids", err))?;
            let rows = stmt
                .query_map(params![repo_id, normalized_path], |row| {
                    row.get::<_, String>(0)
                })
                .map_err(|err| io_err("query_resolve_fph_ids", err))?;
            for row in rows {
                ids.insert(row.map_err(|err| io_err("read_resolve_fph_id", err))?);
            }
        }
        let mut stmt = conn
            .prepare("SELECT DISTINCT file_id FROM files WHERE repo_id = ?1 AND current_path = ?2;")
            .map_err(|err| io_err("prepare_resolve_files_ids", err))?;
        let rows = stmt
            .query_map(params![repo_id, normalized_path], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|err| io_err("query_resolve_files_ids", err))?;
        for row in rows {
            ids.insert(row.map_err(|err| io_err("read_resolve_files_id", err))?);
        }
    } else {
        let mut stmt = conn
            .prepare(
                r#"
                SELECT DISTINCT cf.file_id
                FROM commit_files cf
                INNER JOIN commits c ON c.hash = cf.commit_hash
                WHERE c.repo_id = ?1 AND cf.path_at_commit = ?2;
                "#,
            )
            .map_err(|err| io_err("prepare_resolve_exact_ids", err))?;
        let rows = stmt
            .query_map(params![repo_id, normalized_path], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|err| io_err("query_resolve_exact_ids", err))?;
        for row in rows {
            ids.insert(row.map_err(|err| io_err("read_resolve_exact_id", err))?);
        }
    }

    if ids.is_empty() {
        return Err(CoreError::PathNotFound {
            path: normalized_path.to_owned(),
        });
    }

    let mut sorted: Vec<String> = ids.into_iter().collect();
    sorted.sort();
    Ok(sorted)
}

/// Loads commits matching the hard `AND` filters in a single read-only SQLite query.
pub fn load_filtered_commits(
    conn: &Connection,
    repo_id: &str,
    author_lower: Option<&str>,
    from_iso_utc: Option<&str>,
    to_iso_utc: Option<&str>,
) -> Result<Vec<StoredCommitForRetrieval>, CoreError> {
    let mut sql = String::from(
        r#"
        SELECT hash, author_name, author_email, authored_at, message_subject, message_body, is_merge
        FROM commits
        WHERE repo_id = ?1
        "#,
    );
    let mut dyn_params: Vec<String> = vec![repo_id.to_owned()];

    if let Some(author) = author_lower {
        let idx = dyn_params.len() + 1;
        sql.push_str(&format!(
            " AND (LOWER(author_name) LIKE ?{idx} OR LOWER(author_email) LIKE ?{idx})"
        ));
        dyn_params.push(format!("%{author}%"));
    }
    if let Some(from) = from_iso_utc {
        let idx = dyn_params.len() + 1;
        sql.push_str(&format!(" AND authored_at >= ?{idx}"));
        dyn_params.push(from.to_owned());
    }
    if let Some(to) = to_iso_utc {
        let idx = dyn_params.len() + 1;
        sql.push_str(&format!(" AND authored_at <= ?{idx}"));
        dyn_params.push(to.to_owned());
    }
    sql.push_str(" ORDER BY authored_at DESC, hash ASC;");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|err| io_err("prepare_load_filtered_commits", err))?;

    let param_refs: Vec<&dyn rusqlite::ToSql> = dyn_params
        .iter()
        .map(|s| s as &dyn rusqlite::ToSql)
        .collect();
    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let is_merge_int: i64 = row.get(6)?;
            Ok(StoredCommitForRetrieval {
                hash: row.get(0)?,
                author_name: row.get(1)?,
                author_email: row.get(2)?,
                authored_at: row.get(3)?,
                message_subject: row.get(4)?,
                message_body: row.get(5)?,
                is_merge: is_merge_int != 0,
            })
        })
        .map_err(|err| io_err("query_load_filtered_commits", err))?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| io_err("read_filtered_commit_row", err))?);
    }
    Ok(out)
}

/// Loads all `commit_files` rows belonging to `repo_id` in a single query ordered deterministically.
pub fn load_commit_files_for_repo(
    conn: &Connection,
    repo_id: &str,
) -> Result<Vec<StoredCommitFileForRetrieval>, CoreError> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT cf.commit_hash, cf.file_id, cf.path_at_commit, cf.diff_summary, cf.change_type
            FROM commit_files cf
            INNER JOIN commits c ON c.hash = cf.commit_hash
            WHERE c.repo_id = ?1
            ORDER BY cf.commit_hash ASC, cf.path_at_commit ASC;
            "#,
        )
        .map_err(|err| io_err("prepare_load_commit_files_for_repo", err))?;

    let rows = stmt
        .query_map([repo_id], |row| {
            let change_type_raw: String = row.get(4)?;
            Ok(StoredCommitFileForRetrieval {
                commit_hash: row.get(0)?,
                file_id: row.get(1)?,
                path_at_commit: row.get(2)?,
                diff_summary: row.get(3)?,
                change_type: parse_change_type(&change_type_raw),
            })
        })
        .map_err(|err| io_err("query_load_commit_files_for_repo", err))?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| io_err("read_commit_file_retrieval_row", err))?);
    }
    Ok(out)
}

/// Resolves a full 40-char commit hash or unique prefix (`7..=40` hex chars) inside `repo_id`.
pub fn resolve_commit_hash_strict(
    conn: &Connection,
    repo_id: &str,
    normalized_hash: &str,
) -> Result<String, CoreError> {
    let matches: Vec<String> = if normalized_hash.len() == 40 {
        conn.query_row(
            "SELECT hash FROM commits WHERE repo_id = ?1 AND hash = ?2;",
            params![repo_id, normalized_hash],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|err| io_err("resolve_commit_exact", err))?
        .into_iter()
        .collect()
    } else {
        let pattern = format!("{normalized_hash}%");
        let mut stmt = conn
            .prepare(
                "SELECT hash FROM commits WHERE repo_id = ?1 AND hash LIKE ?2 ORDER BY hash ASC LIMIT 2;",
            )
            .map_err(|err| io_err("prepare_resolve_commit_prefix", err))?;
        let rows = stmt
            .query_map(params![repo_id, pattern], |row| row.get::<_, String>(0))
            .map_err(|err| io_err("query_resolve_commit_prefix", err))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|err| io_err("read_resolve_commit_prefix", err))?);
        }
        out
    };

    match matches.len() {
        0 => Err(CoreError::CommitNotFound {
            hash: normalized_hash.to_owned(),
        }),
        1 => matches
            .into_iter()
            .next()
            .ok_or_else(|| CoreError::CommitNotFound {
                hash: normalized_hash.to_owned(),
            }),
        _ => Err(CoreError::InvalidCommitHash {
            hash: normalized_hash.to_owned(),
            reason: "El prefijo de hash es ambiguo y coincide con múltiples commits.".to_owned(),
        }),
    }
}

/// Lists all indexed file lineages stored in `files` ordered deterministically by
/// `is_deleted ASC, current_path ASC, file_id ASC`.
pub fn query_indexed_files(
    conn: &Connection,
    repo_id: &str,
    schema_version: u32,
) -> Result<Vec<IndexedFileSummary>, CoreError> {
    let sql = if schema_version >= 3 {
        r#"
        SELECT file_id, current_path, is_deleted, last_seen_commit
        FROM files
        WHERE repo_id = ?1
        ORDER BY is_deleted ASC, current_path ASC, file_id ASC;
        "#
    } else {
        r#"
        SELECT file_id, current_path, 0, last_seen_commit
        FROM files
        WHERE repo_id = ?1
        ORDER BY current_path ASC, file_id ASC;
        "#
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|err| io_err("prepare_list_indexed_files", err))?;
    let rows = stmt
        .query_map([repo_id], |row| {
            Ok(IndexedFileSummary {
                file_id: row.get(0)?,
                current_path: row.get(1)?,
                is_deleted: row.get::<_, i64>(2)? != 0,
                last_commit_hash: row.get(3)?,
            })
        })
        .map_err(|err| io_err("query_list_indexed_files", err))?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|err| io_err("read_indexed_file_row", err))?);
    }
    Ok(out)
}

fn io_err(operation: &str, err: rusqlite::Error) -> CoreError {
    CoreError::IoError {
        operation: operation.to_owned(),
        message: err.to_string(),
    }
}
