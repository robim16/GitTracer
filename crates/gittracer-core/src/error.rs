use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::version::CORE_API_VERSION;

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
        }
    }

    /// Converts the error into an [`ErrorEnvelope`] suitable for JSON serialization.
    #[must_use]
    pub fn to_envelope(&self) -> ErrorEnvelope {
        let details = match self {
            Self::InvalidPath { path, reason } => Some(json!({ "path": path, "reason": reason })),
            Self::RepoNotFound { path } | Self::BareRepositoryUnsupported { path } => {
                Some(json!({ "path": path }))
            }
            Self::PermissionDenied { path, operation } => {
                Some(json!({ "path": path, "operation": operation }))
            }
            Self::IoError { operation, .. } => Some(json!({ "operation": operation })),
            Self::GitError { code, klass, .. } => Some(json!({ "git_code": code, "klass": klass })),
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
