use sha2::{Digest, Sha256};

use crate::error::CoreError;

/// Normalizes text deterministically (CRLF -> LF, outer trim) before hashing or embedding.
#[must_use]
pub fn normalize_embedding_text(input: &str) -> String {
    input.replace("\r\n", "\n").trim().to_owned()
}

/// Computes lowercase hex `SHA-256` digest of normalized embedding input text.
#[must_use]
pub fn compute_content_hash(normalized_text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(normalized_text.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Validates vector length, finiteness (`!is_nan() && !is_infinite()`), and returns an L2-normalized copy.
pub fn validate_and_normalize_vector(
    provider: &str,
    expected_dims: usize,
    raw: &[f32],
) -> Result<Vec<f32>, CoreError> {
    if raw.len() != expected_dims {
        return Err(CoreError::EmbeddingDimensionMismatch {
            expected_dims,
            actual_dims: raw.len(),
        });
    }
    let mut norm_sq: f64 = 0.0;
    for &value in raw {
        if !value.is_finite() {
            return Err(CoreError::EmbeddingProviderError {
                provider: provider.to_owned(),
                message: "El proveedor devolvió un vector con valores no finitos (NaN o Inf)."
                    .to_owned(),
                retryable: false,
            });
        }
        let v = f64::from(value);
        norm_sq += v * v;
    }

    let norm = norm_sq.sqrt();
    if norm == 0.0 || !norm.is_finite() {
        return Err(CoreError::EmbeddingProviderError {
            provider: provider.to_owned(),
            message: "El proveedor devolvió un vector de norma cero o inválida.".to_owned(),
            retryable: false,
        });
    }

    let normalized = raw.iter().map(|&v| (f64::from(v) / norm) as f32).collect();
    Ok(normalized)
}

/// Validates a query vector length and finiteness without requiring re-allocation if already valid.
pub fn validate_query_vector(expected_dims: usize, query: &[f32]) -> Result<(), CoreError> {
    if query.len() != expected_dims {
        return Err(CoreError::EmbeddingDimensionMismatch {
            expected_dims,
            actual_dims: query.len(),
        });
    }
    for &value in query {
        if !value.is_finite() {
            return Err(CoreError::VectorStoreError {
                operation: "validate_query_vector".to_owned(),
                message: "El vector de consulta contiene valores no finitos (NaN o Inf)."
                    .to_owned(),
            });
        }
    }
    Ok(())
}

/// Serializes an `f32` slice into a compact little-endian byte buffer.
#[must_use]
pub fn encode_f32_le(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for &v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// Deserializes a little-endian `f32` byte buffer after verifying exact expected dimensionality.
pub fn decode_f32_le(blob: &[u8], expected_dims: usize) -> Result<Vec<f32>, CoreError> {
    let expected_bytes = expected_dims.saturating_mul(4);
    if blob.len() != expected_bytes {
        return Err(CoreError::VectorStoreError {
            operation: "decode_f32_le".to_owned(),
            message: format!(
                "Tamaño de vector_blob inválido: se esperaban {expected_bytes} bytes, se obtuvieron {}.",
                blob.len()
            ),
        });
    }
    let mut values = Vec::with_capacity(expected_dims);
    for chunk in blob.chunks_exact(4) {
        let arr = [chunk[0], chunk[1], chunk[2], chunk[3]];
        values.push(f32::from_le_bytes(arr));
    }
    Ok(values)
}

/// Computes cosine similarity between two equal-length vectors.
/// Returns `0.0` if either vector has zero norm.
#[must_use]
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot: f64 = 0.0;
    let mut norm_a: f64 = 0.0;
    let mut norm_b: f64 = 0.0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = f64::from(x);
        let yf = f64::from(y);
        dot += xf * yf;
        norm_a += xf * xf;
        norm_b += yf * yf;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom == 0.0 || !denom.is_finite() {
        0.0
    } else {
        (dot / denom) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_hash_normalizes_line_endings_and_whitespace() {
        let h1 = compute_content_hash(&normalize_embedding_text("  hello\r\nworld  "));
        let h2 = compute_content_hash(&normalize_embedding_text("hello\nworld"));
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }

    #[test]
    fn validate_and_normalize_rejects_wrong_dims_nan_inf_and_zero() {
        assert!(matches!(
            validate_and_normalize_vector("p", 4, &[1.0, 2.0]),
            Err(CoreError::EmbeddingDimensionMismatch {
                expected_dims: 4,
                actual_dims: 2
            })
        ));
        assert!(matches!(
            validate_and_normalize_vector("p", 2, &[f32::NAN, 1.0]),
            Err(CoreError::EmbeddingProviderError {
                retryable: false,
                ..
            })
        ));
        assert!(matches!(
            validate_and_normalize_vector("p", 2, &[f32::INFINITY, 1.0]),
            Err(CoreError::EmbeddingProviderError {
                retryable: false,
                ..
            })
        ));
        assert!(matches!(
            validate_and_normalize_vector("p", 2, &[0.0, 0.0]),
            Err(CoreError::EmbeddingProviderError {
                retryable: false,
                ..
            })
        ));

        let unit = validate_and_normalize_vector("p", 2, &[3.0, 4.0]).expect("normalize");
        assert!((unit[0] - 0.6).abs() < 1e-5);
        assert!((unit[1] - 0.8).abs() < 1e-5);
    }

    #[test]
    fn roundtrip_f32_le_and_cosine_similarity() {
        let original = vec![0.6_f32, 0.8, -0.25, 0.0];
        let encoded = encode_f32_le(&original);
        let decoded = decode_f32_le(&encoded, 4).expect("decode");
        assert_eq!(decoded, original);
        assert!((cosine_similarity(&original, &decoded) - 1.0).abs() < 1e-5);
    }
}
