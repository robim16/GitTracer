use gittracer_core::CoreError;

/// Exit code for successful execution, `--help`, and `--version`.
pub const EXIT_OK: i32 = 0;

/// Exit code for CLI argument errors, validation failures, or `InvalidPath`.
pub const EXIT_USAGE_OR_VALIDATION: i32 = 1;

/// Exit code when no Git repository is found or repository type is unsupported (e.g. bare).
pub const EXIT_NOT_FOUND_OR_UNSUPPORTED: i32 = 2;

/// Exit code for preview required, dirty worktree on apply, expired preview, or rejected apply (`SPEC-006`).
pub const EXIT_PREVIEW_REQUIRED_OR_REJECTED: i32 = 3;

/// Exit code for internal Core/Git errors or OS permission/I/O failures.
pub const EXIT_INTERNAL_CORE_OR_IO: i32 = 10;

/// Maps a [`CoreError`] to its stable CLI exit code per `contracts/cli-contract.md`.
#[must_use]
pub const fn exit_code_for_core_error(err: &CoreError) -> i32 {
    match err {
        CoreError::InvalidPath { .. }
        | CoreError::InvalidCommitHash { .. }
        | CoreError::InvalidQuery { .. }
        | CoreError::InvalidDateRange { .. }
        | CoreError::AmbiguousDate { .. }
        | CoreError::StaleIndexRequiresFull { .. }
        | CoreError::IndexJobInProgress { .. }
        | CoreError::EmbeddingProviderNotConfigured { .. }
        | CoreError::EmbeddingDimensionMismatch { .. }
        | CoreError::InvalidModuleConfig { .. } => EXIT_USAGE_OR_VALIDATION,
        CoreError::RepoNotFound { .. }
        | CoreError::BareRepositoryUnsupported { .. }
        | CoreError::NotIndexed { .. }
        | CoreError::PathNotFound { .. }
        | CoreError::CommitNotFound { .. }
        | CoreError::IndexJobNotFound { .. }
        | CoreError::VectorIndexIncompatible(..)
        | CoreError::ModuleNotFound { .. } => EXIT_NOT_FOUND_OR_UNSUPPORTED,
        CoreError::DirtyWorktree { .. }
        | CoreError::PreviewExpired { .. }
        | CoreError::ApplyRejected { .. } => EXIT_PREVIEW_REQUIRED_OR_REJECTED,
        CoreError::PermissionDenied { .. }
        | CoreError::IoError { .. }
        | CoreError::GitError { .. }
        | CoreError::IndexCorrupted { .. }
        | CoreError::UnsupportedSchemaVersion { .. }
        | CoreError::EmbeddingProviderError { .. }
        | CoreError::VectorStoreError { .. } => EXIT_INTERNAL_CORE_OR_IO,
    }
}

#[cfg(test)]
mod tests {
    use gittracer_core::CoreError;

    use super::{
        exit_code_for_core_error, EXIT_INTERNAL_CORE_OR_IO, EXIT_NOT_FOUND_OR_UNSUPPORTED,
        EXIT_PREVIEW_REQUIRED_OR_REJECTED, EXIT_USAGE_OR_VALIDATION,
    };

    #[test]
    fn maps_every_core_error_variant_to_stable_exit_code() {
        assert_eq!(
            exit_code_for_core_error(&CoreError::InvalidPath {
                path: "x".into(),
                reason: "r".into()
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::RepoNotFound { path: "x".into() }),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::BareRepositoryUnsupported { path: "x".into() }),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::PermissionDenied {
                path: "x".into(),
                operation: "op".into()
            }),
            EXIT_INTERNAL_CORE_OR_IO
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::IoError {
                operation: "op".into(),
                message: "m".into()
            }),
            EXIT_INTERNAL_CORE_OR_IO
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::GitError {
                code: -1,
                klass: 0,
                message: "g".into()
            }),
            EXIT_INTERNAL_CORE_OR_IO
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::PathNotFound { path: "x".into() }),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::CommitNotFound {
                hash: "abcdef0".into()
            }),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::InvalidCommitHash {
                hash: "xyz".into(),
                reason: "r".into()
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::EmbeddingProviderNotConfigured {
                provider: "ext".into(),
                missing_vars: vec!["API_KEY".into()],
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::EmbeddingDimensionMismatch {
                expected_dims: 64,
                actual_dims: 32,
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::VectorIndexIncompatible(Box::new(
                gittracer_core::VectorIndexMismatch {
                    repo_id: "r".into(),
                    stored_provider: "a".into(),
                    stored_model: "m1".into(),
                    stored_dims: 64,
                    requested_provider: "b".into(),
                    requested_model: "m2".into(),
                    requested_dims: 128,
                }
            ))),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::InvalidQuery {
                reason: "vacía".into()
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::InvalidDateRange {
                from: Some("2026-12-31".into()),
                to: Some("2026-01-01".into()),
                reason: "invertido".into()
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::EmbeddingProviderError {
                provider: "ext".into(),
                message: "timeout".into(),
                retryable: true,
            }),
            EXIT_INTERNAL_CORE_OR_IO
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::VectorStoreError {
                operation: "search".into(),
                message: "err".into(),
            }),
            EXIT_INTERNAL_CORE_OR_IO
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::AmbiguousDate {
                path: "src/a.txt".into(),
                date: "2026-03-01".into(),
                candidates: vec![],
            }),
            EXIT_USAGE_OR_VALIDATION
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::DirtyWorktree {
                paths: vec!["src/a.txt".into()],
                reason: "sucio".into(),
            }),
            EXIT_PREVIEW_REQUIRED_OR_REJECTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::PreviewExpired {
                preview_id: "prv-1".into(),
                expires_at_utc: "2026-03-01T00:00:00Z".into(),
            }),
            EXIT_PREVIEW_REQUIRED_OR_REJECTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::ApplyRejected {
                preview_id: "prv-1".into(),
                reason: "HEAD cambió".into(),
            }),
            EXIT_PREVIEW_REQUIRED_OR_REJECTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::ModuleNotFound {
                module: "crates/missing".into(),
            }),
            EXIT_NOT_FOUND_OR_UNSUPPORTED
        );
        assert_eq!(
            exit_code_for_core_error(&CoreError::InvalidModuleConfig {
                path: "modules.json".into(),
                reason: "prefijo vacío".into(),
            }),
            EXIT_USAGE_OR_VALIDATION
        );
    }
}
