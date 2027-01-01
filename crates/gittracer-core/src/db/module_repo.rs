use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use crate::error::CoreError;
use crate::model::{
    ModuleClusterSummary, ModuleCommitEntry, ModuleConfig, ModuleSource, ModuleSummary,
    MODULE_HEURISTIC_VERSION,
};
use crate::modules::clustering::{build_module_clusters, ModuleClusterInput};
use crate::modules::config::{
    explicit_modules_from_config, resolve_module_for_path, EffectiveModuleRules, ResolvedModule,
};
use crate::modules::ownership::OwnershipObservation;

/// Persisted metadata read from `module_index_meta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredModuleMeta {
    pub rules_fingerprint: String,
    pub heuristic_version: u32,
    pub config: ModuleConfig,
}

/// Reads the persisted module rules metadata from `module_index_meta` if present.
pub fn read_module_index_meta(
    conn: &Connection,
    repo_id: &str,
) -> Result<Option<StoredModuleMeta>, CoreError> {
    let row: Option<(String, u32, String)> = conn
        .query_row(
            r#"
            SELECT rules_fingerprint, heuristic_version, config_json
            FROM module_index_meta
            WHERE repo_id = ?1;
            "#,
            [repo_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "read_module_index_meta".to_owned(),
            message: err.to_string(),
        })?;

    match row {
        Some((rules_fingerprint, heuristic_version, config_json)) => {
            let config = serde_json::from_str::<ModuleConfig>(&config_json)
                .unwrap_or_else(|_| ModuleConfig::default());
            Ok(Some(StoredModuleMeta {
                rules_fingerprint,
                heuristic_version,
                config,
            }))
        }
        None => Ok(None),
    }
}

