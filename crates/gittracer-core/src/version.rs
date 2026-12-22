use serde::{Deserialize, Serialize};

/// Semantic version of the public `gittracer-core` contract.
/// Breaking contract changes MUST increment the MAJOR component.
pub const CORE_API_VERSION: &str = "0.3.0";

/// Internal feature flags for post-MVP capabilities.
/// All post-MVP flags remain disabled (`false`) by default in Stage 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeatureFlags {
    /// Post-MVP multimedia side-channel attachments (`SPEC-016`).
    pub multimedia: bool,
    /// Post-MVP read-only CI log/status correlation (`SPEC-017`).
    pub ci_diagnostics: bool,
    /// Post-MVP policy-bounded Operator mode (`SPEC-018`).
    pub operator_mode: bool,
}

impl FeatureFlags {
    /// Returns the Stage 0 / MVP baseline configuration with all post-MVP flags disabled.
    #[must_use]
    pub const fn mvp_defaults() -> Self {
        Self {
            multimedia: false,
            ci_diagnostics: false,
            operator_mode: false,
        }
    }
}
