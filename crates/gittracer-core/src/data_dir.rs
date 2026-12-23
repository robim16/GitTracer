use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{map_io_error, CoreError};
use crate::model::{LocalRepoWorkspace, WORKSPACE_META_FILENAME, WORKSPACE_META_SCHEMA_VERSION};
use crate::normalize::{host_path_to_string, normalize_host_path};
use crate::version::CORE_API_VERSION;

/// Environment variable allowing deterministic override of the local application data root.
pub const DATA_DIR_ENV_VAR: &str = "GITTRACER_DATA_DIR";

/// Resolves the base local application data directory (`GITTRACER_DATA_DIR` or OS local data dir + `gittracer`).
pub fn resolve_app_data_dir() -> Result<PathBuf, CoreError> {
    if let Some(raw) = env::var_os(DATA_DIR_ENV_VAR) {
        let raw_str = raw.to_string_lossy();
        let trimmed = raw_str.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            let absolute = if candidate.is_absolute() {
                candidate
            } else {
                let cwd = env::current_dir()
                    .map_err(|err| map_io_error(&err, Path::new("."), "resolve_cwd"))?;
                cwd.join(candidate)
            };
            return Ok(normalize_host_path(&absolute));
        }
    }

    let os_local = dirs::data_local_dir().ok_or_else(|| CoreError::IoError {
        operation: "resolve_app_data_dir".to_owned(),
        message: "No se pudo determinar el directorio local de datos del sistema operativo."
            .to_owned(),
    })?;

    Ok(normalize_host_path(&os_local.join("gittracer")))
}

/// Filename storing the per-repository SQLite index inside `<app_data_dir>/repos/<repo_id>/`.
pub const INDEX_DB_FILENAME: &str = "index.db";

/// Computes the isolated repository workspace path `<app_data_dir>/repos/<repo_id>`.
pub fn resolve_repo_data_dir(repo_id: &str) -> Result<PathBuf, CoreError> {
    let app_dir = resolve_app_data_dir()?;
    Ok(normalize_host_path(&app_dir.join("repos").join(repo_id)))
}

/// Computes the per-repository SQLite index file path `<app_data_dir>/repos/<repo_id>/index.db`.
pub fn resolve_index_db_path(repo_id: &str) -> Result<PathBuf, CoreError> {
    let repo_dir = resolve_repo_data_dir(repo_id)?;
    Ok(normalize_host_path(&repo_dir.join(INDEX_DB_FILENAME)))
}

