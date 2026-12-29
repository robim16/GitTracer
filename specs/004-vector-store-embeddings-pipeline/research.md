# Research & Architectural Decisions: SPEC-004

**Feature**: `004-vector-store-embeddings-pipeline`  
**Date**: 2026-12-29

## 1. ADR-01 — Backend Vectorial Principal (`sqlite-vec` embebido en `index.db`)

- **Decision**: Mantener un único archivo SQLite por repositorio (`<app_data_dir>/repos/<repo_id>/index.db`) detrás del trait `VectorStore`. El almacenamiento lógico y los contratos de tabla están alineados con `sqlite-vec` (`vec0` por repositorio). Para el build offline actual que exige `#![forbid(unsafe_code)]` en `gittracer-core` y `rusqlite 0.32 (bundled)` sin dependencias de red adicionales, `SqliteVectorStore` persiste vectores `f32` en formato **little-endian `BLOB`** en la tabla `embeddings` (junto con `embedding_cache` y `vector_index_meta`) y ejecuta similitud coseno exacta en Rust dentro del mismo motor embebido; la aceleración vía extensión nativa C de `sqlite-vec` (`sqlite3_auto_extension`) queda preparada para habilitarse tras un crate adaptador aislado con feature flag opcional cuando el tamaño de corpus lo justifique.
- **Rationale**:
  - Una sola base SQLite por repositorio garantiza backups, atomicidad transaccional y limpieza trivial (`remove_repo_index`).
  - No introduce procesos paralelos (`LanceDB`) ni dependencias C no cacheadas en el entorno offline.
  - Preserva `#![forbid(unsafe_code)]` en `gittracer-core` (requerido por `Cargo.toml`).
  - La similitud coseno exacta en Rust sobre `f32` normalizados es instantánea (sub-milisegundo) para repositorios MVP de cientos o pocos miles de commits.
- **Alternatives considered**:
  - **`LanceDB` paralelo**: Descartado para MVP por añadir un segundo motor de almacenamiento, mayor huella de dependencias/compilación y riesgo de desincronización con SQLite. Reconsiderable en Post-MVP (`SPEC-019`).
  - **Registro directo de `sqlite3_auto_extension` en `gittracer-core`**: Descartado por chocar con `#![forbid(unsafe_code)]` y requerir descarga/compilación de un crate C adicional en entorno sin red.

## 2. ADR-02 — Proveedor de Embeddings por Defecto y Política de Caché Local

- **Decision**:
  - Definir el trait `EmbeddingProvider` desacoplado de vendors (`provider_id`, `model`, `dims`, `embed_batch`).
  - Incluir `DeterministicLocalProvider` (`provider_id = "deterministic-local"`, `model = "hash-sha256-v1"`, `dims = 64` por defecto) que genera vectores `f32` L2-normalizados a partir del texto normalizado usando `SHA-256` (ya disponible en el workspace).
  - La configuración externa se lee exclusivamente de variables de entorno (`GITTRACER_EMBEDDING_PROVIDER`, `GITTRACER_EMBEDDING_MODEL`, `GITTRACER_EMBEDDING_DIMS`, y la variable de credencial del proveedor cuando aplique), sin persistir secretos en SQLite ni emitirlos en logs/errores.
  - **Caché local**: Tabla `embedding_cache` indexada por `(content_hash, provider_id, model, dims)`. Antes de invocar `embed_batch`, el pipeline consulta la caché y solo envía textos con *cache miss*.
- **Rationale**:
  - Permite ejecutar toda la suite `cargo test` y el uso offline sin API key ni tráfico de red.
  - Evita recomputar embeddings para textos idénticos en reindexaciones o entre commits similares.
  - Mantiene `gittracer-core` libre de clientes HTTP o acoplamiento a un vendor concreto.
