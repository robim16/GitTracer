use gittracer_core::{CoreError, FeatureFlags, CORE_API_VERSION};

#[test]
fn core_api_version_is_valid_semver() {
    let parts: Vec<&str> = CORE_API_VERSION.split('.').collect();
    assert_eq!(parts.len(), 3, "CORE_API_VERSION must be MAJOR.MINOR.PATCH");
    for part in parts {
        assert!(
            part.parse::<u64>().is_ok(),
            "SemVer segment must be numeric: {part}"
        );
    }
    assert_eq!(CORE_API_VERSION, "0.4.0");
}

#[test]
fn feature_flags_post_mvp_default_to_false() {
    let defaults = FeatureFlags::default();
    assert!(!defaults.multimedia);
    assert!(!defaults.ci_diagnostics);
    assert!(!defaults.operator_mode);
    assert_eq!(defaults, FeatureFlags::mvp_defaults());

    let serialized = serde_json::to_value(defaults).expect("serialize feature flags");
    assert_eq!(serialized["multimedia"], false);
    assert_eq!(serialized["ci_diagnostics"], false);
    assert_eq!(serialized["operator_mode"], false);
}

#[test]
fn error_envelope_uses_english_code_spanish_message_and_api_version() {
    let err = CoreError::RepoNotFound {
        path: "C:/tmp/missing-repo".to_owned(),
    };
    let env = err.to_envelope();
    assert_eq!(env.api_version, CORE_API_VERSION);
    assert_eq!(env.error.code, "RepoNotFound");
    assert!(env.error.message.contains("repositorio Git"));

    let json = serde_json::to_string(&env).expect("serialize error envelope");
    assert!(json.contains("\"code\":\"RepoNotFound\""));
}

#[test]
fn all_core_error_variants_serialize_cleanly_without_panic() {
    let variants = [
        CoreError::InvalidPath {
            path: "/bad/path".to_owned(),
            reason: "No existe.".to_owned(),
        },
        CoreError::RepoNotFound {
            path: "/tmp/plain".to_owned(),
        },
        CoreError::BareRepositoryUnsupported {
            path: "/tmp/bare.git".to_owned(),
        },
        CoreError::PermissionDenied {
            path: "/protected".to_owned(),
            operation: "write_workspace_meta".to_owned(),
        },
        CoreError::IoError {
            operation: "read".to_owned(),
            message: "fallo I/O".to_owned(),
        },
        CoreError::GitError {
            code: -3,
            klass: 4,
            message: "corrupt reference".to_owned(),
        },
        CoreError::NotIndexed {
            path: "/tmp/unindexed".to_owned(),
        },
        CoreError::StaleIndexRequiresFull {
            repo_id: "repo-123".to_owned(),
            reason: "historial reescrito".to_owned(),
        },
        CoreError::IndexJobInProgress {
            repo_id: "repo-123".to_owned(),
            job_id: "job-1".to_owned(),
        },
        CoreError::IndexJobNotFound {
            repo_id: "repo-123".to_owned(),
            job_id: "job-404".to_owned(),
        },
        CoreError::IndexCorrupted {
            db_path: "/tmp/index.db".to_owned(),
            reason: "checksum inválido".to_owned(),
        },
        CoreError::UnsupportedSchemaVersion {
            db_path: "/tmp/index.db".to_owned(),
            found_version: 99,
            max_supported_version: 4,
        },
        CoreError::EmbeddingProviderNotConfigured {
            provider: "openai".to_owned(),
            missing_vars: vec!["GITTRACER_OPENAI_API_KEY".to_owned()],
        },
        CoreError::EmbeddingDimensionMismatch {
            expected_dims: 64,
            actual_dims: 32,
        },
        CoreError::EmbeddingProviderError {
            provider: "ext".to_owned(),
            message: "cuota agotada".to_owned(),
            retryable: true,
        },
        CoreError::VectorStoreError {
            operation: "search".to_owned(),
            message: "blob inválido".to_owned(),
        },
        CoreError::VectorIndexIncompatible(Box::new(gittracer_core::VectorIndexMismatch {
            repo_id: "repo-123".to_owned(),
            stored_provider: "deterministic-local".to_owned(),
            stored_model: "hash-sha256-v1".to_owned(),
            stored_dims: 64,
            requested_provider: "other".to_owned(),
            requested_model: "m2".to_owned(),
            requested_dims: 128,
        })),
        CoreError::InvalidQuery {
            reason: "La consulta está vacía.".to_owned(),
        },
        CoreError::InvalidDateRange {
            from: Some("2026-12-31".to_owned()),
            to: Some("2026-01-01".to_owned()),
            reason: "Rango invertido.".to_owned(),
        },
    ];

    let expected_codes = [
        "InvalidPath",
        "RepoNotFound",
        "BareRepositoryUnsupported",
        "PermissionDenied",
        "IoError",
        "GitError",
        "NotIndexed",
        "StaleIndexRequiresFull",
        "IndexJobInProgress",
        "IndexJobNotFound",
        "IndexCorrupted",
        "UnsupportedSchemaVersion",
        "EmbeddingProviderNotConfigured",
        "EmbeddingDimensionMismatch",
        "EmbeddingProviderError",
        "VectorStoreError",
        "VectorIndexIncompatible",
        "InvalidQuery",
        "InvalidDateRange",
    ];

    for (err, expected_code) in variants.iter().zip(expected_codes.iter()) {
        let env = err.to_envelope();
        assert_eq!(env.api_version, CORE_API_VERSION);
        assert_eq!(env.error.code, *expected_code);
        assert!(!env.error.message.trim().is_empty());
        let encoded = serde_json::to_value(&env).expect("serialize envelope");
        assert_eq!(encoded["error"]["code"], *expected_code);
    }
}
