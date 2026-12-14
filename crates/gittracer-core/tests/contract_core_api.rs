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
    assert_eq!(CORE_API_VERSION, "0.1.0");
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
