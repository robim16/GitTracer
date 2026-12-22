---
description: "Task list for SPEC-003 — Detección de Renames y Seguimiento de Linaje de Archivos"
---

# Tasks: SPEC-003 — Detección de Renames y Seguimiento de Linaje

**Input**: Design documents from `specs/003-file-lineage-rename-tracking/`  
**Prerequisites**: [plan.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/plan.md), [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/spec.md), [research.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/research.md), [data-model.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/data-model.md), [core-api.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/contracts/core-api.md), [cli-contract.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/contracts/cli-contract.md)

**Tests**: Se incluyen pruebas unitarias, de migración `v2 → v3`, de integración real con `git2` + SQLite y de contrato CLI por mandato constitucional (`Principio VII`).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Ejecutable en paralelo (archivos distintos, sin dependencias pendientes)
- **[Story]**: Traza la tarea a su historia en `spec.md` (`[US1]`, `[US2]`, `[US3]`, `[US4]`)
- Cada tarea incluye rutas exactas y citas a `data-model.md` cuando implementa campos con restricciones

---

## Phase 1: Setup (Fixture Determinista Compartido)

**Purpose**: Preparar el fixture determinista `with-renames` requerido por `US1`–`US4` y tests de integración reales.

- [ ] T001 Create deterministic offline fixture generator script covering chain `A → B → C`, directory move, rename+edit (>50% similarity), delete+recreate at same path, and copy without rename in `fixtures/repos/generate_with_renames.py`
- [ ] T002 Run `fixtures/repos/generate_with_renames.py` twice offline to verify identical commits/UTC timestamps and commit generated manifest in `fixtures/repos/with-renames.manifest.json`
- [ ] T003 [P] Document `with-renames` fixture regeneration and verification command in `fixtures/repos/README.md`

---

## Phase 2: Foundational (Esquema v3, Contratos Base y Errores Tipados)

**Purpose**: Bloqueos compartidos que deben estar completos antes de implementar las historias de usuario.

- [ ] T004 [P] Bump `CORE_API_VERSION` to `"0.3.0"` in `crates/gittracer-core/src/version.rs`
- [ ] T005 [P] Add `PathNotFound`, `CommitNotFound`, and `InvalidCommitHash` variants (with `code()` and `to_envelope()`) in `crates/gittracer-core/src/error.rs` per `contracts/core-api.md`
- [ ] T006 [P] Add `derive_lineage_file_id(repo_id, first_seen_commit, initial_path)` and `validate_commit_hash(raw)` helpers (with unit tests) in `crates/gittracer-core/src/normalize.rs`
- [ ] T007 [P] Add `ChangeType`, `FileHistoryEntry`, `FileHistoryResult`, `CommitFileSummary`, and `CommitSummary` structs per `data-model.md` (`FileHistoryEntry.old_path_at_commit`, `FileHistoryResult.stale_reason`, `CommitFileSummary.old_path_at_commit`, `CommitFileSummary.diff_summary`, `CommitSummary.stale_reason`) in `crates/gittracer-core/src/model.rs`
- [ ] T008 Bump `CURRENT_SCHEMA_VERSION` to `3`, implement atomic forward-only `MIGRATION_V3_SQL` (`003_file_lineage_and_renames`) updating `files.is_deleted` with partial unique index, `commit_files.old_path_at_commit` and `commit_files.change_type` check (`'rename'`), creating `file_path_history` (`file_path_history.end_commit` nullable) and seeding initial intervals from `v2` rows, and update `verify_required_tables` in `crates/gittracer-core/src/db/migrations.rs`

**Checkpoint**: Esquema `v3`, tipos de dominio, helpers y errores listos.

---

## Phase 3: User Story 1 — Detección de Renames y Linaje Estable en Indexación (Priority: P1) 🎯 MVP

**Goal**: Detectar renames durante indexación `Full` e `Incremental` usando `git2::Diff::find_similar`, preservar `file_id` estable y registrar intervalos en `file_path_history`.

**Independent Test**: Indexar `fixtures/repos/with-renames` en `GITTRACER_DATA_DIR` temporal y verificar en SQLite que `A → B → C` comparte un único `file_id`, que los intervalos en `file_path_history` son correctos, que eliminar+recrear genera `2` `file_id` distintos, que una copia genera nuevo `file_id` y que reindexación incremental ante un rename nuevo extiende el linaje sin duplicados.

### Implementation for User Story 1

