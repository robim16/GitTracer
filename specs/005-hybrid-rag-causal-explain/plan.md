# Implementation Plan: Motor de Recuperación Híbrida y Explicación Causal (`SPEC-005`)

**Branch**: `feature/005-hybrid-rag-causal-explain` | **Date**: 2026-12-30 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/005-hybrid-rag-causal-explain/spec.md`

**Etapa del Plan**: Etapa 2 — Knowledge queries + RAG v1 (Semanas 4–6, parte 2)

**Skills de Referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`

## Summary

Implementar el motor de recuperación híbrida y multi-granular del Knowledge Layer en `gittracer-core` junto con el comando de primera clase `gittracer explain <query>` en `gittracer-cli`:

- **Recuperación híbrida (`crates/gittracer-core/src/retrieval/`)**: fusión determinista de similitud vectorial (`VectorStore` + `EmbeddingProvider` de `SPEC-004`), coincidencia estructural (`path`, `author`, rango UTC y puntuación léxica acotada sobre mensaje/`diff_summary`), linaje (`file_id` resuelto vía `file_path_history` siguiendo renames por defecto) y señal temporal, con renormalización de pesos cuando falten señales.
- **Contratos Core públicos**: `explain_query(repo_path, natural_language, filters?) -> Result<RetrievalResult, CoreError>` (con opción de inyectar `&dyn EmbeddingProvider` para tests/proveedores custom y wrapper por defecto usando `DeterministicLocalProvider` / `EmbeddingConfig`) y `related_commits(repo_path, target, limit?) -> Result<Vec<RelatedCommit>, CoreError>`.
- **Política estricta anti-alucinación**: validación de existencia en SQLite de todo `commit_hash` y ruta devuelta; respuestas explícitas `not_found` (`"no encontrado"`) o `incomplete_index` (`"índice incompleto"`) con `confidence: low`; degradación controlada cuando no hay embeddings; tope `confidence <= medium` cuando el índice esté `stale`; y rechazo explícito de espacios vectoriales incompatibles (`VectorIndexIncompatible`).
- **Parsing y validación UTC sin dependencias extra**: extensión pura de `time_utc.rs` (`parse_iso8601_to_utc`) y nuevos errores tipados `InvalidQuery` e `InvalidDateRange` en `CoreError`.
- **CLI**: `gittracer explain <query>` con `--path`, `--author`, `--from`, `--to`, `--limit` y flags globales (`--repo`, `--json`, `--verbose`, `NO_COLOR`).

## Technical Context

**Language/Version**: Rust (stable, workspace edition vigente en `Cargo.toml`)

**Primary Dependencies**: Reutiliza únicamente crates ya presentes en el workspace (`git2`, `rusqlite`, `serde`, `serde_json`, `thiserror`, `clap`). **Cero dependencias nuevas**.

**Storage**: SQLite local existente (`CURRENT_SCHEMA_VERSION = 4` de `SPEC-004`: `repositories`, `commits`, `files`, `commit_files`, `file_path_history`, `index_jobs`, `vector_index_meta`, `embeddings`, `embedding_cache`). Solo lectura en `SPEC-005` — no requiere nueva migración ni cambios destructivos.

**Testing**: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`. Unit tests de scoring/renormalización/desempate/validación + tests de integración reales con `git2`, SQLite y `SqliteVectorStore` sobre `fixtures/repos/` (`simple-linear`, `with-renames`, `merge-commit`) + tests de contrato CLI con `assert_cmd` / `Command`.

**Target Platform**: Windows / macOS / Linux (local-first, offline, CLI de primera clase).

**Project Type**: Rust workspace monorepo (`crates/gittracer-core`, `crates/gittracer-cli`).

**Performance Goals**: `< 1s` en consultas `explain_query` y `related_commits` sobre fixtures locales medianos con proveedor determinista offline; sin escaneos `O(n^2)` evidentes.

**Constraints**:
- `#![forbid(unsafe_code)]` y `deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)` en código de producción.
- Sin shell-out a `git`.
- Sin prompts, SDKs ni llamadas a LLMs externos en `gittracer-core`.
- Sin mutaciones sobre working tree ni `.git`.
- Sin red en pruebas automatizadas.