/// Atomically rebuilds `module_index_meta`, `modules`, `commit_modules`, `clusters`, and
/// `cluster_members` for `repo_id` from the currently persisted `commits` and `commit_files`.
pub fn rebuild_modules_and_clusters(
    conn: &mut Connection,
    repo_id: &str,
    rules: &EffectiveModuleRules,
    updated_at_utc: &str,
) -> Result<(), CoreError> {
    let rows = load_commit_file_rows(conn, repo_id, None)?;

    let mut module_defs: HashMap<String, ResolvedModule> = HashMap::new();
    for explicit in explicit_modules_from_config(repo_id, &rules.config) {
        module_defs.insert(explicit.module_id.clone(), explicit);
    }

    let mut commit_module_pairs: HashSet<(String, String)> = HashSet::new();
    let mut cluster_inputs_by_mod: HashMap<String, HashMap<String, ModuleClusterInput>> =
        HashMap::new();

    for row in &rows {
        let resolved = resolve_module_for_path(repo_id, &row.path_at_commit, &rules.config);
        let mod_id = resolved.module_id.clone();
        module_defs.entry(mod_id.clone()).or_insert(resolved);
        commit_module_pairs.insert((row.commit_hash.clone(), mod_id.clone()));

        let per_commit = cluster_inputs_by_mod.entry(mod_id).or_default();
        let entry = per_commit
            .entry(row.commit_hash.clone())
            .or_insert_with(|| ModuleClusterInput {
                commit_hash: row.commit_hash.clone(),
                authored_at_utc: row.authored_at.clone(),
                file_ids: Vec::new(),
                file_basenames: Vec::new(),
            });
        entry.file_ids.push(row.file_id.clone());
        entry
            .file_basenames
            .push(file_basename(&row.path_at_commit));
    }

    let mut computed_clusters = Vec::new();
    for (mod_id, commit_map) in &cluster_inputs_by_mod {
        let Some(mod_def) = module_defs.get(mod_id) else {
            continue;
        };
        let inputs: Vec<ModuleClusterInput> = commit_map.values().cloned().collect();
        let mut mod_clusters = build_module_clusters(
            mod_id,
            &mod_def.name,
            &inputs,
            rules.config.cluster_window_days,
        );
        computed_clusters.append(&mut mod_clusters);
    }

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::IoError {
            operation: "begin_rebuild_modules".to_owned(),
            message: err.to_string(),
        })?;

    tx.execute("DELETE FROM clusters WHERE repo_id = ?1;", [repo_id])
        .map_err(|err| CoreError::IoError {
            operation: "clear_clusters".to_owned(),
            message: err.to_string(),
        })?;
    tx.execute("DELETE FROM modules WHERE repo_id = ?1;", [repo_id])
        .map_err(|err| CoreError::IoError {
            operation: "clear_modules".to_owned(),
            message: err.to_string(),
        })?;

    upsert_module_meta_in_tx(&tx, repo_id, rules, updated_at_utc)?;

    for mod_def in module_defs.values() {
        upsert_module_in_tx(&tx, repo_id, mod_def)?;
    }
    for (commit_hash, module_id) in &commit_module_pairs {
        tx.execute(
            "INSERT OR IGNORE INTO commit_modules (commit_hash, module_id) VALUES (?1, ?2);",
            params![commit_hash, module_id],
        )
        .map_err(|err| CoreError::IoError {
            operation: "insert_commit_module".to_owned(),
            message: err.to_string(),
        })?;
    }

    for cluster in &computed_clusters {
        tx.execute(
            r#"
            INSERT INTO clusters (cluster_id, repo_id, module_id, label, window_days, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6);
            "#,
            params![
                cluster.cluster_id,
                repo_id,
                cluster.module_id,
                cluster.label,
                i64::from(cluster.window_days),
                updated_at_utc,
            ],
        )
        .map_err(|err| CoreError::IoError {
            operation: "insert_cluster".to_owned(),
            message: err.to_string(),
        })?;
        for member in &cluster.members {
            tx.execute(
                r#"
                INSERT OR REPLACE INTO cluster_members (cluster_id, commit_hash, score)
                VALUES (?1, ?2, ?3);
                "#,
                params![cluster.cluster_id, member.commit_hash, member.score],
            )
            .map_err(|err| CoreError::IoError {
                operation: "insert_cluster_member".to_owned(),
                message: err.to_string(),
            })?;
        }
    }

    tx.commit().map_err(|err| CoreError::IoError {
        operation: "commit_rebuild_modules".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Incrementally indexes modules/commit_modules for newly added commits and recomputes clusters
/// only for the affected modules. Strictly idempotent when `new_commit_hashes` is empty.
pub fn index_modules_incremental(
    conn: &mut Connection,
    repo_id: &str,
    new_commit_hashes: &[String],
    rules: &EffectiveModuleRules,
    updated_at_utc: &str,
) -> Result<(), CoreError> {
    if new_commit_hashes.is_empty() {
        return Ok(());
    }

    let filter: HashSet<&str> = new_commit_hashes.iter().map(String::as_str).collect();
    let new_rows = load_commit_file_rows(conn, repo_id, Some(&filter))?;

    let mut new_modules: HashMap<String, ResolvedModule> = HashMap::new();
    let mut new_pairs: HashSet<(String, String)> = HashSet::new();
    let mut affected_module_ids: HashSet<String> = HashSet::new();

    for row in &new_rows {
        let resolved = resolve_module_for_path(repo_id, &row.path_at_commit, &rules.config);
        let mod_id = resolved.module_id.clone();
        new_modules.entry(mod_id.clone()).or_insert(resolved);
        new_pairs.insert((row.commit_hash.clone(), mod_id.clone()));
        affected_module_ids.insert(mod_id);
    }

    if affected_module_ids.is_empty() {
        return Ok(());
    }

    // Load full commit-file history for affected modules to rebuild their clusters cleanly.
    let all_rows = load_commit_file_rows(conn, repo_id, None)?;
    let mut cluster_inputs_by_mod: HashMap<String, HashMap<String, ModuleClusterInput>> =
        HashMap::new();
    let mut mod_names: HashMap<String, String> = HashMap::new();
    for (id, def) in &new_modules {
        mod_names.insert(id.clone(), def.name.clone());
    }
    for row in &all_rows {
        let resolved = resolve_module_for_path(repo_id, &row.path_at_commit, &rules.config);
        if !affected_module_ids.contains(&resolved.module_id) {
            continue;
        }
        mod_names
            .entry(resolved.module_id.clone())
            .or_insert(resolved.name);
        let per_commit = cluster_inputs_by_mod.entry(resolved.module_id).or_default();
        let entry = per_commit
            .entry(row.commit_hash.clone())
            .or_insert_with(|| ModuleClusterInput {
                commit_hash: row.commit_hash.clone(),
                authored_at_utc: row.authored_at.clone(),
                file_ids: Vec::new(),
                file_basenames: Vec::new(),
            });
        entry.file_ids.push(row.file_id.clone());
        entry
            .file_basenames
            .push(file_basename(&row.path_at_commit));
    }

    let mut recomputed_clusters = Vec::new();
    for mod_id in &affected_module_ids {
        let Some(commit_map) = cluster_inputs_by_mod.get(mod_id) else {
            continue;
        };
        let mod_name = mod_names
            .get(mod_id)
            .map_or(mod_id.as_str(), String::as_str);
        let inputs: Vec<ModuleClusterInput> = commit_map.values().cloned().collect();
        let mut mod_clusters =
            build_module_clusters(mod_id, mod_name, &inputs, rules.config.cluster_window_days);
        recomputed_clusters.append(&mut mod_clusters);
    }

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| CoreError::IoError {
            operation: "begin_incremental_modules".to_owned(),
            message: err.to_string(),
        })?;

    for mod_def in new_modules.values() {
        upsert_module_in_tx(&tx, repo_id, mod_def)?;
    }
    for (commit_hash, module_id) in &new_pairs {
        tx.execute(
            "INSERT OR IGNORE INTO commit_modules (commit_hash, module_id) VALUES (?1, ?2);",
            params![commit_hash, module_id],
        )
        .map_err(|err| CoreError::IoError {
            operation: "insert_incremental_commit_module".to_owned(),
            message: err.to_string(),
        })?;
    }

    for mod_id in &affected_module_ids {
        tx.execute(
            "DELETE FROM clusters WHERE repo_id = ?1 AND module_id = ?2;",
            params![repo_id, mod_id],
        )
        .map_err(|err| CoreError::IoError {
            operation: "delete_affected_clusters".to_owned(),
            message: err.to_string(),
        })?;
    }

    for cluster in &recomputed_clusters {
        tx.execute(
            r#"
            INSERT INTO clusters (cluster_id, repo_id, module_id, label, window_days, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6);
            "#,
            params![
                cluster.cluster_id,
                repo_id,
                cluster.module_id,
                cluster.label,
                i64::from(cluster.window_days),
                updated_at_utc,
            ],
        )
        .map_err(|err| CoreError::IoError {
            operation: "insert_incremental_cluster".to_owned(),
            message: err.to_string(),
        })?;
        for member in &cluster.members {
            tx.execute(
                r#"
                INSERT OR REPLACE INTO cluster_members (cluster_id, commit_hash, score)
                VALUES (?1, ?2, ?3);
                "#,
                params![cluster.cluster_id, member.commit_hash, member.score],
            )
            .map_err(|err| CoreError::IoError {
                operation: "insert_incremental_cluster_member".to_owned(),
                message: err.to_string(),
            })?;
        }
    }

    upsert_module_meta_in_tx(&tx, repo_id, rules, updated_at_utc)?;

    tx.commit().map_err(|err| CoreError::IoError {
        operation: "commit_incremental_modules".to_owned(),
        message: err.to_string(),
    })?;

    Ok(())
}

/// Lists all persisted modules for `repo_id` ordered by `is_root ASC, name ASC`, with exact
/// `commit_count` and unique `file_count`.
pub fn query_list_modules(
    conn: &Connection,
    repo_id: &str,
    config: &ModuleConfig,
) -> Result<Vec<ModuleSummary>, CoreError> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT m.module_id, m.name, m.path_prefix, m.is_root, m.source,
                   (SELECT COUNT(*) FROM commit_modules cm WHERE cm.module_id = m.module_id) AS commit_count
            FROM modules m
            WHERE m.repo_id = ?1
            ORDER BY m.is_root ASC, m.name ASC;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_list_modules".to_owned(),
            message: err.to_string(),
        })?;

    let mut modules: Vec<ModuleSummary> = stmt
        .query_map([repo_id], |row| {
            let is_root_i: i64 = row.get(3)?;
            let source_raw: String = row.get(4)?;
            let commit_count_i: i64 = row.get(5)?;
            Ok(ModuleSummary {
                module_id: row.get(0)?,
                name: row.get(1)?,
                path_prefix: row.get(2)?,
                is_root: is_root_i != 0,
                source: ModuleSource::parse(&source_raw).unwrap_or(ModuleSource::Heuristic),
                commit_count: u64::try_from(commit_count_i).unwrap_or(0),
                file_count: 0,
            })
        })
        .map_err(|err| CoreError::IoError {
            operation: "query_list_modules".to_owned(),
            message: err.to_string(),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| CoreError::IoError {
            operation: "collect_list_modules".to_owned(),
            message: err.to_string(),
        })?;

    // Compute exact unique file_id count per module using ADR-03 resolution.
    let rows = load_commit_file_rows(conn, repo_id, None)?;
    let mut files_by_mod: HashMap<String, HashSet<String>> = HashMap::new();
    for row in rows {
        let resolved = resolve_module_for_path(repo_id, &row.path_at_commit, config);
        files_by_mod
            .entry(resolved.module_id)
            .or_default()
            .insert(row.file_id);
    }

    for module in &mut modules {
        if let Some(fids) = files_by_mod.get(&module.module_id) {
            module.file_count = u64::try_from(fids.len()).unwrap_or(0);
        }
    }

    Ok(modules)
}

