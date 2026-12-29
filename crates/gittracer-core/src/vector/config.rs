use std::env;

use crate::error::CoreError;

use super::deterministic::{
    DeterministicLocalProvider, DEFAULT_DETERMINISTIC_MODEL, DEFAULT_EMBEDDING_DIMS,
    DETERMINISTIC_PROVIDER_ID,
};
use super::EmbeddingProvider;

/// Environment variable selecting the embedding provider identifier.
pub const ENV_EMBEDDING_PROVIDER: &str = "GITTRACER_EMBEDDING_PROVIDER";

/// Environment variable overriding the embedding model identifier.
pub const ENV_EMBEDDING_MODEL: &str = "GITTRACER_EMBEDDING_MODEL";

/// Environment variable overriding the embedding vector dimensionality.
pub const ENV_EMBEDDING_DIMS: &str = "GITTRACER_EMBEDDING_DIMS";

/// Resolved embedding configuration read exclusively from environment variables.
/// Never stores or logs secret API key values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbeddingConfig {
    /// Vector generation explicitly disabled (`GITTRACER_EMBEDDING_PROVIDER=none`).
    Disabled,
    /// Built-in offline deterministic provider for tests and air-gapped workflows.
    DeterministicLocal { model: String, dims: usize },
}

impl EmbeddingConfig {
    /// Resolves configuration from the current process environment.
    pub fn from_env() -> Result<Self, CoreError> {
        let provider = env::var(ENV_EMBEDDING_PROVIDER).ok();
        let model = env::var(ENV_EMBEDDING_MODEL).ok();
        let dims = env::var(ENV_EMBEDDING_DIMS).ok();
        Self::from_values(provider.as_deref(), model.as_deref(), dims.as_deref())
    }

    /// Pure parser for testing without mutating global environment variables.
    pub fn from_values(
        provider_raw: Option<&str>,
        model_raw: Option<&str>,
        dims_raw: Option<&str>,
    ) -> Result<Self, CoreError> {
        let provider = provider_raw.map(str::trim).filter(|s| !s.is_empty());

        let dims = match dims_raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => raw
                .parse::<usize>()
                .ok()
                .filter(|&d| d > 0)
                .ok_or_else(|| CoreError::EmbeddingProviderError {
                    provider: provider.unwrap_or(DETERMINISTIC_PROVIDER_ID).to_owned(),
                    message: format!(
                        "Valor inválido para '{ENV_EMBEDDING_DIMS}': '{raw}'. Debe ser un entero positivo."
                    ),
                    retryable: false,
                })?,
            None => DEFAULT_EMBEDDING_DIMS,
        };

        match provider {
            None | Some(DETERMINISTIC_PROVIDER_ID) => {
                let model = model_raw
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(DEFAULT_DETERMINISTIC_MODEL)
                    .to_owned();
                Ok(Self::DeterministicLocal { model, dims })
            }
            Some("none") | Some("off") | Some("disabled") => Ok(Self::Disabled),
            Some(other) => Err(CoreError::EmbeddingProviderNotConfigured {
                provider: other.to_owned(),
                missing_vars: vec![format!("GITTRACER_{}_API_KEY", other.to_uppercase())],
            }),
        }
    }

    /// Instantiates the configured [`EmbeddingProvider`], returning `None` when disabled.
    #[must_use]
    pub fn build_provider(&self) -> Option<Box<dyn EmbeddingProvider>> {
        match self {
            Self::Disabled => None,
            Self::DeterministicLocal { model, dims } => Some(Box::new(
                DeterministicLocalProvider::new(model.clone(), *dims),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_deterministic_local_offline() {
        let cfg = EmbeddingConfig::from_values(None, None, None).expect("default config");
        assert_eq!(
            cfg,
            EmbeddingConfig::DeterministicLocal {
                model: DEFAULT_DETERMINISTIC_MODEL.to_owned(),
                dims: DEFAULT_EMBEDDING_DIMS,
            }
        );
    }

    #[test]
    fn supports_disabled_mode() {
        let cfg = EmbeddingConfig::from_values(Some("none"), None, None).expect("disabled");
        assert_eq!(cfg, EmbeddingConfig::Disabled);
        assert!(cfg.build_provider().is_none());
    }

    #[test]
    fn rejects_unconfigured_external_provider_without_leaking_secrets() {
        let err = EmbeddingConfig::from_values(Some("openai"), None, None)
            .expect_err("external provider without adapter");
        assert!(matches!(
            err,
            CoreError::EmbeddingProviderNotConfigured { ref provider, .. } if provider == "openai"
        ));
    }

    #[test]
    fn rejects_invalid_dims() {
        assert!(matches!(
            EmbeddingConfig::from_values(Some("deterministic-local"), None, Some("0")),
            Err(CoreError::EmbeddingProviderError { .. })
        ));
        assert!(matches!(
            EmbeddingConfig::from_values(Some("deterministic-local"), None, Some("abc")),
            Err(CoreError::EmbeddingProviderError { .. })
        ));
    }
}
