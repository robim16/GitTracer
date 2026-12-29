# Implementation Plan: SPEC-004 — Store Vectorial Local y Pipeline de Embeddings

**Branch**: `feature/004-vector-store-embeddings-pipeline` | **Date**: 2026-12-29 | **Spec**: [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/004-vector-store-embeddings-pipeline/spec.md)  
**Input**: Feature specification from `specs/004-vector-store-embeddings-pipeline/spec.md`

## Summary

Completar la Etapa 2 (Parte 1) implementando:
1. Cierre formal de **ADR-01** (`sqlite-vec` embebido en la misma base SQLite por repositorio, detrás del trait `VectorStore`) y **ADR-02** (`EmbeddingProvider` desacoplado de vendors, proveedor `deterministic-local` offline para pruebas/entornos sin red y caché local por `(content_hash, provider_id, model, dims)`).
2. Migración SQLite *forward-only* **`v3 → v4`** (`004_embeddings_and_vector_cache`) añadiendo las tablas `vector_index_meta`, `embeddings` y `embedding_cache` dentro del mismo `index.db` por repositorio (sin requerir PostgreSQL ni almacenes paralelos).
3. Extractor acotado y determinista de `diff_summary` en `crates/gittracer-core/src/indexer/diff_summary.rs` (máx. **4 KB / 100 líneas por archivo**, máx. **16 KB por commit**, omisión de bytes binarios/no-UTF8 con marcador compacto y señal explícita de truncado), integrado al walk `git2` sin regresiones `O(n²)`.
4. Módulo `crates/gittracer-core/src/vector/` con los traits `VectorStore` y `EmbeddingProvider`, proveedor determinista `DeterministicLocalProvider` (sin red, vectores `f32` L2-normalizados), lector de configuración por variables de entorno (`.env` fuera de Git) e implementación `SqliteVectorStore` (almacenada en `index.db` bajo `#![forbid(unsafe_code)]`, preparada para extensión nativa `sqlite-vec` vía feature opcional).
5. Integración idempotente al pipeline de indexación `full` e `incremental`: la fase relacional siempre se confirma íntegra aunque el proveedor falle o no esté configurado; los embeddings se escriben en lotes transaccionales con seguimiento en `index_jobs` / `IndexStatus` y limpieza completa en `remove_repo_index`.
6. Nuevos errores tipados en `CoreError` (`EmbeddingProviderNotConfigured`, `EmbeddingDimensionMismatch`, `EmbeddingProviderError`, `VectorStoreError`, `VectorIndexIncompatible`) y pruebas automatizadas deterministas offline (incluyendo migración `v3 → v4`, reanudación tras fallo parcial y benchmark informal sobre fixture mediano).

## Technical Context

