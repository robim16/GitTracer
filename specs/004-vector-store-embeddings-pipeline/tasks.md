# Tasks: SPEC-004 — Store Vectorial Local y Pipeline de Embeddings

**Input**: Design documents from `specs/004-vector-store-embeddings-pipeline/`  
**Prerequisites**: [plan.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/plan.md), [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/spec.md), [research.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/research.md), [data-model.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/data-model.md), [contracts/core-api.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/contracts/core-api.md), [contracts/vector-store.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/contracts/vector-store.md).

**Format**: `[ID] [P?] [Story?] Description with exact file path`  
- **[P]**: Ejecutable en paralelo (archivos independientes, sin dependencias pendientes).
- **[Story]**: Mapeo a la historia de usuario (`[US1]`..`[US5]`).

---

## Phase 1: Setup & Versioning

**Purpose**: Actualizar versión de contrato Core y preparar la estructura base de módulos y errores tipados.

- [ ] T001 Actualizar `CORE_API_VERSION` a `"0.4.0"` en `crates/gittracer-core/src/version.rs`.
- [ ] T002 [P] Agregar las 5 variantes tipadas de `CoreError` (`EmbeddingProviderNotConfigured`, `EmbeddingDimensionMismatch`, `EmbeddingProviderError`, `VectorStoreError`, `VectorIndexIncompatible`), sus códigos en inglés, `to_envelope()` y mensajes en español sin secretos en `crates/gittracer-core/src/error.rs`.
- [ ] T003 [P] Agregar tipos de dominio (`EmbeddingObjectType`, `VectorIndexMeta`, `VectorRecord`, `VectorSearchHit`, `EmbeddingStats`, `VectorIndexStatus`, `DiffSummaryLimits`) en `crates/gittracer-core/src/model.rs`, respetando las definiciones canónicas de `data-model.md` (`embeddings.object_type`, `vector_index_meta.dims`, `embeddings.dims`).

---

## Phase 2: Foundational (Schema v4 & Vector Contracts)

**Purpose**: Prerequisitos bloqueantes compartidos por todas las historias de usuario (migración `v3 → v4`, traits y validación de vectores).

- [ ] T004 Implementar migración *forward-only* `v3 → v4` (`CURRENT_SCHEMA_VERSION = 4`, `004_embeddings_and_vector_cache`) en `crates/gittracer-core/src/db/migrations.rs` creando `vector_index_meta` (`data-model.md`: `vector_index_meta.dims`), `embeddings` (`data-model.md`: `embeddings.object_type`, `embeddings.dims`, `embeddings.vector_blob`), `embedding_cache` (`data-model.md`: `embedding_cache.dims`, `embedding_cache.vector_blob`), sus índices y verificación en `verify_required_tables`.
- [ ] T005 [P] Crear `crates/gittracer-core/src/vector/validation.rs` con helpers puros para `content_hash` (`SHA-256` hexadecimal en minúsculas del texto normalizado), validación de `dims`, finitud (`!is_nan() && !is_infinite()`), normalización L2 y serialización/deserialización `f32` little-endian `BLOB`.
- [ ] T006 [P] Crear `crates/gittracer-core/src/vector/config.rs` para resolver `EmbeddingConfig` exclusivamente desde variables de entorno (`GITTRACER_EMBEDDING_PROVIDER`, `GITTRACER_EMBEDDING_MODEL`, `GITTRACER_EMBEDDING_DIMS`) sin persistir ni exponer secretos.
- [ ] T007 [P] Crear `crates/gittracer-core/src/vector/mod.rs` definiendo los traits públicos `EmbeddingProvider` y `VectorStore` conforme a `contracts/core-api.md` y `contracts/vector-store.md`.

**Checkpoint**: Esquema `v4`, errores tipados y contratos base listos para implementar las historias de usuario.

---

## Phase 3: User Story 1 — Extracción acotada de `diff_summary` truncado (Priority: P1) 🎯 MVP

**Goal**: Extraer y persistir resúmenes truncados deterministas en `commit_files.diff_summary` omitiendo contenido binario y evitando regresiones `O(n²)`.

**Independent Test**: Indexar un repositorio fixture con cambios de texto, un binario y un diff gigante; comprobar topes de **4 KB / 100 líneas por archivo**, **16 KB por commit**, marcador binario y marca de truncado.

