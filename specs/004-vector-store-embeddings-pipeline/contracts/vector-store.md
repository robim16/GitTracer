# Contract: VectorStore & EmbeddingProvider Behavior

## Invariantes del Contrato `EmbeddingProvider`

1. **Cantidad de resultados**: `embed_batch(inputs).len()` **DEBE** ser igual a `inputs.len()`.
2. **Dimensiones exactas**: cada vector retornado **DEBE** tener `vec.len() == self.dims()`. De lo contrario, el pipeline retorna `CoreError::EmbeddingDimensionMismatch`.
3. **Valores finitos**: ningún componente puede ser `NaN` o `±Inf`. De lo contrario, el pipeline retorna `CoreError::EmbeddingProviderError` con `retryable = false`.
4. **Privacidad**: los elementos de `inputs` **NUNCA** contienen bytes binarios, blobs completos ni metadatos de la base SQLite; solo mensajes de commit y `diff_summary` truncado.
5. **Determinismo de `DeterministicLocalProvider`**:
   - Misma cadena normalizada → exactamente el mismo vector `f32` en cualquier ejecución y sistema operativo.
   - Vector resultante L2-normalizado (norma ≈ `1.0` dentro de `1e-5`).
   - Cero llamadas de red y cero lecturas de disco.

## Invariantes del Contrato `VectorStore`

1. **Idempotencia**: `upsert_batch` repetido con los mismos `(repo_id, object_type, object_key, provider_id, model)` y contenido no duplica filas.
2. **Consistencia dimensional**: `search` valida `query_vector.len() == meta.dims` (si existe `meta`); en caso contrario retorna `CoreError::EmbeddingDimensionMismatch`.
3. **Orden de similitud**: `search` retorna hasta `top_k` resultados ordenados de mayor a menor similitud coseno; desempates se resuelven deterministamente por `(object_type, object_key)` ascendente.
4. **Aislamiento por repositorio**: `search` y `count_embeddings` jamás mezclan registros de otro `repo_id`.
5. **Limpieza completa**: `delete_repo_vectors(repo_id)` elimina `vector_index_meta`, `embeddings` y `embedding_cache` del repositorio indicado.
6. **Sin `panic`**: cualquier fallo SQLite o de serialización de `vector_blob` se mapea a `CoreError::VectorStoreError`.