/// Removes the isolated repository directory `<app_data_dir>/repos/<repo_id>/` idempotently.
/// Never touches `.git` or the repository working tree.
pub fn remove_repo_data_dir(repo_id: &str) -> Result<(PathBuf, bool), CoreError> {
    let repo_dir = resolve_repo_data_dir(repo_id)?;
    match fs::symlink_metadata(&repo_dir) {
        Ok(meta) => {
            if meta.is_dir() {
                fs::remove_dir_all(&repo_dir)
                    .map_err(|err| map_io_error(&err, &repo_dir, "remove_repo_data_dir"))?;
            } else {
                fs::remove_file(&repo_dir)
                    .map_err(|err| map_io_error(&err, &repo_dir, "remove_repo_data_file"))?;
            }
            Ok((repo_dir, true))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((repo_dir, false)),
        Err(err) => Err(map_io_error(&err, &repo_dir, "inspect_repo_data_dir")),
    }
}

/// Checks whether `<data_dir>/repo-meta.json` exists and is valid without creating directories.
pub fn read_workspace_initialized(repo_id: &str) -> Result<(PathBuf, bool), CoreError> {
    let data_dir = resolve_repo_data_dir(repo_id)?;
    let meta_path = data_dir.join(WORKSPACE_META_FILENAME);

    match fs::read_to_string(&meta_path) {
        Ok(contents) => match serde_json::from_str::<LocalRepoWorkspace>(&contents) {
            Ok(parsed) => Ok((data_dir, parsed.repo_id == repo_id)),
            Err(_) => Ok((data_dir, false)),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((data_dir, false)),
        Err(err) => Err(map_io_error(&err, &meta_path, "check_workspace_meta")),
    }
}

/// Atomically creates or updates `<data_dir>/repo-meta.json` for a repository outside `.git`.
pub fn upsert_workspace_meta(
    repo_id: &str,
    name: &str,
    canonical_root: &Path,
    git_dir: &Path,
    is_worktree: bool,
    opened_at_utc: &str,
) -> Result<PathBuf, CoreError> {
    let app_dir = resolve_app_data_dir()?;
    let repos_dir = normalize_host_path(&app_dir.join("repos"));
    let repos_existed = repos_dir.exists();
    let data_dir = normalize_host_path(&repos_dir.join(repo_id));
    let dir_existed = data_dir.exists();

    if !dir_existed {
        fs::create_dir_all(&data_dir)
            .map_err(|err| map_io_error(&err, &data_dir, "create_workspace_dir"))?;
    } else if !data_dir.is_dir() {
        return Err(CoreError::IoError {
            operation: "validate_workspace_dir".to_owned(),
            message: format!(
                "La ruta de workspace '{}' existe pero no es un directorio.",
                host_path_to_string(&data_dir)
            ),
        });
    }

    let meta_path = data_dir.join(WORKSPACE_META_FILENAME);
    let created_at_utc = match read_existing_created_at(&meta_path) {
        Ok(Some(existing)) => existing,
        Ok(None) => opened_at_utc.to_owned(),
        Err(err) => {
            cleanup_created_dirs_if_empty(&data_dir, dir_existed, &repos_dir, repos_existed);
            return Err(err);
        }
    };

    let meta = LocalRepoWorkspace {
        schema_version: WORKSPACE_META_SCHEMA_VERSION,
        core_api_version: CORE_API_VERSION.to_owned(),
        repo_id: repo_id.to_owned(),
        name: name.to_owned(),
        canonical_root: host_path_to_string(canonical_root),
        git_dir: host_path_to_string(git_dir),
        is_worktree,
        created_at_utc,
        last_opened_at_utc: opened_at_utc.to_owned(),
    };

    let serialized = match serde_json::to_vec_pretty(&meta) {
        Ok(mut bytes) => {
            bytes.push(b'\n');
            bytes
        }
        Err(err) => {
            cleanup_created_dirs_if_empty(&data_dir, dir_existed, &repos_dir, repos_existed);
            return Err(CoreError::IoError {
                operation: "serialize_workspace_meta".to_owned(),
                message: err.to_string(),
            });
        }
    };

    if let Err(err) = write_file_atomic(&data_dir, &meta_path, &serialized) {
        cleanup_created_dirs_if_empty(&data_dir, dir_existed, &repos_dir, repos_existed);
        return Err(err);
    }

    Ok(data_dir)
}

fn read_existing_created_at(meta_path: &Path) -> Result<Option<String>, CoreError> {
    match fs::read_to_string(meta_path) {
        Ok(contents) => match serde_json::from_str::<LocalRepoWorkspace>(&contents) {
            Ok(parsed) if !parsed.created_at_utc.trim().is_empty() => {
                Ok(Some(parsed.created_at_utc))
            }
            Ok(_) | Err(_) => Ok(None),
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(map_io_error(&err, meta_path, "read_workspace_meta")),
    }
}

fn write_file_atomic(dir: &Path, target: &Path, payload: &[u8]) -> Result<(), CoreError> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = dir.join(format!(
        ".{WORKSPACE_META_FILENAME}.{}.{nonce}.tmp",
        std::process::id()
    ));

    let write_res = (|| -> io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(payload)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(map_io_error(&err, &tmp_path, "write_workspace_meta"));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(map_io_error(&err, target, "commit_workspace_meta"));
    }

    Ok(())
}

fn cleanup_created_dirs_if_empty(
    data_dir: &Path,
    dir_existed: bool,
    repos_dir: &Path,
    repos_existed: bool,
) {
    if !dir_existed {
        let _ = fs::remove_dir(data_dir);
    }
    if !repos_existed {
        let _ = fs::remove_dir(repos_dir);
    }
}