/// Fetches a single module summary by normalized name, returning `ModuleNotFound` if absent.
pub fn query_module_by_name(
    conn: &Connection,
    repo_id: &str,
    module_name: &str,
    config: &ModuleConfig,
) -> Result<ModuleSummary, CoreError> {
    let modules = query_list_modules(conn, repo_id, config)?;
    modules
        .into_iter()
        .find(|m| m.name == module_name)
        .ok_or_else(|| CoreError::ModuleNotFound {
            module: module_name.to_owned(),
        })
}

/// Loads commits, cross-module metadata, and file observations for a module in an optional UTC range.
pub fn query_module_commits_in_range(
    conn: &Connection,
    repo_id: &str,
    module: &ModuleSummary,
    config: &ModuleConfig,
    from_utc: Option<&str>,
    to_utc: Option<&str>,
) -> Result<(Vec<ModuleCommitEntry>, u64, u64), CoreError> {
    let mut sql = String::from(
        r#"
        SELECT c.hash, c.author_name, c.author_email, c.authored_at, c.message_subject, c.is_merge
        FROM commit_modules cm
        INNER JOIN commits c ON c.hash = cm.commit_hash
        WHERE c.repo_id = ?1 AND cm.module_id = ?2
        "#,
    );
    if from_utc.is_some() {
        sql.push_str(" AND c.authored_at >= ?3");
    }
    if to_utc.is_some() {
        if from_utc.is_some() {
            sql.push_str(" AND c.authored_at <= ?4");
        } else {
            sql.push_str(" AND c.authored_at <= ?3");
        }
    }
    sql.push_str(" ORDER BY c.authored_at DESC, c.hash DESC;");

    let mut stmt = conn.prepare(&sql).map_err(|err| CoreError::IoError {
        operation: "prepare_module_commits".to_owned(),
        message: err.to_string(),
    })?;

    let mut raw_commits: Vec<(String, String, String, String, String, bool)> = Vec::new();
    let row_mapper = |row: &rusqlite::Row<'_>| {
        let is_merge_i: i64 = row.get(5)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            is_merge_i != 0,
        ))
    };

    let iter = match (from_utc, to_utc) {
        (Some(f), Some(t)) => stmt.query_map(params![repo_id, module.module_id, f, t], row_mapper),
        (Some(f), None) => stmt.query_map(params![repo_id, module.module_id, f], row_mapper),
        (None, Some(t)) => stmt.query_map(params![repo_id, module.module_id, t], row_mapper),
        (None, None) => stmt.query_map(params![repo_id, module.module_id], row_mapper),
    }
    .map_err(|err| CoreError::IoError {
        operation: "query_module_commits".to_owned(),
        message: err.to_string(),
    })?;

    for item in iter {
        raw_commits.push(item.map_err(|err| CoreError::IoError {
            operation: "collect_module_commits".to_owned(),
            message: err.to_string(),
        })?);
    }

    if raw_commits.is_empty() {
        return Ok((Vec::new(), 0, 0));
    }

    let hash_filter: HashSet<&str> = raw_commits.iter().map(|c| c.0.as_str()).collect();
    let mut touched_by_commit: HashMap<String, Vec<String>> = HashMap::new();
    let mut files_by_commit: HashMap<String, Vec<String>> = HashMap::new();
    let mut unique_file_ids: HashSet<String> = HashSet::new();
    let mut unique_authors: HashSet<String> = HashSet::new();

    // Load touched modules from commit_modules for these commits
    let mut cm_stmt = conn
        .prepare(
            r#"
            SELECT cm.commit_hash, m.name
            FROM commit_modules cm
            INNER JOIN modules m ON m.module_id = cm.module_id
            WHERE m.repo_id = ?1
            ORDER BY m.name ASC;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_touched_modules".to_owned(),
            message: err.to_string(),
        })?;
    let cm_rows = cm_stmt
        .query_map([repo_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| CoreError::IoError {
            operation: "query_touched_modules".to_owned(),
            message: err.to_string(),
        })?;
    for pair in cm_rows {
        let (chash, mname) = pair.map_err(|err| CoreError::IoError {
            operation: "collect_touched_modules".to_owned(),
            message: err.to_string(),
        })?;
        if hash_filter.contains(chash.as_str()) {
            touched_by_commit.entry(chash).or_default().push(mname);
        }
    }

    let file_rows = load_commit_file_rows(conn, repo_id, Some(&hash_filter))?;
    for frow in file_rows {
        let resolved = resolve_module_for_path(repo_id, &frow.path_at_commit, config);
        if resolved.module_id == module.module_id {
            unique_file_ids.insert(frow.file_id);
            files_by_commit
                .entry(frow.commit_hash)
                .or_default()
                .push(frow.path_at_commit);
        }
    }

    let mut entries = Vec::with_capacity(raw_commits.len());
    for (hash, author_name, author_email, authored_at_utc, message_subject, is_merge) in raw_commits
    {
        unique_authors.insert(author_email.trim().to_ascii_lowercase());
        let mut touched_modules = touched_by_commit.remove(&hash).unwrap_or_default();
        touched_modules.sort();
        touched_modules.dedup();
        let cross_module = touched_modules.len() >= 2;
        let mut files_in_module = files_by_commit.remove(&hash).unwrap_or_default();
        files_in_module.sort();
        entries.push(ModuleCommitEntry {
            hash,
            author_name,
            author_email,
            authored_at_utc,
            message_subject,
            is_merge,
            cross_module,
            touched_modules,
            files_in_module,
        });
    }

    Ok((
        entries,
        u64::try_from(unique_file_ids.len()).unwrap_or(0),
        u64::try_from(unique_authors.len()).unwrap_or(0),
    ))
}

