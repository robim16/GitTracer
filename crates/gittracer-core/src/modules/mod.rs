pub mod clustering;
pub mod config;
pub mod ownership;

use std::collections::HashSet;
use std::path::Path;

use crate::data_dir::resolve_index_db_path;
use crate::db::module_repo::{
    query_list_modules, query_module_by_name, query_module_clusters, query_module_commits_in_range,
    query_ownership_observations_for_module, query_ownership_observations_for_path,
    read_module_index_meta,
};
use crate::db::open_read_only_if_exists;
use crate::error::CoreError;
use crate::model::{
    ModuleConfig, ModuleEvolution, ModuleSummary, OwnershipSummary, OwnershipTarget,
};
use crate::normalize::{host_path_to_string, normalize_repo_relative_path};
use crate::repo::discover_non_bare_repo;
use crate::retrieval::validation::validate_date_range;
use crate::version::CORE_API_VERSION;

pub use self::config::{
    canonicalize_and_validate_config, compute_rules_fingerprint, derive_module_id,
    load_effective_module_rules, load_effective_module_rules_from_path, resolve_module_config_path,
    resolve_module_for_path, EffectiveModuleRules, ResolvedModule,
};
pub use self::ownership::{compute_ownership, ComputedOwnership, OwnershipObservation};

/// Lists all indexed modules (explicit, heuristic, and reserved `root`) for the repository
/// ordered deterministically by `is_root ASC, name ASC`.
pub fn list_modules(repo_path: &Path) -> Result<Vec<ModuleSummary>, CoreError> {
    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    if schema_version < 6 {
        return Ok(Vec::new());
    }

    // Validate local config if present so malformed modules.json surfaces clearly.
    let effective = load_effective_module_rules(&discovered.repo_id)?;
    let active_config = match read_module_index_meta(&conn, &discovered.repo_id)? {
        Some(meta) => meta.config,
        None => effective.config,
    };

    query_list_modules(&conn, &discovered.repo_id, &active_config)
}

/// Returns chronological evolution, cross-module flags, aggregated metrics, and basic related
/// commit clusters for `module_name` within an optional UTC date range `[from, to]`.
pub fn module_evolution(
    repo_path: &Path,
    module_name: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<ModuleEvolution, CoreError> {
    let normalized_name = normalize_requested_module_name(module_name)?;
    let (from_bound, to_bound) = validate_date_range(from, to)?;
    let from_utc = from_bound.as_ref().map(|b| b.iso_utc.as_str());
    let to_utc = to_bound.as_ref().map(|b| b.iso_utc.as_str());

    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    if schema_version < 6 {
        return Err(CoreError::ModuleNotFound {
            module: normalized_name,
        });
    }

    let active_config = load_active_query_config(&conn, &discovered.repo_id)?;
    let module =
        query_module_by_name(&conn, &discovered.repo_id, &normalized_name, &active_config)?;

    let (commits, unique_file_count, unique_author_count) = query_module_commits_in_range(
        &conn,
        &discovered.repo_id,
        &module,
        &active_config,
        from_utc,
        to_utc,
    )?;

    let commit_count = u64::try_from(commits.len()).unwrap_or(0);
    let cross_module_commit_count =
        u64::try_from(commits.iter().filter(|entry| entry.cross_module).count()).unwrap_or(0);

    let hash_set: HashSet<&str> = commits.iter().map(|c| c.hash.as_str()).collect();
    let clusters = query_module_clusters(&conn, &discovered.repo_id, &module.module_id, &hash_set)?;

    Ok(ModuleEvolution {
        api_version: CORE_API_VERSION.to_owned(),
        module,
        from_utc: from_utc.map(str::to_owned),
        to_utc: to_utc.map(str::to_owned),
        commit_count,
        cross_module_commit_count,
        unique_file_count,
        unique_author_count,
        commits,
        clusters,
    })
}

/// Computes objective ownership statistics (commits + file touches grouped by lowercase
/// `author_email`) for either a module name or a repository-relative path (following renames).
pub fn ownership_stats(
    repo_path: &Path,
    target: OwnershipTarget,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<OwnershipSummary, CoreError> {
    let (from_bound, to_bound) = validate_date_range(from, to)?;
    let from_utc = from_bound.as_ref().map(|b| b.iso_utc.as_str());
    let to_utc = to_bound.as_ref().map(|b| b.iso_utc.as_str());

    let discovered = discover_non_bare_repo(repo_path)?;
    let db_path = resolve_index_db_path(&discovered.repo_id)?;
    let Some((conn, schema_version)) = open_read_only_if_exists(&db_path)? else {
        return Err(CoreError::NotIndexed {
            path: host_path_to_string(&discovered.canonical_root),
        });
    };

    let (target_kind, target_label, observations) = match target {
        OwnershipTarget::Module(raw_name) => {
            let normalized_name = normalize_requested_module_name(&raw_name)?;
            if schema_version < 6 {
                return Err(CoreError::ModuleNotFound {
                    module: normalized_name,
                });
            }
            let active_config = load_active_query_config(&conn, &discovered.repo_id)?;
            let module =
                query_module_by_name(&conn, &discovered.repo_id, &normalized_name, &active_config)?;
            let obs = query_ownership_observations_for_module(
                &conn,
                &discovered.repo_id,
                &module.module_id,
                &active_config,
                from_utc,
                to_utc,
            )?;
            ("module".to_owned(), module.name, obs)
        }
        OwnershipTarget::Path(raw_path) => {
            let normalized_path = normalize_repo_relative_path(&raw_path)?;
            let obs = query_ownership_observations_for_path(
                &conn,
                &discovered.repo_id,
                &normalized_path,
                from_utc,
                to_utc,
            )?;
            ("path".to_owned(), normalized_path, obs)
        }
    };

    let computed = compute_ownership(&observations);

    Ok(OwnershipSummary {
        api_version: CORE_API_VERSION.to_owned(),
        target_kind,
        target: target_label,
        from_utc: from_utc.map(str::to_owned),
        to_utc: to_utc.map(str::to_owned),
        total_commits: computed.total_commits,
        total_file_touches: computed.total_file_touches,
        authors: computed.authors,
    })
}

fn load_active_query_config(
    conn: &rusqlite::Connection,
    repo_id: &str,
) -> Result<ModuleConfig, CoreError> {
    let effective = load_effective_module_rules(repo_id)?;
    match read_module_index_meta(conn, repo_id)? {
        Some(meta) => Ok(meta.config),
        None => Ok(effective.config),
    }
}

fn normalize_requested_module_name(raw: &str) -> Result<String, CoreError> {
    let cleaned = raw.trim().replace('\\', "/");
    let trimmed = cleaned.trim_matches('/');
    if trimmed.is_empty() {
        return Err(CoreError::ModuleNotFound {
            module: raw.to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}