- [ ] T008 [US1] Implementar extractor acotado en `crates/gittracer-core/src/indexer/diff_summary.rs` con constantes `MAX_DIFF_SUMMARY_BYTES_PER_FILE` (`4096`), `MAX_DIFF_SUMMARY_LINES_PER_FILE` (`100`) y `MAX_DIFF_SUMMARY_BYTES_PER_COMMIT` (`16384`), omisión de binarios (`[binary] <change_type> <path>`), recorte UTF-8 seguro y marcador `\n[... truncated]`.
- [ ] T009 [US1] Integrar `diff_summary` en `CommitFileWriteRecord` y en el walk `git2` de `crates/gittracer-core/src/indexer/walker.rs` en una sola pasada por delta (`O(commits + deltas)`).
- [ ] T010 [US1] Persistir `commit_files.diff_summary` (`data-model.md`: `commit_files.diff_summary`) en `upsert_commits_in_tx` dentro de `crates/gittracer-core/src/db/mod.rs`.
- [ ] T011 [P] [US1] Agregar unit tests para truncado por archivo/commit, recorte UTF-8, archivos binarios/no-UTF8 y determinismo en `crates/gittracer-core/src/indexer/diff_summary.rs`.

---

## Phase 4: User Story 2 — Proveedor de embeddings determinista offline (Priority: P1)

**Goal**: Implementar `DeterministicLocalProvider` offline (cero red, L2-normalizado, reproducible) y validaciones de privacidad/errores.

**Independent Test**: Ejecutar dos rondas independientes de `embed_batch` sobre los mismos textos y comprobar vectores idénticos normalizados; verificar rechazo ante dimensiones erróneas o valores `NaN`/`Inf`.

- [ ] T012 [US2] Implementar `DeterministicLocalProvider` en `crates/gittracer-core/src/vector/deterministic.rs` (`provider_id = "deterministic-local"`, `model = "hash-sha256-v1"`, `dims = 64` por defecto, generación determinista vía `SHA-256` y normalización L2).
- [ ] T013 [P] [US2] Agregar unit tests en `crates/gittracer-core/src/vector/deterministic.rs` y `crates/gittracer-core/src/vector/validation.rs` verificando determinismo, norma L2 ≈ `1.0`, rechazo de `NaN`/`Inf`, mismatch de `dims` y resolución de `EmbeddingConfig` (incluyendo `EmbeddingProviderNotConfigured`).

---

## Phase 5: User Story 3 — Store vectorial SQLite e indexación incremental idempotente (Priority: P1)

**Goal**: Implementar `SqliteVectorStore` en `index.db`, caché local por `(content_hash, provider_id, model, dims)` e integración resiliente al pipeline `full`/`incremental` con limpieza en `remove_repo_index`.

**Independent Test**: Indexar `simple-linear`, `with-renames` y `merge-commit` con proveedor determinista; agregar un commit nuevo y reindexar incremental comprobando cero duplicados y reutilización de caché; simular fallo de proveedor y confirmar que la fase relacional permanece intacta y se reanuda.

- [ ] T014 [US3] Implementar repositorio SQLite de metadatos/caché en `crates/gittracer-core/src/db/vector_repo.rs` (`vector_index_meta`, `embeddings`, `embedding_cache`, lookups por `content_hash`, consulta de objetos pendientes y borrado por `repo_id`).
- [ ] T015 [US3] Implementar `SqliteVectorStore` (trait `VectorStore`) en `crates/gittracer-core/src/vector/sqlite_store.rs` usando `index.db` (`f32` LE `BLOB`, similitud coseno exacta, orden determinista en empates y limpieza completa en `delete_repo_vectors`).
- [ ] T016 [US3] Implementar servicio de vectorización por lotes `index_embeddings` y lectura `embedding_status` en `crates/gittracer-core/src/vector/mod.rs` (omitiendo mensajes vacíos, consultando `embedding_cache` antes de `embed_batch`, validando dimensiones/finitud y escribiendo en lotes transaccionales de `EMBEDDING_BATCH_SIZE = 32`).
- [ ] T017 [US3] Integrar la fase vectorial resiliente dentro de `run_background_index_job` en `crates/gittracer-core/src/indexer/mod.rs` (manteniendo confirmada la fase relacional ante fallos o ausencia de proveedor externo) y verificar limpieza de vectores en `remove_repo_index` y `replace_full_index_and_complete` (`crates/gittracer-core/src/db/mod.rs`).
- [ ] T018 [US3] Re-exportar nuevos módulos, traits, constantes, funciones y tipos públicos desde `crates/gittracer-core/src/lib.rs`.
- [ ] T019 [US3] Crear tests de integración con `git2` y SQLite reales en `crates/gittracer-core/tests/vector_store_integration.rs` cubriendo `simple-linear`, `with-renames`, `merge-commit`, incremental idempotente, caché local, fallo parcial/reanudación, búsqueda coseno y limpieza con `remove_repo_index`.