/// Loads persisted clusters for a module that have at least one commit within `[from_utc, to_utc]`.
pub fn query_module_clusters(
    conn: &Connection,
    repo_id: &str,
    module_id: &str,
    commit_hashes_in_range: &HashSet<&str>,
) -> Result<Vec<ModuleClusterSummary>, CoreError> {
    if commit_hashes_in_range.is_empty() {
        return Ok(Vec::new());
    }

    let mut stmt = conn
        .prepare(
            r#"
            SELECT c.cluster_id, c.label, c.window_days, cm.commit_hash, cm.score
            FROM clusters c
            INNER JOIN cluster_members cm ON cm.cluster_id = c.cluster_id
            INNER JOIN commits co ON co.hash = cm.commit_hash
            WHERE c.repo_id = ?1 AND c.module_id = ?2
            ORDER BY c.cluster_id ASC, co.authored_at ASC, cm.commit_hash ASC;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_module_clusters".to_owned(),
            message: err.to_string(),
        })?;

    let mut grouped: Vec<ModuleClusterSummary> = Vec::new();
    let mut index_map: HashMap<String, usize> = HashMap::new();
    let mut has_member_in_range: HashMap<String, bool> = HashMap::new();

    let rows = stmt
        .query_map(params![repo_id, module_id], |row| {
            let window_i: i64 = row.get(2)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                u32::try_from(window_i).unwrap_or(7),
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })
        .map_err(|err| CoreError::IoError {
            operation: "query_module_clusters".to_owned(),
            message: err.to_string(),
        })?;

    for row in rows {
        let (cluster_id, label, window_days, commit_hash, score) =
            row.map_err(|err| CoreError::IoError {
                operation: "collect_module_clusters".to_owned(),
                message: err.to_string(),
            })?;
        if commit_hashes_in_range.contains(commit_hash.as_str()) {
            has_member_in_range.insert(cluster_id.clone(), true);
        }
        if let Some(&idx) = index_map.get(&cluster_id) {
            grouped[idx].commit_hashes.push(commit_hash);
            grouped[idx].scores.push(score);
        } else {
            let idx = grouped.len();
            index_map.insert(cluster_id.clone(), idx);
            grouped.push(ModuleClusterSummary {
                cluster_id,
                label,
                window_days,
                commit_hashes: vec![commit_hash],
                scores: vec![score],
            });
        }
    }

    grouped.retain(|c| {
        has_member_in_range
            .get(&c.cluster_id)
            .copied()
            .unwrap_or(false)
    });
    Ok(grouped)
}

