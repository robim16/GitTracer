mod engine;
mod related;
pub mod scoring;
pub mod validation;

use std::path::Path;

use crate::error::CoreError;
use crate::model::{RelatedCommit, RelatedTarget, RetrievalFilters, RetrievalResult};
use crate::vector::{DeterministicLocalProvider, EmbeddingConfig, EmbeddingProvider};

/// Executes a strictly read-only hybrid causal query using the provider resolved from
/// environment configuration (`EmbeddingConfig::from_env()`), defaulting to
/// [`DeterministicLocalProvider`] offline.
pub fn explain_query(
    repo_path: &Path,
    natural_language: &str,
    filters: Option<&RetrievalFilters>,
) -> Result<RetrievalResult, CoreError> {
    let provider = resolve_default_provider()?;
    explain_query_with_provider(repo_path, natural_language, filters, provider.as_ref())
}

/// Executes a strictly read-only hybrid causal query using an explicitly injected
/// [`EmbeddingProvider`].
pub fn explain_query_with_provider(
    repo_path: &Path,
    natural_language: &str,
    filters: Option<&RetrievalFilters>,
    provider: &dyn EmbeddingProvider,
) -> Result<RetrievalResult, CoreError> {
    engine::explain_query_internal(repo_path, natural_language, filters, provider)
}

/// Discovers commits related to a commit hash or repository-relative path (following renames
/// by default) using the configured default embedding provider.
pub fn related_commits(
    repo_path: &Path,
    target: &RelatedTarget,
    limit: Option<usize>,
) -> Result<Vec<RelatedCommit>, CoreError> {
    let provider = resolve_default_provider()?;
    related_commits_with_provider(repo_path, target, limit, provider.as_ref())
}

/// Discovers commits related to a commit hash or repository-relative path using an explicitly
/// injected [`EmbeddingProvider`].
pub fn related_commits_with_provider(
    repo_path: &Path,
    target: &RelatedTarget,
    limit: Option<usize>,
    provider: &dyn EmbeddingProvider,
) -> Result<Vec<RelatedCommit>, CoreError> {
    related::related_commits_internal(repo_path, target, limit, provider)
}

fn resolve_default_provider() -> Result<Box<dyn EmbeddingProvider>, CoreError> {
    let config = EmbeddingConfig::from_env()?;
    Ok(config
        .build_provider()
        .unwrap_or_else(|| Box::new(DeterministicLocalProvider::default())))
}
