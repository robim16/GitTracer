use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::version::CORE_API_VERSION;

/// Candidate commit returned inside [`CoreError::AmbiguousDate`] when a date-only selector
/// matches multiple commits in the same UTC day for a file's lineage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmbiguousDateCandidate {
    pub commit_hash: String,
    pub timestamp_utc: String,
    pub message_subject: String,
}

/// Detailed vector space mismatch metadata boxed to keep [`CoreError`] small on the stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VectorIndexMismatch {
    pub repo_id: String,
    pub stored_provider: String,
    pub stored_model: String,
    pub stored_dims: usize,
    pub requested_provider: String,
    pub requested_model: String,
    pub requested_dims: usize,
}

/// Typed, JSON-serializable errors exposed across `gittracer-core` public and IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", content = "details")]
pub enum CoreError {
    /// The input path is empty, missing, a broken symlink, or points to a regular file.
    #[error("Ruta inválida '{path}': {reason}")]
    InvalidPath { path: String, reason: String },

    /// The directory exists and is accessible, but no Git repository was discovered in it or its ancestors.
    #[error("No se encontró un repositorio Git válido en '{path}'.")]
    RepoNotFound { path: String },

    /// The discovered Git repository is bare (lacks a working tree required by gitTracer).
    #[error("El repositorio en '{path}' es de tipo bare (sin working tree) y no está soportado.")]
    BareRepositoryUnsupported { path: String },

    /// Insufficient OS permissions to read the repository or write into the isolated app data directory.
    #[error("Permiso denegado al ejecutar '{operation}' sobre '{path}'.")]
    PermissionDenied { path: String, operation: String },

    /// Local filesystem or serialization I/O failure.
    #[error("Error de entrada/salida durante '{operation}': {message}")]
    IoError { operation: String, message: String },

    /// Internal `libgit2` failure wrapped without panicking.
    #[error("Error interno de Git ({code}/{klass}): {message}")]
    GitError {
        code: i32,
        klass: i32,
        message: String,
    },

    /// The repository has not been indexed in local SQLite yet.
    #[error(
        "El repositorio en '{path}' aún no ha sido indexado. Ejecuta 'gittracer index' primero."
    )]
    NotIndexed { path: String },

    /// Incremental indexing was requested on a stale index whose history diverged or lost objects.
    #[error("El índice del repositorio '{repo_id}' está desactualizado (stale): {reason}. Ejecuta una reindexación completa con '--full'.")]
    StaleIndexRequiresFull { repo_id: String, reason: String },

    /// Another indexing job is already running for the same repository.
    #[error(
        "Ya existe un trabajo de indexación activo ('{job_id}') para el repositorio '{repo_id}'."
    )]
    IndexJobInProgress { repo_id: String, job_id: String },

    /// The requested index job identifier was not found in `index_jobs`.
    #[error("No se encontró el trabajo de indexación '{job_id}' para el repositorio '{repo_id}'.")]
    IndexJobNotFound { repo_id: String, job_id: String },

    /// The local SQLite index database is corrupted or structurally inconsistent.
    #[error("La base de datos del índice en '{db_path}' está dañada: {reason}. Ejecuta 'gittracer index --full' para reconstruirla.")]
    IndexCorrupted { db_path: String, reason: String },

    /// The local SQLite index database has a newer schema version than supported by this binary.
    #[error("La base de datos del índice en '{db_path}' usa una versión de esquema futura (v{found_version}, máxima soportada v{max_supported_version}).")]
    UnsupportedSchemaVersion {
        db_path: String,
        found_version: u32,
        max_supported_version: u32,
    },

    /// The requested normalized repository path was not found in the local index or path history.
    #[error("No se encontró la ruta '{path}' en el historial indexado del repositorio.")]
    PathNotFound { path: String },

    /// The requested commit hash was not found in the local index.
    #[error("No se encontró el commit '{hash}' en el índice local. Ejecuta 'gittracer index' si es reciente.")]
    CommitNotFound { hash: String },

    /// The provided commit hash is empty, non-hexadecimal, out of range, or an ambiguous prefix.
    #[error("Hash de commit inválido '{hash}': {reason}")]
    InvalidCommitHash { hash: String, reason: String },

    /// An external embedding provider was requested without the required configuration or credentials.
    #[error("El proveedor de embeddings '{provider}' no está configurado. Faltan variables: {}.", missing_vars.join(", "))]
    EmbeddingProviderNotConfigured {
        provider: String,
        missing_vars: Vec<String>,
    },

    /// The vector length returned by a provider or passed to a query does not match expected dimensions.
    #[error("Incompatibilidad de dimensiones de embedding: se esperaban {expected_dims}, se recibieron {actual_dims}.")]
    EmbeddingDimensionMismatch {
        expected_dims: usize,
        actual_dims: usize,
    },

    /// The embedding provider failed (network, quota, malformed output, or non-finite values).
    #[error("Error del proveedor de embeddings '{provider}': {message}")]
    EmbeddingProviderError {
        provider: String,
        message: String,
        retryable: bool,
    },

    /// Failure initializing, reading, writing, or deleting from the local vector store.
    #[error("Error en el store vectorial durante '{operation}': {message}")]
    VectorStoreError { operation: String, message: String },

    /// Existing persisted vectors were created with a different provider, model, or dimensionality.
    #[error("El índice vectorial del repositorio '{}' es incompatible (actual: {}/{}/{}d, solicitado: {}/{}/{}d). Ejecuta una reconstrucción vectorial.", .0.repo_id, .0.stored_provider, .0.stored_model, .0.stored_dims, .0.requested_provider, .0.requested_model, .0.requested_dims)]
    VectorIndexIncompatible(Box<VectorIndexMismatch>),

    /// The natural-language retrieval query or pagination limit is invalid.
    #[error("Consulta inválida: {reason}")]
    InvalidQuery { reason: String },

    /// A UTC date bound is malformed or the date range is inverted (`from > to`).
    #[error("Rango de fechas inválido: {reason}")]
    InvalidDateRange {
        from: Option<String>,
        to: Option<String>,
        reason: String,
    },

    /// A date-only selector (`YYYY-MM-DD`) matched two or more commits on the file lineage that day.
    #[error(
        "La fecha '{date}' es ambigua para '{path}': hay {} commits candidatos. Especifica un hash o timestamp exacto.",
        candidates.len()
    )]
    AmbiguousDate {
        path: String,
        date: String,
        candidates: Vec<AmbiguousDateCandidate>,
    },

    /// Applying a mutation was blocked because one or more target paths have uncommitted changes or index conflicts.
    #[error("El working tree tiene cambios sin commitear o conflictos en las rutas objetivo ({}): {reason}", paths.join(", "))]
    DirtyWorktree { paths: Vec<String>, reason: String },

    /// The supplied `preview_id` exceeded its expiration timestamp (`expires_at_utc`).
    #[error("El preview '{preview_id}' expiró en '{expires_at_utc}'. Genera un nuevo preview antes de aplicar.")]
    PreviewExpired {
        preview_id: String,
        expires_at_utc: String,
    },

    /// Applying a preview was rejected during revalidation or conflict checking without mutating the repository.
    #[error("No se pudo aplicar el preview '{preview_id}': {reason}")]
    ApplyRejected { preview_id: String, reason: String },

    /// The requested module name was not found in the local repository index.
    #[error("No se encontró el módulo '{module}' en el índice local. Ejecuta 'gittracer module --list' para ver los disponibles.")]
    ModuleNotFound { module: String },

    /// The explicit module configuration file is malformed or violates naming/prefix rules.
    #[error("Configuración de módulos inválida en '{path}': {reason}")]
    InvalidModuleConfig { path: String, reason: String },
}

