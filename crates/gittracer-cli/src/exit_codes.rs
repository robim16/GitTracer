use gittracer_core::CoreError;

/// Exit code for successful execution, `--help`, and `--version`.
pub const EXIT_OK: i32 = 0;

/// Exit code for CLI argument errors, validation failures, or `InvalidPath`.
pub const EXIT_USAGE_OR_VALIDATION: i32 = 1;

/// Exit code when no Git repository is found or repository type is unsupported (e.g. bare).
pub const EXIT_NOT_FOUND_OR_UNSUPPORTED: i32 = 2;

/// Exit code reserved for future `preview` / `apply` mutations (`SPEC-006`).
#[allow(dead_code)]
pub const EXIT_PREVIEW_REQUIRED_OR_REJECTED: i32 = 3;

/// Exit code for internal Core/Git errors or OS permission/I/O failures.
pub const EXIT_INTERNAL_CORE_OR_IO: i32 = 10;

/// Maps a [`CoreError`] to its stable CLI exit code per `contracts/cli-contract.md`.
#[must_use]
pub const fn exit_code_for_core_error(err: &CoreError) -> i32 {
    match err {
        CoreError::InvalidPath { .. } => EXIT_USAGE_OR_VALIDATION,
        CoreError::RepoNotFound { .. } | CoreError::BareRepositoryUnsupported { .. } => {
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        }
        CoreError::PermissionDenied { .. }
        | CoreError::IoError { .. }
        | CoreError::GitError { .. } => EXIT_INTERNAL_CORE_OR_IO,
    }
}
