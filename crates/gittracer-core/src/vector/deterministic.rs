use sha2::{Digest, Sha256};

use crate::error::CoreError;

use super::validation::{normalize_embedding_text, validate_and_normalize_vector};
use super::EmbeddingProvider;

/// Stable identifier of the built-in offline deterministic embedding provider.
pub const DETERMINISTIC_PROVIDER_ID: &str = "deterministic-local";

/// Default model name for [`DeterministicLocalProvider`].
pub const DEFAULT_DETERMINISTIC_MODEL: &str = "hash-sha256-v1";

/// Default vector dimensionality for MVP offline deterministic embeddings.
pub const DEFAULT_EMBEDDING_DIMS: usize = 64;

/// Offline, vendor-free, reproducible embedding provider backed by `SHA-256` feature hashing.
///
/// Produces L2-normalized `f32` vectors with zero network traffic and deterministic output
/// across platforms and runs. Similar token sets share overlapping hashed buckets, making
/// basic semantic similarity tests meaningful offline.
#[derive(Debug, Clone)]
pub struct DeterministicLocalProvider {
    model: String,
    dims: usize,
}

impl DeterministicLocalProvider {
    /// Creates a new deterministic offline provider with explicit model name and dimensions.
    #[must_use]
    pub fn new(model: impl Into<String>, dims: usize) -> Self {
        Self {
            model: model.into(),
            dims: dims.max(1),
        }
    }

    fn embed_single(&self, text: &str) -> Result<Vec<f32>, CoreError> {
        let normalized = normalize_embedding_text(text);
        let mut accum = vec![0.0_f64; self.dims];

        let mut token_count: usize = 0;
        for token in normalized
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '/')
            .filter(|t| !t.is_empty())
        {
            let lower = token.to_lowercase();
            let mut hasher = Sha256::new();
            hasher.update(self.model.as_bytes());
            hasher.update(b"\0tok\0");
            hasher.update(lower.as_bytes());
            let digest = hasher.finalize();

            let bucket_idx = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]])
                as usize
                % self.dims;
            let sign = if digest[4] & 1 == 0 {
                1.0_f64
            } else {
                -1.0_f64
            };
            let weight = 1.0 + f64::from(digest[5]) / 255.0;
            accum[bucket_idx] += sign * weight;
            token_count += 1;
        }

        // Fall back to whole-text digest projection if text had only punctuation/symbols.
        if token_count == 0 {
            let mut counter: u64 = 0;
            for idx in 0..self.dims {
                if idx % 8 == 0 {
                    let mut hasher = Sha256::new();
                    hasher.update(self.model.as_bytes());
                    hasher.update(b"\0raw\0");
                    hasher.update(counter.to_le_bytes());
                    hasher.update(normalized.as_bytes());
                    let digest = hasher.finalize();
                    for (offset, chunk) in digest.chunks_exact(4).enumerate() {
                        let target = idx + offset;
                        if target < self.dims {
                            let val =
                                u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as f64;
                            accum[target] = (val / f64::from(u32::MAX)) * 2.0 - 1.0;
                        }
                    }
                    counter += 1;
                }
            }
        }

        let raw: Vec<f32> = accum.into_iter().map(|v| v as f32).collect();
        // Guard against exact cancellation producing zero norm.
        if raw.iter().all(|&v| v == 0.0) {
            let mut fallback = vec![0.0_f32; self.dims];
            let mut hasher = Sha256::new();
            hasher.update(normalized.as_bytes());
            let digest = hasher.finalize();
            let slot = usize::from(digest[0]) % self.dims;
            fallback[slot] = 1.0;
            return validate_and_normalize_vector(DETERMINISTIC_PROVIDER_ID, self.dims, &fallback);
        }

        validate_and_normalize_vector(DETERMINISTIC_PROVIDER_ID, self.dims, &raw)
    }
}

impl Default for DeterministicLocalProvider {
    fn default() -> Self {
        Self::new(DEFAULT_DETERMINISTIC_MODEL, DEFAULT_EMBEDDING_DIMS)
    }
}

impl EmbeddingProvider for DeterministicLocalProvider {
    fn provider_id(&self) -> &str {
        DETERMINISTIC_PROVIDER_ID
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn dims(&self) -> usize {
        self.dims
    }

    fn embed_batch(&self, inputs: &[&str]) -> Result<Vec<Vec<f32>>, CoreError> {
        let mut results = Vec::with_capacity(inputs.len());
        for input in inputs {
            results.push(self.embed_single(input)?);
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::validation::cosine_similarity;

    #[test]
    fn deterministic_provider_is_reproducible_and_unit_normalized() {
        let provider = DeterministicLocalProvider::default();
        let inputs = ["fix auth token expiry", "add rename lineage tracking"];

        let run1 = provider.embed_batch(&inputs).expect("run 1");
        let run2 = provider.embed_batch(&inputs).expect("run 2");

        assert_eq!(run1, run2);
        assert_eq!(run1.len(), 2);
        for vec in &run1 {
            assert_eq!(vec.len(), DEFAULT_EMBEDDING_DIMS);
            let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
            assert!((norm - 1.0).abs() < 1e-5, "expected unit norm, got {norm}");
        }
    }

    #[test]
    fn overlapping_tokens_score_higher_than_unrelated_text() {
        let provider = DeterministicLocalProvider::default();
        let vecs = provider
            .embed_batch(&[
                "fix authentication token validation error",
                "authentication token validation patch",
                "render css dark theme buttons",
            ])
            .expect("embed");

        let sim_related = cosine_similarity(&vecs[0], &vecs[1]);
        let sim_unrelated = cosine_similarity(&vecs[0], &vecs[2]);
        assert!(
            sim_related > sim_unrelated,
            "expected related ({sim_related}) > unrelated ({sim_unrelated})"
        );
    }

    #[test]
    fn punctuation_only_input_still_produces_valid_unit_vector() {
        let provider = DeterministicLocalProvider::new(DEFAULT_DETERMINISTIC_MODEL, 16);
        let vecs = provider.embed_batch(&["--- !!! ???"]).expect("embed");
        assert_eq!(vecs[0].len(), 16);
        let norm: f32 = vecs[0].iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }
}