**Language/Version**: Rust (stable `>= 1.82`, workspace `crates/gittracer-core` y `crates/gittracer-cli`) + Python 3 (generador opcional de fixture mediano para pruebas de rendimiento).  
**Primary Dependencies**: `git2 0.21`, `rusqlite 0.32 (bundled)`, `serde 1.0`, `serde_json 1.0`, `sha2 0.10`, `thiserror 2.0`, `dirs 6.0` (todas ya presentes en el workspace; **cero dependencias obligatorias nuevas** para el núcleo offline).  
**Storage**: SQLite local-first por repositorio (`<app_data_dir>/repos/<repo_id>/index.db`), esquema **`v4`** (`CURRENT_SCHEMA_VERSION = 4`). Vectores `f32` little-endian y caché local persistidos en el mismo `index.db` detrás de `VectorStore`.  
**Testing**: `cargo test --workspace` (unit + integración con `git2` y SQLite reales en disco temporal, 100% offline), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo build --release`.  
**Target Platform**: Multiplataforma (Windows / Linux / macOS); normalización POSIX `/` en rutas internas y endianness little-endian explícito en serialización de vectores.  
**Project Type**: Workspace Rust (librería Core + CLI; `SPEC-004` no altera subcomandos CLI de consultas `explain` —eso corresponde a `SPEC-005`—).  
**Performance Goals**: Extracción de `diff_summary` en una sola pasada por delta (`O(commits + deltas)`); indexación completa + vectorización determinista sobre fixture mediano (~200–300 commits) en escala aproximadamente lineal sin regresiones `O(n²)`.  
**Constraints**: `#![forbid(unsafe_code)]` en `gittracer-core`; prohibido shell-out a `git` en hot path; prohibido `panic` en límites públicos/IPC; cero escrituras dentro de `.git`; cero tráfico de red en tests; API keys solo vía variables de entorno.  
**Scale/Scope**: Etapa 2 (Parte 1) del MVP. No incluye `explain_query`, prompts de LLM, UI ni MCP.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principio | Estado | Evaluación |
|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** | PASS | Habilita la base semántica del pilar **Pasado** (Etapa 2, parte 1) siguiendo exactamente el roadmap de `plan/development-plan.md`. |
| **II. Arquitectura Unidireccional y Local-First** | PASS | Todo reside en `gittracer-core` y en el único `index.db` local fuera de `.git`; cero shell-out a `git`; sin PostgreSQL ni servicios externos obligatorios; migración *forward-only* `v3 → v4`. |
| **III. Knowledge Layer Causal e Híbrido** | PASS | `diff_summary` estrictamente truncado (nunca diffs masivos completos); `EmbeddingProvider` desacoplado de vendors; prepara `SPEC-005`. |
| **IV. Mutaciones Seguras** | PASS | `SPEC-004` es solo lectura sobre el repositorio Git y working tree; solo escribe en el índice local aislado. |
| **V. Interfaces Consistentes y Contratos Tipados** | PASS | `CORE_API_VERSION = "0.4.0"`, errores tipados en `ErrorEnvelope` con mensajes en español, cero `panic`, fechas UTC ISO-8601. |
| **VI. Privacidad y Secretos** | PASS | Solo mensajes de commit y `diff_summary` truncado; binarios omitidos; API keys solo desde env (`.env` fuera de Git), nunca persistidas ni logueadas; limpieza total en `remove_repo_index`. |
| **VII. Testing Determinista** | PASS | Mock determinista offline `deterministic-local`, repos fixture reales con `git2` + SQLite, test de migración `v3 → v4`, test de interrupción/reanudación y verificación de escalamiento lineal en fixture mediano. |

**Post-Design Re-check**: PASS (cero violaciones; cero dependencias pesadas nuevas; `#![forbid(unsafe_code)]` respetado).

## Project Structure

### Documentation (this feature)

```text
specs/004-vector-store-embeddings-pipeline/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── checklists/
│   └── requirements.md
└── contracts/
    ├── core-api.md
    └── vector-store.md
```

### Source Code (affected files)

```text
crates/gittracer-core/src/
├── version.rs                    # Bump CORE_API_VERSION to "0.4.0"
├── error.rs                      # Add 5 typed embedding/vector CoreError variants
├── model.rs                      # Add EmbeddingObjectType, VectorIndexMeta, EmbeddingStats, VectorizationStatus
├── db/
│   ├── migrations.rs             # CURRENT_SCHEMA_VERSION = 4, MIGRATION_V4_SQL (v3 -> v4)
│   ├── mod.rs                    # Persist diff_summary in commit_files; clean vector tables on full replace
│   └── vector_repo.rs            # SQLite queries for vector_index_meta, embeddings, embedding_cache
├── indexer/
│   ├── diff_summary.rs           # Bounded diff_summary extractor (4 KB / 100 lines per file, 16 KB per commit, binary skip)
│   ├── walker.rs                 # Invoke bounded diff_summary extractor during git2 diff walk
│   └── mod.rs                    # Integrate idempotent batched embedding phase (resilient to offline/provider failures)
├── vector/
│   ├── mod.rs                    # Public re-exports, traits VectorStore & EmbeddingProvider, VectorIndexService
│   ├── config.rs                 # Env-driven EmbeddingConfig (never logs or stores API keys)
│   ├── deterministic.rs          # DeterministicLocalProvider (SHA-256 seeded L2-normalized f32 vectors, offline)
│   ├── validation.rs             # Dimension, finiteness (NaN/Inf), normalization, and SHA-256 content_hash helpers
│   └── sqlite_store.rs           # SqliteVectorStore implementing VectorStore on index.db (f32 LE BLOB, exact cosine)
└── lib.rs                        # Re-export new public APIs, traits, and types

crates/gittracer-core/tests/
├── vector_store_integration.rs   # Real git2 + SQLite integration tests (simple-linear, with-renames, merge-commit)
├── migration_v3_to_v4.rs         # Upgrade real v3 DB to v4 preserving 100% of lineage rows
└── vector_perf_linear.rs         # Medium deterministic fixture (~200-300 commits) linear-scaling verification
```

### Complexity Tracking

No se introducen violaciones constitucionales ni dependencias externas obligatorias. El diseño usa una única base SQLite (`index.db`) y mantiene `#![forbid(unsafe_code)]`.