/// Loads ownership observations belonging specifically to `module_id` in an optional UTC range.
pub fn query_ownership_observations_for_module(
    conn: &Connection,
    repo_id: &str,
    module_id: &str,
    config: &ModuleConfig,
    from_utc: Option<&str>,
    to_utc: Option<&str>,
) -> Result<Vec<OwnershipObservation>, CoreError> {
    let rows = load_commit_file_rows(conn, repo_id, None)?;
    let mut observations = Vec::new();
    for row in rows {
        if let Some(f) = from_utc {
            if row.authored_at.as_str() < f {
                continue;
            }
        }
        if let Some(t) = to_utc {
            if row.authored_at.as_str() > t {
                continue;
            }
        }
        let resolved = resolve_module_for_path(repo_id, &row.path_at_commit, config);
        if resolved.module_id == module_id {
            observations.push(OwnershipObservation {
                commit_hash: row.commit_hash,
                author_name: row.author_name,
                author_email: row.author_email,
                authored_at_utc: row.authored_at,
                path_at_commit: row.path_at_commit,
            });
        }
    }
    Ok(observations)
}

/// Loads ownership observations for a file lineage (`file_id`, following renames) in an optional UTC range.
pub fn query_ownership_observations_for_path(
    conn: &Connection,
    repo_id: &str,
    normalized_path: &str,
    from_utc: Option<&str>,
    to_utc: Option<&str>,
) -> Result<Vec<OwnershipObservation>, CoreError> {
    let file_id =
        resolve_latest_file_id_for_path(conn, repo_id, normalized_path)?.ok_or_else(|| {
            CoreError::PathNotFound {
                path: normalized_path.to_owned(),
            }
        })?;

    let mut sql = String::from(
        r#"
        SELECT c.hash, c.author_name, c.author_email, c.authored_at, cf.path_at_commit
        FROM commit_files cf
        INNER JOIN commits c ON c.hash = cf.commit_hash
        WHERE c.repo_id = ?1 AND cf.file_id = ?2
        "#,
    );
    if from_utc.is_some() {
        sql.push_str(" AND c.authored_at >= ?3");
    }
    if to_utc.is_some() {
        if from_utc.is_some() {
            sql.push_str(" AND c.authored_at <= ?4");
        } else {
            sql.push_str(" AND c.authored_at <= ?3");
        }
    }
    sql.push_str(" ORDER BY c.authored_at ASC, c.hash ASC;");

    let mut stmt = conn.prepare(&sql).map_err(|err| CoreError::IoError {
        operation: "prepare_path_ownership".to_owned(),
        message: err.to_string(),
    })?;

    let mapper = |row: &rusqlite::Row<'_>| {
        Ok(OwnershipObservation {
            commit_hash: row.get(0)?,
            author_name: row.get(1)?,
            author_email: row.get(2)?,
            authored_at_utc: row.get(3)?,
            path_at_commit: row.get(4)?,
        })
    };

    let iter = match (from_utc, to_utc) {
        (Some(f), Some(t)) => stmt.query_map(params![repo_id, file_id, f, t], mapper),
        (Some(f), None) => stmt.query_map(params![repo_id, file_id, f], mapper),
        (None, Some(t)) => stmt.query_map(params![repo_id, file_id, t], mapper),
        (None, None) => stmt.query_map(params![repo_id, file_id], mapper),
    }
    .map_err(|err| CoreError::IoError {
        operation: "query_path_ownership".to_owned(),
        message: err.to_string(),
    })?;

    iter.collect::<Result<Vec<_>, _>>()
        .map_err(|err| CoreError::IoError {
            operation: "collect_path_ownership".to_owned(),
            message: err.to_string(),
        })
}

