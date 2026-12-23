# Implementation Plan: SPEC-003 — Detección de Renames y Seguimiento de Linaje

**Branch**: `feature/003-file-lineage-rename-tracking` | **Date**: 2026-12-22 | **Spec**: [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/spec.md)  
**Input**: Feature specification from `specs/003-file-lineage-rename-tracking/spec.md`

## Summary

Completar la Etapa 1 (Parte 2) implementando:
1. Migración SQLite *forward-only* **`v2 → v3`** (`003_file_lineage_and_renames`) añadiendo `file_path_history`, `files.is_deleted` con índice único parcial para rutas activas, y `commit_files.old_path_at_commit` + `change_type = 'rename'`.
2. Detección de renames por similitud en `git2::Diff::find_similar` (`DEFAULT_RENAME_THRESHOLD = 50`, `copies = false`) manteniendo `file_id` determinista derivado de `(repo_id, first_seen_commit, initial_path)` y soporte para cadenas `A → B → C`, ciclos `A → B → A`, swaps en un mismo commit y separación de archivos eliminados+recreados.
3. Consultas de solo lectura en `gittracer-core`: `file_history(repo_path, file_path, follow_renames)` y `commit_summary(repo_path, hash)`, con errores tipados (`PathNotFound`, `CommitNotFound`, `InvalidCommitHash`) y advertencia transparente `is_stale`.
4. Comando CLI `gittracer history <path> [--no-follow]` (humano en español destacando renames + `--json`, `NO_COLOR`, exit codes `0/1/2/10`).
5. Fixture determinista offline `fixtures/repos/with-renames` (+ script generador y manifiesto JSON) y suite de pruebas de integración con `git2` y SQLite reales.

## Technical Context

**Language/Version**: Rust (stable, workspace existente en `crates/gittracer-core` y `crates/gittracer-cli`) + Python 3 (generador offline de fixtures).  
**Primary Dependencies**: `git2`, `rusqlite`, `serde`, `serde_json`, `sha2`, `thiserror`, `clap` (todas ya presentes en el workspace; cero dependencias nuevas).  
**Storage**: SQLite local-first por repositorio (`<app_data_dir>/repos/<repo_id>/index.db`), esquema `v3` (`CURRENT_SCHEMA_VERSION = 3`).  
**Testing**: `cargo test --workspace` (unit + integration con `git2` y SQLite reales en disco temporal), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo build --release`.  
**Target Platform**: Multiplataforma (Windows/Linux/macOS); normalización POSIX `/` en rutas internas.  
**Project Type**: Workspace Rust (librería Core + CLI).  
**Performance Goals**: Indexación completa y consultas sobre `with-renames` en `< 1 s`; sin walks `O(n^2)` ni `VACUUM`/`ANALYZE` en apertura.  
**Constraints**: Prohibido shell-out a `git` en Core; prohibido `panic` en límites públicos/IPC; cero escrituras dentro de `.git` o del working tree.  
**Scale/Scope**: Etapa 1 (Parte 2) del MVP; sin embeddings, RAG, módulos, UI ni MCP.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principio | Estado | Evaluación |
|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** | PASS | Refuerza directamente el pilar **Pasado** (linaje real de archivos a través de renames) y respeta estrictamente el orden de Etapa 1. |
| **II. Arquitectura Unidireccional y Local-First** | PASS | CLI consume solo `gittracer-core`; solo `git2` (sin shell-out); SQLite aislado fuera de `.git`; migración *forward-only* `v2 → v3`. |
| **III. Knowledge Layer Causal e Híbrido** | PASS | Preserva `file_id` estable mediante `file_path_history`, reporta `is_stale` y no alucina historia. |
| **IV. Mutaciones Seguras** | PASS | `SPEC-003` es 100% solo lectura sobre el repositorio; no introduce mutaciones. |
| **V. Interfaces Consistentes y Contratos Tipados** | PASS | `CORE_API_VERSION = "0.3.0"`, cero `panic`, errores tipados en `ErrorEnvelope`, rutas normalizadas `/`, UTC ISO-8601, CLI con `--json`, `NO_COLOR`, español y exit codes `0/1/2/10`. |
| **VI. Privacidad y Secretos** | PASS | 100% local y offline; sin llamadas de red ni credenciales. |
| **VII. Testing Determinista** | PASS | Fixture real `with-renames` determinista, integración real con `git2` y SQLite (sin mockear `libgit2`), y test de migración `v2 → v3`. |

**Post-Design Re-check**: PASS (cero violaciones, cero dependencias nuevas, *Complexity Tracking* vacío).

## Project Structure

### Documentation (this feature)

```text
specs/003-file-lineage-rename-tracking/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── checklists/
│   └── requirements.md
└── contracts/
    ├── core-api.md
    └── cli-contract.md
```

### Source Code (affected files)

```text
crates/gittracer-core/src/
├── version.rs              # Bump CORE_API_VERSION to "0.3.0"
├── error.rs                # Add PathNotFound, CommitNotFound, InvalidCommitHash
├── model.rs                # Add ChangeType, FileHistory*, CommitSummary*
├── normalize.rs            # Add derive_lineage_file_id and validate_commit_hash
├── db/
│   ├── migrations.rs       # CURRENT_SCHEMA_VERSION = 3, MIGRATION_V3_SQL (v2 -> v3)
│   ├── mod.rs              # Lineage-aware upsert_commit_chunk (swaps, intervals, is_deleted)
│   └── queries.rs          # Read-only queries for file_history and commit_summary
├── indexer/
│   ├── walker.rs           # Enable git2 Diff::find_similar (50%, copies=false)
│   └── mod.rs              # Pass rename records to lineage persistence
├── query.rs                # Public Core API: file_history() & commit_summary()
└── lib.rs                  # Re-export new public APIs and types

crates/gittracer-cli/src/
├── cli.rs                  # Add Commands::History { path, no_follow }
├── exit_codes.rs           # Map PathNotFound/CommitNotFound -> 2, InvalidCommitHash -> 1
├── output.rs               # Render human Spanish history (highlighting renames), --json, stale warning
└── main.rs                 # Dispatch Commands::History

fixtures/repos/
├── generate_with_renames.py
├── with-renames.manifest.json
└── with-renames/           # Generated deterministic repo fixture
```

## Notes

- En `spec.md`, la referencia documental a `v1 → v2` corresponde en código real a **`v2 → v3`** porque `SPEC-002` ya dejó `CURRENT_SCHEMA_VERSION = 2`. Se documenta explícitamente en `research.md`, `data-model.md` y este plan.