- **Alternatives considered**:
  - **Acoplar OpenAI o Voyage como default obligatorio**: Descartado por violar la independencia de vendors y el principio local-first.
  - **Incluir runtime ONNX/fastembed en MVP**: Descartado por el peso de dependencias/modelos binarios (>100 MB) y restricciones de compilación multiplataforma sin justificación previa.

## 3. Estrategia de `diff_summary` Truncado y Prevención de `O(n²)`

- **Decision**:
  - Extraer `diff_summary` durante la misma pasada `git2::Diff` ya ejecutada por `extract_commit_files` en `walker.rs`, usando `git2::Patch::from_diff(&diff, delta_idx)` o callbacks acotados de `diff.foreach` que corten la lectura apenas se alcance el presupuesto de bytes/líneas.
  - Límites por defecto (constantes exportadas):
    - `MAX_DIFF_SUMMARY_BYTES_PER_FILE = 4096` (4 KB)
    - `MAX_DIFF_SUMMARY_LINES_PER_FILE = 100`
    - `MAX_DIFF_SUMMARY_BYTES_PER_COMMIT = 16384` (16 KB)
  - Para deltas binarios (`delta.flags().is_binary()` o bytes no-UTF8 con `NUL`), omitir el contenido y emitir un marcador compacto: `[binary] <change_type> <path>`.
  - Al truncar por archivo o por commit, anexar el marcador explícito `\n[... truncated]`.
  - Normalizar saltos de línea a `\n` y recortar en límites de carácter UTF-8 válidos (nunca cortar un codepoint por la mitad).
- **Rationale**:
  - Garantiza complejidad lineal `O(total_output_bytes)` y memoria acotada incluso en monorepos con archivos generados o lockfiles gigantes.
  - Evita enviar blobs completos a proveedores externos de embeddings (privacidad).
  - Usa exclusivamente `git2` sin shell-out a `git`.

## 4. Resiliencia ante Fallos Parciales e Incompatibilidad Vectorial

- **Decision**:
  - Separar la ejecución de `reindex` en dos fases lógicas dentro del mismo job:
    1. **Fase relacional**: walk `git2` + `diff_summary` truncado + persistencia en `commits`, `files`, `file_path_history`, `commit_files` y actualización de `last_indexed_commit`.
    2. **Fase vectorial**: verificación de `vector_index_meta` → lectura de objetos pendientes → lookup en `embedding_cache` → `embed_batch` por lotes (`EMBEDDING_BATCH_SIZE = 32`) → validación (`dims`, finitud `NaN`/`Inf`, normalización) → upsert transaccional en `embeddings` y `embedding_cache`.
  - Si la fase vectorial falla por `EmbeddingProviderNotConfigured`, `EmbeddingProviderError`, `EmbeddingDimensionMismatch` o `VectorIndexIncompatible`, la fase relacional **se mantiene confirmada** y se registra un resumen estructurado con los objetos pendientes (`pending_embeddings_count`) y el mensaje de advertencia en español.
  - En `mode = Full`, si se detecta un `VectorIndexIncompatible`, no se destruye silenciosamente el índice relacional; se reporta el error tipado y el usuario/consumidor debe solicitar reconstrucción vectorial explícita (`rebuild_vectors`).
- **Rationale**:
  - Evita perder el trabajo de indexación relacional en entornos offline o cuando se agota una cuota de API.
  - Permite reanudar exactamente desde los embeddings faltantes sin duplicados.

## 5. Compatibilidad de Migración `v3 → v4`

- **Decision**:
  - Incrementar `CURRENT_SCHEMA_VERSION` de `3` a `4`.
  - La migración `004_embeddings_and_vector_cache` es estrictamente aditiva (*forward-only*): crea `vector_index_meta`, `embeddings` y `embedding_cache` con sus índices y actualiza `repositories.index_version = 4`, sin reconstruir ni borrar `commits`, `files`, `commit_files` ni `file_path_history`.
- **Rationale**:
  - Cero riesgo de pérdida de datos en bases `v3` existentes.
  - Verificable fácilmente con un test dedicado `migration_v3_to_v4.rs`.