- [ ] T009 [US1] Extend `CommitFileWriteRecord` with `old_path: Option<String>` and update `upsert_commits_in_tx` to process each commit in two phases (snapshot active `file_id`s, then close intervals / update `files.is_deleted` / apply renames & adds / insert `commit_files`) handling swaps (`A → B` + `B → A`), cycles (`A → B → A`), delete+recreate, and incremental extension per `data-model.md` (`files.is_deleted`, `file_path_history.end_commit`, `commit_files.old_path_at_commit`, `commit_files.change_type`) in `crates/gittracer-core/src/db/mod.rs`
- [ ] T010 [US1] Enable `git2::Diff::find_similar` with `DEFAULT_RENAME_THRESHOLD = 50`, `renames(true)`, `copies(false)`, and `renames_from_rewrites(false)` in `extract_commit_files` so renames emit `change_type = "rename"` with normalized `old_path` and copies remain `"add"` in `crates/gittracer-core/src/indexer/walker.rs`
- [ ] T011 [US1] Re-export `DEFAULT_RENAME_THRESHOLD` (if public) and ensure `run_background_index_job` prunes orphan `file_path_history` rows in `Full` mode and keeps `file_id` deterministic across repeated full reindexes in `crates/gittracer-core/src/indexer/mod.rs`

### Tests for User Story 1

- [ ] T012 [P] [US1] Add integration tests with real `git2` + SQLite against `with-renames` verifying chain `A → B → C` single `file_id`, directory move, rename+edit (>50%), copy vs rename, delete+recreate distinct `file_id`, swap in single commit, cycle `A → B → A`, deterministic double full reindex, and incremental rename extension in `crates/gittracer-core/tests/rename_lineage.rs`

**Checkpoint**: User Story 1 verificada de forma independiente.

---

## Phase 4: User Story 2 — Consultas Core `file_history` y `commit_summary` (Priority: P1)

**Goal**: Exponer `file_history(repo_path, file_path, follow_renames)` y `commit_summary(repo_path, commit_hash)` en modo solo lectura con orden descendente determinista, manejo de rutas antiguas/eliminadas y advertencia no bloqueante `is_stale`.

**Independent Test**: Invocar `file_history` sobre ruta actual, ruta antigua y ruta eliminada con `follow_renames = true` y `false`, invocar `commit_summary` con hash completo, prefijo corto y hash inexistente, y validar `is_stale: true` tras un `git commit --amend` externo.

### Implementation for User Story 2

- [ ] T013 [US2] Implement read-only SQLite query helpers for resolving `file_id` from `file_path_history` (most recent lineage, `has_multiple_lineages_for_path`), loading history entries (with/without rename following) with deterministic descending ordering (authored_at UTC, DAG topological tie-breaker, hash desc), and resolving `commit_summary` by exact hash or unique prefix (`7..=40` chars) in `crates/gittracer-core/src/db/queries.rs`
- [ ] T014 [US2] Implement public Core API functions `file_history` and `commit_summary` (evaluating `is_stale` / `stale_reason` read-only without blocking and validating paths/hashes) in `crates/gittracer-core/src/query.rs`
- [ ] T015 [US2] Register `mod query;` and `mod queries;` (in `db/mod.rs`) and re-export `file_history`, `commit_summary`, `ChangeType`, `FileHistoryEntry`, `FileHistoryResult`, `CommitFileSummary`, and `CommitSummary` in `crates/gittracer-core/src/lib.rs`

### Tests for User Story 2

- [ ] T016 [P] [US2] Add Core API contract & integration tests covering `file_history` (`follow_renames` true/false, old renamed path, deleted path, multiple lineages, `PathNotFound`, `NotIndexed`, `InvalidPath`), `commit_summary` (full hash, short prefix, ambiguous prefix, `CommitNotFound`, `InvalidCommitHash`), and non-blocking `is_stale: true` warning in `crates/gittracer-core/tests/history_queries.rs`

**Checkpoint**: User Stories 1 y 2 verificadas de forma independiente.

---

## Phase 5: User Story 3 — CLI `gittracer history <path>` (Priority: P1)

**Goal**: Exponer `gittracer history <path> [--no-follow]` en español (destacando renames, respetando `NO_COLOR`), `--json`, advertencia `stale` en `stderr` y códigos de salida `0/1/2/10`.

**Independent Test**: Ejecutar el binario CLI contra `with-renames` en salida humana y `--json`, con ruta actual, ruta original, `--no-follow`, ruta inexistente, repo no indexado e índice `stale`, validando `stdout`, `stderr` y exit codes.