/// Machine-readable JSON error envelope emitted by Core IPC boundaries and CLI `--json` errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub api_version: String,
    pub error: ErrorBody,
}

/// Structured error payload inside [`ErrorEnvelope`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl ErrorEnvelope {
    /// Builds a structured [`ErrorEnvelope`] stamped with [`CORE_API_VERSION`].
    #[must_use]
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<serde_json::Value>,
    ) -> Self {
        Self {
            api_version: CORE_API_VERSION.to_owned(),
            error: ErrorBody {
                code: code.into(),
                message: message.into(),
                details,
            },
        }
    }
}

impl CoreError {
    /// Returns the stable English error code identifier for contracts and IPC consumers.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidPath { .. } => "InvalidPath",
            Self::RepoNotFound { .. } => "RepoNotFound",
            Self::BareRepositoryUnsupported { .. } => "BareRepositoryUnsupported",
            Self::PermissionDenied { .. } => "PermissionDenied",
            Self::IoError { .. } => "IoError",
            Self::GitError { .. } => "GitError",
            Self::NotIndexed { .. } => "NotIndexed",
            Self::StaleIndexRequiresFull { .. } => "StaleIndexRequiresFull",
            Self::IndexJobInProgress { .. } => "IndexJobInProgress",
            Self::IndexJobNotFound { .. } => "IndexJobNotFound",
            Self::IndexCorrupted { .. } => "IndexCorrupted",
            Self::UnsupportedSchemaVersion { .. } => "UnsupportedSchemaVersion",
            Self::PathNotFound { .. } => "PathNotFound",
            Self::CommitNotFound { .. } => "CommitNotFound",
            Self::InvalidCommitHash { .. } => "InvalidCommitHash",
            Self::EmbeddingProviderNotConfigured { .. } => "EmbeddingProviderNotConfigured",
            Self::EmbeddingDimensionMismatch { .. } => "EmbeddingDimensionMismatch",
            Self::EmbeddingProviderError { .. } => "EmbeddingProviderError",
            Self::VectorStoreError { .. } => "VectorStoreError",
            Self::VectorIndexIncompatible(..) => "VectorIndexIncompatible",
            Self::InvalidQuery { .. } => "InvalidQuery",
            Self::InvalidDateRange { .. } => "InvalidDateRange",
            Self::AmbiguousDate { .. } => "AmbiguousDate",
            Self::DirtyWorktree { .. } => "DirtyWorktree",
            Self::PreviewExpired { .. } => "PreviewExpired",
            Self::ApplyRejected { .. } => "ApplyRejected",
            Self::ModuleNotFound { .. } => "ModuleNotFound",
            Self::InvalidModuleConfig { .. } => "InvalidModuleConfig",
        }
    }

    /// Converts the error into an [`ErrorEnvelope`] suitable for JSON serialization.
    #[must_use]
    pub fn to_envelope(&self) -> ErrorEnvelope {
        let details = match self {
            Self::InvalidPath { path, reason } => Some(json!({ "path": path, "reason": reason })),
            Self::RepoNotFound { path }
            | Self::BareRepositoryUnsupported { path }
            | Self::NotIndexed { path } => Some(json!({ "path": path })),
            Self::PermissionDenied { path, operation } => {
                Some(json!({ "path": path, "operation": operation }))
            }
            Self::IoError { operation, .. } => Some(json!({ "operation": operation })),
            Self::GitError { code, klass, .. } => Some(json!({ "git_code": code, "klass": klass })),
            Self::StaleIndexRequiresFull { repo_id, reason } => {
                Some(json!({ "repo_id": repo_id, "reason": reason }))
            }
            Self::IndexJobInProgress { repo_id, job_id }
            | Self::IndexJobNotFound { repo_id, job_id } => {
                Some(json!({ "repo_id": repo_id, "job_id": job_id }))
            }
            Self::IndexCorrupted { db_path, reason } => {
                Some(json!({ "db_path": db_path, "reason": reason }))
            }
            Self::UnsupportedSchemaVersion {
                db_path,
                found_version,
                max_supported_version,
            } => Some(json!({
                "db_path": db_path,
                "found_version": found_version,
                "max_supported_version": max_supported_version
            })),
            Self::PathNotFound { path } => Some(json!({ "path": path })),
            Self::CommitNotFound { hash } => Some(json!({ "hash": hash })),
            Self::InvalidCommitHash { hash, reason } => {
                Some(json!({ "hash": hash, "reason": reason }))
            }
            Self::EmbeddingProviderNotConfigured {
                provider,
                missing_vars,
            } => Some(json!({ "provider": provider, "missing_vars": missing_vars })),
            Self::EmbeddingDimensionMismatch {
                expected_dims,
                actual_dims,
            } => Some(json!({ "expected_dims": expected_dims, "actual_dims": actual_dims })),
            Self::EmbeddingProviderError {
                provider,
                message,
                retryable,
            } => Some(json!({ "provider": provider, "message": message, "retryable": retryable })),
            Self::VectorStoreError { operation, .. } => Some(json!({ "operation": operation })),
            Self::VectorIndexIncompatible(mismatch) => Some(json!({
                "repo_id": mismatch.repo_id,
                "stored_provider": mismatch.stored_provider,
                "stored_model": mismatch.stored_model,
                "stored_dims": mismatch.stored_dims,
                "requested_provider": mismatch.requested_provider,
                "requested_model": mismatch.requested_model,
                "requested_dims": mismatch.requested_dims
            })),
            Self::InvalidQuery { reason } => Some(json!({ "reason": reason })),
            Self::InvalidDateRange { from, to, reason } => Some(json!({
                "from": from,
                "to": to,
                "reason": reason
            })),
            Self::AmbiguousDate {
                path,
                date,
                candidates,
            } => Some(json!({
                "path": path,
                "date": date,
                "candidates": candidates
            })),
            Self::DirtyWorktree { paths, reason } => Some(json!({
                "paths": paths,
                "reason": reason
            })),
            Self::PreviewExpired {
                preview_id,
                expires_at_utc,
            } => Some(json!({
                "preview_id": preview_id,
                "expires_at_utc": expires_at_utc
            })),
            Self::ApplyRejected { preview_id, reason } => Some(json!({
                "preview_id": preview_id,
                "reason": reason
            })),
            Self::ModuleNotFound { module } => Some(json!({ "module": module })),
            Self::InvalidModuleConfig { path, reason } => Some(json!({
                "path": path,
                "reason": reason
            })),
        };
        ErrorEnvelope::new(self.code(), self.to_string(), details)
    }
}

/// Converts a standard I/O error into a typed [`CoreError`] without losing permission context.
#[must_use]
pub fn map_io_error(err: &io::Error, path: &Path, operation: &str) -> CoreError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        CoreError::PermissionDenied {
            path: path.to_string_lossy().into_owned(),
            operation: operation.to_owned(),
        }
    } else {
        CoreError::IoError {
            operation: operation.to_owned(),
            message: err.to_string(),
        }
    }
}