fn resolve_latest_file_id_for_path(
    conn: &Connection,
    repo_id: &str,
    normalized_path: &str,
) -> Result<Option<String>, CoreError> {
    let from_active: Option<String> = conn
        .query_row(
            r#"
            SELECT file_id FROM files
            WHERE repo_id = ?1 AND current_path = ?2 AND is_deleted = 0
            LIMIT 1;
            "#,
            params![repo_id, normalized_path],
            |r| r.get(0),
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "resolve_active_file_id".to_owned(),
            message: err.to_string(),
        })?;
    if from_active.is_some() {
        return Ok(from_active);
    }

    let from_history: Option<String> = conn
        .query_row(
            r#"
            SELECT fph.file_id
            FROM file_path_history fph
            INNER JOIN commits c ON c.hash = fph.start_commit
            WHERE fph.repo_id = ?1 AND fph.path = ?2
            ORDER BY c.authored_at DESC, fph.id DESC
            LIMIT 1;
            "#,
            params![repo_id, normalized_path],
            |r| r.get(0),
        )
        .optional()
        .map_err(|err| CoreError::IoError {
            operation: "resolve_history_file_id".to_owned(),
            message: err.to_string(),
        })?;
    Ok(from_history)
}

struct CommitFileJoinedRow {
    commit_hash: String,
    author_name: String,
    author_email: String,
    authored_at: String,
    file_id: String,
    path_at_commit: String,
}