---

## Phase 6: User Story 4 — Protección ante cambio de modelo o dimensiones (Priority: P2)

**Goal**: Impedir la mezcla silenciosa de vectores incompatibles y preservar tablas relacionales hasta reconstrucción explícita.

**Independent Test**: Indexar con `(model A, dims 64)` y luego intentar `index_embeddings` con `(model B, dims 128)` con `rebuild = false`; verificar `VectorIndexIncompatible`, datos relacionales intactos y éxito al usar `rebuild = true`.

- [ ] T020 [US4] Agregar pruebas de incompatibilidad de espacio vectorial (`VectorIndexIncompatible`), mismatch dimensional (`EmbeddingDimensionMismatch`) y reconstrucción explícita (`rebuild = true`) en `crates/gittracer-core/tests/vector_store_integration.rs`.

---

## Phase 7: User Story 5 — Migración `v3 → v4` y verificación de rendimiento lineal (Priority: P2)

**Goal**: Garantizar actualización segura desde bases `v3` reales y ausencia de regresiones `O(n²)` en indexación mediana.

**Independent Test**: Abrir una DB `v3` real con datos de `with-renames`, migrar a `v4` verificando 100% de filas preservadas; indexar un fixture temporal determinista de ~250 commits y comprobar tiempo acotado/lineal.

- [ ] T021 [P] [US5] Crear `crates/gittracer-core/tests/migration_v3_to_v4.rs` probando upgrade real desde `v3` a `v4` preservando `commits`, `files`, `commit_files` y `file_path_history`.
- [ ] T022 [P] [US5] Crear `crates/gittracer-core/tests/vector_perf_linear.rs` generando un repositorio fixture temporal determinista (~250 commits con texto y un binario/diff extenso) y verificando indexación full + incremental determinista sin regresiones `O(n²)`.

---

## Phase 8: Polish & Verification Gate

**Purpose**: Verificación integral de calidad antes de fusionar la rama feature en `develop`.

- [ ] T023 Ejecutar suite completa `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo build --release`.
- [ ] T024 Ejecutar smoke test de CLI (`gittracer index --repo fixtures/repos/with-renames --full --json` y `gittracer history`) conforme a `quickstart.md` y confirmar árbol limpio tras commits atómicos.

---

## Dependencies & Execution Order

- **Phase 1 (Setup)** → **Phase 2 (Foundational)** → **Phase 3 (US1)** → **Phase 4 (US2)** → **Phase 5 (US3)** → **Phase 6 (US4)** → **Phase 7 (US5)** → **Phase 8 (Polish)**.
- Tareas paralelizables: `(T002, T003)`, `(T005, T006, T007)`, `(T021, T022)`.
- **Alcance MVP mínimo**: Phases 1–5 entregan el pipeline vectorial offline completo, idempotente y resiliente.

## Commit Strategy (atómicos locales en `feature/004-vector-store-embeddings-pipeline`)

1. `feat(core): bump CORE_API_VERSION y errores tipados vectoriales [SPEC-004]` (Phases 1–2 partial)
2. `feat(db): migración SQLite v3 a v4 para embeddings y caché [SPEC-004]` (T004)
3. `feat(indexer): extracción acotada de diff_summary truncado [SPEC-004]` (Phase 3)
4. `feat(vector): proveedor determinista offline, SqliteVectorStore y caché [SPEC-004]` (Phases 4–5)
5. `test(vector): integración, migración v3->v4 y rendimiento lineal [SPEC-004]` (Phases 5–7)