**Scale/Scope**: Repositorios MVP locales (cientos a pocos miles de commits); optimización para monorepos masivos queda en `SPEC-019` (Post-MVP).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principio / Regla | Estado | Evidencia en el diseño |
|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** | PASS | Refuerza directamente el pilar **Pasado** (Etapa 2, parte 2) con recuperación híbrida basada en evidencia real. |
| **II. Arquitectura Unidireccional y Local-First** | PASS | Toda la lógica vive en `gittracer-core/src/retrieval/`; `gittracer-cli` solo parsea flags y formatea salida. Usa SQLite local + `VectorStore` abstracto. Sin shell-out a `git`. |
| **III. Knowledge Layer Causal, Híbrido y Anti-Alucinación** | PASS | Combina `vector` + `structural` + `lineage` (`file_id` con renames) + `temporal`. Granularidad `commit` / `commit_file`. Verifica existencia real en SQLite y responde `"no encontrado"` / `"índice incompleto"` sin alucinar. |
| **IV. Mutaciones Seguras (`preview`/`apply`)** | PASS (`N/A`) | `SPEC-005` es estrictamente solo lectura; no modifica working tree ni `.git`. |
| **V. Interfaces Consistentes y UX CLI** | PASS | Contratos JSON tipados con `CORE_API_VERSION` y `ErrorEnvelope`; salida humana (respeta `NO_COLOR`) + `--json` + `--verbose`, `stdout`/`stderr` separados y exit codes estables `0/1/2/10`. |
| **VI. Privacidad y Secretos** | PASS | No transmite el repositorio completo ni expone API keys en logs/errores; solo embeddings locales deterministas por defecto. |
| **VII. Testing Determinista con Repos Reales** | PASS | Unit tests + integración con `git2`/SQLite reales sobre `fixtures/repos/` + tests CLI de salida y exit codes, sin red. |
| **Guardarrailes §11 (Instalador NSIS)** | PASS (`N/A`) | Shell Tauri (`crates/gittracer-tauri`, `apps/desktop`) aún no existe (Etapa 5). |

**Post-design re-check**: PASS — ninguna violación ni desviación arquitectónica; no se requiere *Complexity Tracking*.

## Project Structure

### Documentation (this feature)

```text
specs/005-hybrid-rag-causal-explain/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── checklists/
│   └── requirements.md
└── contracts/
    ├── core-api-contract.md
    └── cli-contract.md
```

### Source Code (files to add/modify)

```text
crates/gittracer-core/
├── src/
│   ├── lib.rs                      # Exportar retrieval::{explain_query, explain_query_with_provider, related_commits, related_commits_with_provider, ...} y nuevos tipos
│   ├── error.rs                    # Añadir CoreError::InvalidQuery e CoreError::InvalidDateRange (+ code() y to_envelope())
│   ├── time_utc.rs                 # Añadir parse_iso8601_to_utc() y utilidades de comparación temporal UTC sin nuevas deps
│   ├── model.rs                    # Añadir RetrievalFilters, RetrievalResult, Evidence, PartialScores, SignalWeights, ConfidenceLevel, RetrievalStatus, EvidenceGranularity, EvidenceSource, RetrievalIndexState, RelatedTarget, RelatedCommit
│   ├── db/
│   │   └── queries.rs              # Añadir helpers de lectura filtrada (candidatos por path/file_id, author, rango UTC y metadatos de commits/commit_files)
│   └── retrieval/                  # NUEVO módulo cohesivo
│       ├── mod.rs                  # API pública: explain_query, explain_query_with_provider, related_commits, related_commits_with_provider, constantes por defecto
│       ├── validation.rs           # Validación de query (vacía/longitud máx), limit (1..=50), fechas (from <= to) y filtros
│       ├── scoring.rs              # Puntuación léxica acotada, señal temporal, renormalización de pesos, umbrales de confidence y desempate determinista
│       ├── engine.rs               # Pipeline híbrido explain_query (prefiltro duro AND -> vector + lexical/lineage/temporal -> verificación SQLite -> Evidence)
│       └── related.rs              # Lógica de related_commits(commit_hash | path, limit)
└── tests/
    └── retrieval_integration.rs    # Tests de integración reales con git2 + SQLite + SqliteVectorStore sobre fixtures

crates/gittracer-cli/
├── src/
│   ├── cli.rs                      # Añadir Commands::Explain { query, path, author, from, to, limit }
│   ├── main.rs                     # Handler run_explain()
│   ├── output.rs                   # Renderizado humano (con --verbose y NO_COLOR) y JSON para RetrievalResult
│   └── exit_codes.rs               # Mapear InvalidQuery/InvalidDateRange -> 1 y alinear VectorIndexIncompatible -> 2
└── tests/
    └── cli_explain.rs              # Tests de contrato CLI (humano, --json, --verbose, filtros, stale, not_found, exit codes)
```

**Structure Decision**: Mantener la arquitectura unidireccional existente del monorepo Rust (`gittracer-core` → `gittracer-cli`). El nuevo módulo `retrieval/` separa validación, scoring puro (altamente testeable en unit tests), motor híbrido `engine.rs` y `related.rs` siguiendo responsabilidad única (SRP) y sin inflar `query.rs`.

## Complexity Tracking

> No hay violaciones constitucionales ni dependencias adicionales que justificar.

| Aspecto | Decisión | Justificación |
|---|---|---|
| Cero dependencias nuevas | Parsing ISO-8601 UTC puro en `time_utc.rs` | `time_utc.rs` ya implementa `civil_from_days` en ~30 líneas; la inversa (`days_from_civil`) evita añadir `chrono`/`time` al workspace. |
| Sin migración SQLite v5 | Reutiliza esquema v4 | Todas las tablas e índices (`commits(repo_id, authored_at)`, `file_path_history(repo_id, path)`, `commit_files(file_id)`, `embeddings(repo_id, object_type)`) ya existen desde `SPEC-002..004`. |
| Inyección de proveedor | `explain_query` + `explain_query_with_provider` | Permite pruebas deterministas y futuros proveedores externos sin acoplar el Core ni obligar a todos los callers a construir el provider manualmente. |