fn load_commit_file_rows(
    conn: &Connection,
    repo_id: &str,
    commit_filter: Option<&HashSet<&str>>,
) -> Result<Vec<CommitFileJoinedRow>, CoreError> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT c.hash, c.author_name, c.author_email, c.authored_at, cf.file_id, cf.path_at_commit
            FROM commit_files cf
            INNER JOIN commits c ON c.hash = cf.commit_hash
            WHERE c.repo_id = ?1
            ORDER BY c.authored_at ASC, c.hash ASC, cf.path_at_commit ASC;
            "#,
        )
        .map_err(|err| CoreError::IoError {
            operation: "prepare_load_commit_files".to_owned(),
            message: err.to_string(),
        })?;

    let iter = stmt
        .query_map([repo_id], |row| {
            Ok(CommitFileJoinedRow {
                commit_hash: row.get(0)?,
                author_name: row.get(1)?,
                author_email: row.get(2)?,
                authored_at: row.get(3)?,
                file_id: row.get(4)?,
                path_at_commit: row.get(5)?,
            })
        })
        .map_err(|err| CoreError::IoError {
            operation: "query_load_commit_files".to_owned(),
            message: err.to_string(),
        })?;

    let mut out = Vec::new();
    for item in iter {
        let row = item.map_err(|err| CoreError::IoError {
            operation: "collect_load_commit_files".to_owned(),
            message: err.to_string(),
        })?;
        if let Some(filter) = commit_filter {
            if !filter.contains(row.commit_hash.as_str()) {
                continue;
            }
        }
        out.push(row);
    }
    Ok(out)
}

fn upsert_module_meta_in_tx(
    tx: &rusqlite::Transaction<'_>,
    repo_id: &str,
    rules: &EffectiveModuleRules,
    updated_at_utc: &str,
) -> Result<(), CoreError> {
    tx.execute(
        r#"
        INSERT INTO module_index_meta (repo_id, rules_fingerprint, heuristic_version, config_json, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(repo_id) DO UPDATE SET
            rules_fingerprint = excluded.rules_fingerprint,
            heuristic_version = excluded.heuristic_version,
            config_json = excluded.config_json,
            updated_at = excluded.updated_at;
        "#,
        params![
            repo_id,
            rules.rules_fingerprint,
            i64::from(MODULE_HEURISTIC_VERSION),
            rules.config_json,
            updated_at_utc,
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "upsert_module_index_meta".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

fn upsert_module_in_tx(
    tx: &rusqlite::Transaction<'_>,
    repo_id: &str,
    mod_def: &ResolvedModule,
) -> Result<(), CoreError> {
    tx.execute(
        r#"
        INSERT INTO modules (module_id, repo_id, name, path_prefix, is_root, source)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ON CONFLICT(module_id) DO UPDATE SET
            name = excluded.name,
            path_prefix = excluded.path_prefix,
            is_root = excluded.is_root,
            source = excluded.source;
        "#,
        params![
            mod_def.module_id,
            repo_id,
            mod_def.name,
            mod_def.path_prefix,
            i64::from(u8::from(mod_def.is_root)),
            mod_def.source.as_str(),
        ],
    )
    .map_err(|err| CoreError::IoError {
        operation: "upsert_module".to_owned(),
        message: err.to_string(),
    })?;
    Ok(())
}

fn file_basename(normalized_path: &str) -> String {
    normalized_path
        .rsplit('/')
        .next()
        .unwrap_or(normalized_path)
        .to_owned()
}