### Implementation for User Story 3

- [ ] T017 [P] [US3] Add `Commands::History { path: String, no_follow: bool }` subcommand in `crates/gittracer-cli/src/cli.rs`
- [ ] T018 [P] [US3] Map `PathNotFound` and `CommitNotFound` to `EXIT_NOT_FOUND_OR_UNINDEXED (2)` and `InvalidCommitHash` to `EXIT_USAGE_OR_VALIDATION (1)` in `crates/gittracer-cli/src/exit_codes.rs`
- [ ] T019 [P] [US3] Implement `write_history_success` (Spanish human output highlighting `rename: old -> new`, respecting `NO_COLOR`, plus JSON mode) and `write_stale_warning` (`stderr`) in `crates/gittracer-cli/src/output.rs`
- [ ] T020 [US3] Wire `Commands::History` dispatch in `run_history` calling `gittracer_core::file_history` (emitting `stale` warning to `stderr` with exit code `0` when `is_stale == true`) and update missing-subcommand help message in `crates/gittracer-cli/src/main.rs`

### Tests for User Story 3

- [ ] T021 [P] [US3] Add CLI integration tests verifying `gittracer history` human output (highlighting renames, `NO_COLOR`), `--json` schema, `--no-follow`, `stale` warning on `stderr` with exit `0`, `NotIndexed`/`PathNotFound` exit `2` with empty `stdout`, and `InvalidPath` exit `1` in `crates/gittracer-cli/tests/history_cli.rs`

**Checkpoint**: User Stories 1, 2 y 3 verificadas de forma independiente.

---

## Phase 6: User Story 4 — Migración `v2 → v3` y Verificación de Regresión (Priority: P2)

**Goal**: Garantizar la migración *forward-only* `v2 → v3` desde una base SQLite real de `SPEC-002` sin pérdida de datos y sin regresiones en `simple-linear` ni `merge-commit`.

**Independent Test**: Crear una base SQLite `v2` con datos reales usando `apply_migrations_up_to(..., 2)`, abrirla con `open_read_write_and_migrate`, y verificar `schema_version == 3`, `file_path_history` poblado y conservación del 100% de commits y archivos.

### Tests for User Story 4

- [ ] T022 [P] [US4] Add migration upgrade test `v2 → v3` (preserving commits/files, populating `file_path_history`, verifying `files.is_deleted == 0`, verifying `change_type = 'rename'` accepted after upgrade, and checking `PRAGMA foreign_key_check`) in `crates/gittracer-core/tests/migration_v3.rs`

---

## Phase 7: Polish & Quality Gates

**Purpose**: Verificación completa, higiene de repositorio, smoke test y actualización de documentación.

- [ ] T023 [P] Verify `gittracer history` and `gittracer index` leave `.git` and working tree completely untouched (asserting `0` modified/untracked files) and check `README.md` documents `SPEC-003` (`gittracer history` and `with-renames` fixture)
- [ ] T024 Run full quality gates: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build --release`
- [ ] T025 Run end-to-end smoke test commands from `specs/003-file-lineage-rename-tracking/quickstart.md` against `fixtures/repos/with-renames` and mark `SPEC-003` completed in `specs/003-file-lineage-rename-tracking/spec.md`

---

## Dependencies & Execution Order

- **Phase 1 (Setup)**: T001 → T002 (`T003` paralelo).
- **Phase 2 (Foundational)**: T004–T007 en paralelo → T008 (`migrations.rs`). Bloquea Fases 3–6.
- **Phase 3 (US1)**: T009 y T010 pueden avanzar en paralelo tras Phase 2 → T011 → T012.
- **Phase 4 (US2)**: T013 → T014 → T015 → T016. Puede iniciarse tras Phase 2; se valida end-to-end junto con US1.
- **Phase 5 (US3)**: T017–T019 en paralelo → T020 → T021. Depende de US2 (`file_history` y errores tipados).
- **Phase 6 (US4)**: T022 (tras T008).
- **Phase 7 (Polish)**: T023–T025 al completar Fases 1–6.

## MVP Scope

- **MVP mínimo verificable**: Phase 1 + Phase 2 + Phase 3 (`US1`) demuestran detección de renames y `file_id` estable con `git2` y SQLite reales.
- **Cierre completo de `SPEC-003`**: Fases 1 a 7 (`US1`–`US4` + quality gates en verde).
