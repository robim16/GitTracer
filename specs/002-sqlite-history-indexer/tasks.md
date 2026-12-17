---

description: "Task list for SPEC-002 — Indexador de Historial en SQLite (Etapa 1 — Indexación básica, parte 1)"
---

# Tasks: SPEC-002 — Indexador de Historial en SQLite

**Input**: Design documents from `specs/002-sqlite-history-indexer/`  
**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md), [data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md), [contracts/cli-contract.md](./contracts/cli-contract.md), [contracts/fixture-merge-commit.md](./contracts/fixture-merge-commit.md), [quickstart.md](./quickstart.md)

**Tests**: Explícitamente requeridos por [spec.md](./spec.md) (`FR-003`, `FR-012`, `US1`–`US4`, `SC-001`–`SC-008`) y [constitution.md](../../.specify/memory/constitution.md) (Principio VII: unit tests, integración real en disco temporal con `git2` + SQLite sin mockear `libgit2`, prueba obligatoria de migración `v1 -> v2`, pruebas de corrupción/versión futura, contratos API y pruebas de proceso CLI).

**Organization**: Las tareas están agrupadas por fase de infraestructura y por Historia de Usuario (`US1`–`US4`) para permitir implementación y verificación independiente de cada incremento.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Puede ejecutarse en paralelo (archivos distintos, sin dependencias sobre tareas incompletas)
- **[Story]**: Historia de usuario asociada (`US1`, `US2`, `US3`, `US4`) — presente únicamente en fases de historias de usuario
- Todas las tareas incluyen rutas exactas de archivo y citan `data-model.md` para campos con restricciones.

## Path Conventions

- Workspace Cargo multi-crate en raíz (`Cargo.toml`), crates en `crates/gittracer-core/` y `crates/gittracer-cli/`
- Fixtures deterministas en `fixtures/repos/`
- Scripts de CI local en `scripts/` y workflow en `.github/workflows/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Configurar dependencia SQLite embebida en el workspace Cargo y preparar el generador determinista del fixture `merge-commit`.

- [ ] T001 Add `rusqlite = { version = "0.32", features = ["bundled"] }` to `[workspace.dependencies]` in `Cargo.toml` and enable it in `crates/gittracer-core/Cargo.toml` per `research.md`
- [ ] T002 [P] Create deterministic fixture generator `fixtures/repos/generate_merge_commit.py`, expected SHA-1/UTC manifest `fixtures/repos/merge-commit.manifest.json`, and update `fixtures/repos/README.md` per `contracts/fixture-merge-commit.md`
- [ ] T003 Verify offline Cargo lock/build resolution (`cargo check --workspace`) and `python fixtures/repos/generate_merge_commit.py --verify` after updating `Cargo.lock`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Establecer los contratos base ampliados (`CORE_API_VERSION`, `CoreError`, entidades de dominio, `data_dir`, motor SQLite con migraciones *forward-only* `v1 -> v2` sin `VACUUM`/`ANALYZE`, recorrido `git2` y mapeo CLI de errores) que bloquean todas las historias de usuario.

**⚠️ CRITICAL**: Ninguna historia de usuario (`US1`–`US4`) debe comenzar antes de completar esta fase.

- [ ] T004 Update `CORE_API_VERSION` to `"0.2.0"` in `crates/gittracer-core/src/version.rs` per `contracts/core-api.md`
- [ ] T005 [P] Extend `CoreError` (`NotIndexed`, `StaleIndexRequiresFull`, `IndexJobInProgress`, `IndexJobNotFound`, `IndexCorrupted`, `UnsupportedSchemaVersion`) and `ErrorEnvelope` mappings with Spanish user messages in `crates/gittracer-core/src/error.rs` per `contracts/core-api.md`
- [ ] T006 [P] Extend domain models (`IndexState.NotIndexed`, `IndexState.Indexed`, `IndexState.Behind`, `IndexState.Stale`, `IndexState.Indexing`; `IndexMode.Full`, `IndexMode.Incremental`; `IndexJobStatus.Running`, `IndexJobStatus.Completed`, `IndexJobStatus.Failed`, `IndexJobStatus.Cancelled`; `StaleReason.LastCommitMissing`, `StaleReason.HistoryDivergedOrRewritten`, `StaleReason.UnbornHeadMismatch`; `IndexJobInfo.job_id`, `IndexJobInfo.repo_id`, `IndexJobInfo.mode`, `IndexJobInfo.status`, `IndexJobInfo.processed_commits`, `IndexJobInfo.total_commits`, `IndexJobInfo.progress`, `IndexJobInfo.error`, `IndexJobInfo.started_at_utc`, `IndexJobInfo.finished_at_utc`; `IndexJobHandle.api_version`, `IndexJobHandle.repo_id`, `IndexJobHandle.job`; `IndexStatus.api_version`, `IndexStatus.repo_id`, `IndexStatus.canonical_root`, `IndexStatus.data_dir`, `IndexStatus.db_path`, `IndexStatus.db_exists`, `IndexStatus.schema_version`, `IndexStatus.index_state`, `IndexStatus.last_indexed_commit`, `IndexStatus.head_commit`, `IndexStatus.indexed_commits_count`, `IndexStatus.indexed_files_count`, `IndexStatus.is_stale`, `IndexStatus.stale_reason`, `IndexStatus.active_job`, `IndexStatus.last_job`, `IndexStatus.checked_at_utc`; `RemoveRepoIndexResult.api_version`, `RemoveRepoIndexResult.repo_id`, `RemoveRepoIndexResult.data_dir`, `RemoveRepoIndexResult.removed`, `RemoveRepoIndexResult.removed_at_utc` per `data-model.md`) in `crates/gittracer-core/src/model.rs`
- [ ] T007 [P] Add `resolve_index_db_path(repo_id)`, deterministic `file_id` helper (`f-<sha256_16>`), and safe isolated `remove_repo_data_dir(repo_id)` in `crates/gittracer-core/src/data_dir.rs` and `crates/gittracer-core/src/normalize.rs`
- [ ] T008 Implement forward-only SQLite migration engine (`CURRENT_SCHEMA_VERSION = 2`, `schema_migrations.version`, `schema_migrations.name`, `schema_migrations.applied_at`; migration `v1` creating `repositories.id`, `repositories.root_path`, `repositories.created_at`, `repositories.last_indexed_commit`, `repositories.index_version`, `commits.repo_id`, `commits.hash`, `commits.author_name`, `commits.author_email`, `commits.authored_at`, `commits.message_subject`, `commits.message_body`, `commits.parent_hashes_json`, `commits.is_merge`, `files.file_id`, `files.repo_id`, `files.current_path`, `files.first_seen_commit`, `files.last_seen_commit`, `commit_files.commit_hash`, `commit_files.file_id`, `commit_files.path_at_commit`, `commit_files.change_type`, `commit_files.diff_summary`; migration `v2` creating `index_jobs.job_id`, `index_jobs.repo_id`, `index_jobs.mode`, `index_jobs.status`, `index_jobs.processed_commits`, `index_jobs.total_commits`, `index_jobs.progress`, `index_jobs.error`, `index_jobs.started_at`, `index_jobs.finished_at` and indexes per `data-model.md`) in `crates/gittracer-core/src/db/migrations.rs`
- [ ] T009 Implement SQLite connection management (`open_read_only_if_exists`, `open_read_write_and_migrate` without `VACUUM` or `ANALYZE`, `PRAGMA quick_check(1)` + schema version validation mapping `IndexCorrupted` / `UnsupportedSchemaVersion`) and idempotent upsert/job queries in `crates/gittracer-core/src/db/mod.rs`
- [ ] T010 [P] Implement `git2` DAG walker (`Revwalk` `TOPOLOGICAL | TIME | REVERSE`), `unborn HEAD` detection, ancestry classification (`Indexed` / `Behind` / `Stale` via `find_commit` + `graph_descendant_of`), and root/single-parent/multi-parent (`parents[0]`) `diff_tree_to_tree` extraction without rename similarity or `git` shell-out in `crates/gittracer-core/src/indexer/walker.rs`
- [ ] T011 Expose public Core operations (`reindex`, `index_status`, `get_index_job`, `wait_for_index_job`, `remove_repo_index`) and `db`/`indexer` modules in `crates/gittracer-core/src/lib.rs` and `crates/gittracer-core/src/indexer/mod.rs`
- [ ] T012 [P] Update CLI exit code mappings (`StaleIndexRequiresFull`/`IndexJobInProgress` -> `1`, `NotIndexed`/`IndexJobNotFound` -> `2`, `IndexCorrupted`/`UnsupportedSchemaVersion` -> `10`) and add `Commands::Index { full, no_wait }` plus hidden internal worker subcommand in `crates/gittracer-cli/src/exit_codes.rs` and `crates/gittracer-cli/src/cli.rs`
- [ ] T013 [P] Add deterministic `merge-commit` builder and `v1`/corrupted/future-schema SQLite test helpers in `crates/gittracer-core/tests/support/mod.rs`

**Checkpoint**: Base de contratos Core/CLI, motor SQLite con migraciones `v1 -> v2`, walk `git2` y soporte de tests listos; las historias de usuario pueden comenzar.

---

## Phase 3: User Story 1 - Indexar el historial completo e incremental de un repositorio en SQLite local-first (Priority: P1) 🎯 MVP

**Goal**: Ejecutar indexación completa inicial e incremental desde `last_indexed_commit` en `<app_data_dir>/repos/<repo_id>/index.db` usando exclusivamente `git2` y upserts idempotentes por `commit_hash` y `(commit_hash, path_at_commit)`, incluyendo repositorios `unborn HEAD` y commits `merge` multipadre.

**Independent Test**: Ejecutar `reindex` y `gittracer index` sobre `simple-linear` y un repositorio con merge multipadre en disco temporal aislado con `GITTRACER_DATA_DIR`; agregar un commit nuevo y re-ejecutar incremental verificando `1` commit procesado, `0` duplicados al repetir, manejo de `unborn HEAD` (`0` commits) y `0` archivos creados en `.git`.

### Tests for User Story 1

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementación**

- [ ] T014 [P] [US1] Write Core contract tests for `CORE_API_VERSION = "0.2.0"`, `IndexMode`, `IndexState`, and `ErrorEnvelope` serialization of new error variants in `crates/gittracer-core/tests/contract_core_api.rs`
- [ ] T015 [P] [US1] Write Core integration tests for full indexing on `simple-linear` and multi-parent `merge-commit`, incremental indexing after adding a new commit, repeated-run upsert idempotency (`0` duplicate rows), `unborn HEAD` (`0` commits -> subsequent initial commit), and zero `.git` writes in `crates/gittracer-core/tests/integration_indexer.rs`
- [ ] T016 [P] [US1] Write CLI integration tests for `gittracer index` (initial auto-full, incremental update, `--full` rebuild, `--json`, Spanish output, `NO_COLOR`, and exit code `0`) in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 1

- [ ] T017 [US1] Implement transactional full and incremental commit/file/commit_file persistence (`repositories.last_indexed_commit`, `commits.*`, `files.*`, `commit_files.*` upserts preserving `repositories.created_at` and updating `repositories.last_indexed_commit` only on completion per `data-model.md`) in `crates/gittracer-core/src/db/mod.rs`
- [ ] T018 [US1] Implement `reindex(path, mode)` orchestration for `IndexMode::Full` (including `unborn HEAD` and multi-parent merges) and `IndexMode::Incremental` (rejecting `NotIndexed` when `index.db` is missing) in `crates/gittracer-core/src/indexer/mod.rs`
- [ ] T019 [US1] Implement `gittracer index [--full]` synchronous dispatch (resolving `not_indexed` -> `Full`, `indexed`/`behind` -> `Incremental`, waiting via `wait_for_index_job`) and Spanish human + `--json` output rendering in `crates/gittracer-cli/src/main.rs` and `crates/gittracer-cli/src/output.rs`

**Checkpoint**: User Story 1 es completamente funcional y testeable de forma independiente como MVP de indexación SQLite full e incremental.

---

## Phase 4: User Story 2 - Consultar estado del índice, progreso no bloqueante y detección de `stale` (Priority: P1)

**Goal**: Exponer ejecución en segundo plano no bloqueante en `reindex` (`< 50 ms`) con progreso observable en `index_jobs`, consulta de solo lectura en `index_status` y `repo_status` (sin `VACUUM`/`ANALYZE`), detección de `behind` y `stale` ante reescritura de historial o `gc`, bloqueo de incremental sobre `stale` (`StaleIndexRequiresFull`), y soporte CLI `--no-wait` + `gittracer status` actualizado.

**Independent Test**: Disparar `reindex` y verificar retorno inmediato `< 50 ms` de `JobId` en estado `running` hasta `completed`; probar rechazo `IndexJobInProgress` ante segundo `reindex` concurrente; probar `gittracer index --no-wait`; provocar `amend`/`reset`/`gc` externo verificando `index_state == "stale"` en `index_status` y `gittracer status --json`, fallo `StaleIndexRequiresFull` sin `--full`, y recuperación limpia con `--full`.

### Tests for User Story 2

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementación**

- [ ] T020 [P] [US2] Write Core integration tests for non-blocking `reindex` (`< 50 ms` return of `JobId`), `index_jobs` progress observation via `get_index_job` / `index_status`, concurrent `IndexJobInProgress` rejection, read-only `index_status` without creating files, and `stale` detection (`amend`, `reset --hard`, missing pruned commit, unborn mismatch) requiring `--full` in `crates/gittracer-core/tests/integration_indexer.rs`
- [ ] T021 [P] [US2] Write CLI integration tests for updated `gittracer status` (`indexed`, `behind`, `stale`, `--verbose`, `--json`), `gittracer index --no-wait`, and `StaleIndexRequiresFull` exit code `1` on `stderr` in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 2

- [ ] T022 [US2] Implement in-process `JobCoordinator` (`OnceLock<Mutex<HashMap<String, ...>>>`), orphaned `running` job recovery on writer startup, background `std::thread` execution updating `index_jobs.processed_commits`, `index_jobs.total_commits`, `index_jobs.progress`, `index_jobs.status`, and `index_jobs.finished_at` per `data-model.md`, `get_index_job`, and `wait_for_index_job` in `crates/gittracer-core/src/indexer/mod.rs`
- [ ] T023 [US2] Implement strictly read-only `index_status(path)` (validating `StaleReason` via `git2` without creating files or running `VACUUM`/`ANALYZE`) in `crates/gittracer-core/src/indexer/mod.rs` and wire real `IndexState` into `repo_status(path)` in `crates/gittracer-core/src/repo.rs`
- [ ] T024 [US2] Enforce `StaleIndexRequiresFull` when `IndexMode::Incremental` is requested on a `Stale` index in `crates/gittracer-core/src/indexer/mod.rs` and CLI auto-mode resolution in `crates/gittracer-cli/src/main.rs`
- [ ] T025 [US2] Implement CLI `--no-wait` detached child worker spawn (`std::env::current_exe()` invoking hidden worker subcommand, zero `git` shell-out) and update `gittracer status` Spanish + `--json` output with real `index_state` and `stale` diagnostics in `crates/gittracer-cli/src/main.rs` and `crates/gittracer-cli/src/output.rs`

**Checkpoint**: User Stories 1 y 2 funcionan en conjunto con indexación no bloqueante en segundo plano, estado honesto en `status` y protección ante historial `stale`.

---

## Phase 5: User Story 3 - Garantizar migraciones versionadas forward-only, tolerancia a fallos y limpieza al remover repositorio (Priority: P2)

**Goal**: Asegurar evolución *forward-only* verificada (`v1 -> v2`), detección segura de bases corruptas (`IndexCorrupted`) o versiones futuras (`UnsupportedSchemaVersion`) sin sobrescritura accidental, atomicidad ante fallos a mitad de indexación sin avanzar `last_indexed_commit`, y limpieza completa de datos locales vía `remove_repo_index`.

**Independent Test**: Abrir una DB `v1` real con datos previos y validar upgrade limpio a `v2` conservando filas; validar `IndexCorrupted` y `UnsupportedSchemaVersion` preservando archivos intactos en disco (y recuperación explícita solo con `--full`); simular fallo en mid-job comprobando `last_indexed_commit` intacto; ejecutar `remove_repo_index` comprobando eliminación total de `<app_data_dir>/repos/<repo_id>/` con `.git` intacto.

### Tests for User Story 3

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementación**

- [ ] T026 [P] [US3] Write migration & DB safety integration tests (opening real `v1` DB and upgrading forward-only to `v2` preserving `repositories`/`commits`/`files`/`commit_files`, rejecting corrupted SQLite with `IndexCorrupted` without overwriting, rejecting `user_version = 999` with `UnsupportedSchemaVersion` without modifying file, and verifying zero `VACUUM`/`ANALYZE` execution) in `crates/gittracer-core/tests/integration_migrations.rs`
- [ ] T027 [P] [US3] Write failure-atomicity and cleanup integration tests (mid-job failure leaving `last_indexed_commit` unchanged and job marked `failed`, `remove_repo_index` removing `<data_dir>` completely and idempotently while leaving `.git` untouched, and rejecting `remove_repo_index` during active job with `IndexJobInProgress`) in `crates/gittracer-core/tests/integration_indexer.rs`

### Implementation for User Story 3

- [ ] T028 [US3] Harden migration runner (`v1 -> v2` transactional upgrade preserving existing rows), `IndexCorrupted` / `UnsupportedSchemaVersion` guards, and explicit `--full` corruption recovery path in `crates/gittracer-core/src/db/migrations.rs` and `crates/gittracer-core/src/db/mod.rs`
- [ ] T029 [US3] Harden mid-job error/cancellation rollback semantics so `repositories.last_indexed_commit` never advances on failed/cancelled runs and `index_jobs.error` records Spanish diagnostics in `crates/gittracer-core/src/indexer/mod.rs`
- [ ] T030 [US3] Implement idempotent `remove_repo_index(path)` (guarding against active `IndexJobInProgress` and removing `<app_data_dir>/repos/<repo_id>/` cleanly) in `crates/gittracer-core/src/indexer/mod.rs` and `crates/gittracer-core/src/data_dir.rs`

**Checkpoint**: Integridad transaccional, migraciones *forward-only*, manejo seguro de corrupción/versiones futuras y limpieza al desvincular repositorio verificados.

---

## Phase 6: User Story 4 - Validar indexación multipadre con el fixture determinista `merge-commit` y la CLI `gittracer index` (Priority: P2)

**Goal**: Validar de extremo a extremo el determinismo del fixture `fixtures/repos/merge-commit` y la paridad exacta entre el manifiesto del fixture, los registros persistidos en SQLite y la salida de `gittracer index` / `gittracer status`.

**Independent Test**: Regenerar `fixtures/repos/merge-commit` en dos corridas independientes comprobando hashes SHA-1 idénticos y ejecutar tests de integración/CLI verificando los 6 commits, `is_merge = 1`, `parent_hashes_json` de 2 padres y archivos indexados frente a `merge-commit.manifest.json`.

### Tests for User Story 4

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementación**

- [ ] T031 [P] [US4] Write manifest-verified integration test comparing indexed SQLite rows (`commits`, `parent_hashes_json`, `is_merge`, `files`, `commit_files`) against `fixtures/repos/merge-commit.manifest.json` and `fixtures/repos/simple-linear.manifest.json` in `crates/gittracer-core/tests/integration_indexer.rs`
- [ ] T032 [P] [US4] Write CLI end-to-end tests against `merge-commit` verifying `gittracer index --json`, `gittracer status --json`, `gittracer index --full`, and `--verbose` human output in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 4

- [ ] T033 [US4] Add `generate_merge_commit.py --verify` determinism check to `scripts/ci-local.ps1` and `.github/workflows/ci.yml`

**Checkpoint**: Fixture determinista `merge-commit` integrado en pruebas reales Core/CLI y en la compuerta automatizada de CI.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Documentación, higiene final del repositorio, validación completa de `quickstart.md` y cierre de `SPEC-002`.

- [ ] T034 [P] Update `README.md` with `gittracer index [--full] [--no-wait]`, updated `gittracer status` output, `merge-commit` fixture verification command, and SQLite isolation details
- [ ] T035 Run full local CI gate (`.\scripts\ci-local.ps1`) including `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release --workspace`, and `quickstart.md` smoke test
- [ ] T036 Update `SPEC-002` status to `Completed` in `specs/002-sqlite-history-indexer/spec.md` once all acceptance criteria and CI gates pass

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Sin dependencias; inicia de inmediato (`T001`–`T003`).
- **Foundational (Phase 2)**: Depende de Phase 1 (`T001`–`T003`) — **BLOQUEA** todas las historias de usuario (`T004`–`T013`).
- **User Story 1 (Phase 3, P1 🎯 MVP)**: Depende de Phase 2 (`T004`–`T013`).
- **User Story 2 (Phase 4, P1)**: Depende de Phase 2 y extiende `indexer`/`cli` de US1 (`T017`–`T019`).
- **User Story 3 (Phase 5, P2)**: Depende de Phase 2 y US2 (coordinación de `IndexJobInProgress` y flujo de indexación).
- **User Story 4 (Phase 6, P2)**: Depende de `T002` y de US1/US2 implementados.
- **Polish (Phase 7)**: Depende de `US1`–`US4` completadas.

### User Story Dependencies

- **US1 (P1)**: Independiente tras Phase 2 — entrega indexación SQLite full e incremental funcional (`simple-linear` y merges).
- **US2 (P1)**: Construye sobre US1 para añadir ejecución en segundo plano no bloqueante, `index_status` en solo lectura, `stale` y `--no-wait`.
- **US3 (P2)**: Endurece migraciones `v1 -> v2`, corrupción/versión futura, rollback ante fallos y `remove_repo_index`.
- **US4 (P2)**: Valida de punta a punta el fixture determinista `merge-commit` y la compuerta CI.

### Within Each User Story

- Escribir primero los tests marcados y confirmar que fallan antes de implementar.
- DB/modelos antes de orquestación en `indexer/`.
- Core (`gittracer-core`) antes de su exposición en CLI (`gittracer-cli`).
- Verificar `cargo test` y `cargo clippy` antes de cada commit atómico.

---

## Parallel Opportunities

- **Phase 2**: `T005`, `T006`, `T007`, `T010`, `T012`, `T013` operan en archivos distintos y pueden ejecutarse en paralelo tras `T004`.
- **Phase 3 (US1)**: `T014`, `T015`, `T016` (tests) en paralelo antes de `T017` -> `T018` -> `T019`.
- **Phase 4 (US2)**: `T020` y `T021` (tests) en paralelo antes de `T022`–`T025`.
- **Phase 5 (US3)**: `T026` y `T027` (tests) en paralelo antes de `T028`–`T030`.
- **Phase 6 (US4)**: `T031` y `T032` (tests) en paralelo antes de `T033`.

### Parallel Example: User Story 1

```text
# Tests de US1 en paralelo:
T014 [P] [US1] crates/gittracer-core/tests/contract_core_api.rs
T015 [P] [US1] crates/gittracer-core/tests/integration_indexer.rs
T016 [P] [US1] crates/gittracer-cli/tests/cli_contract.rs
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Completar Phase 1 (Setup: `rusqlite` + fixture `merge-commit`).
2. Completar Phase 2 (Foundational: contratos, migraciones `v1 -> v2`, walker `git2`, DB y CLI skeleton).
3. Completar Phase 3 (`US1`): indexación completa e incremental idempotente en SQLite (`gittracer index`).
4. **STOP & VALIDATE**: Ejecutar `cargo test` verificando `US1` de forma independiente.

### Incremental Delivery

1. Setup + Foundational → base lista (commit atómico de cimientos/esquema).
2. `US1` → indexación SQLite full/incremental verificada (commit atómico).
3. `US2` → background non-blocking, `index_status`, `stale` y `--no-wait` (commit atómico).
4. `US3` → migración `v1 -> v2`, errores de corrupción/versión futura, atomicidad en fallos y `remove_repo_index` (commit atómico).
5. `US4` + Polish → fixture `merge-commit` en CI, `README.md`, `.\scripts\ci-local.ps1` y cierre de `SPEC-002` (commits atómicos).

---

## Notes

- Toda regla de `data-model.md` citada (`repositories.*`, `commits.*`, `files.*`, `commit_files.*`, `index_jobs.*`, `IndexState.*`, `IndexMode.*`, `IndexJobStatus.*`, `StaleReason.*`, `IndexJobInfo.*`, `IndexJobHandle.*`, `IndexStatus.*`, `RemoveRepoIndexResult.*`) debe implementarse sin alterar restricciones ni tipos.
- Prohibido ejecutar `git` por shell-out en `gittracer-core` o `gittracer-cli`, y prohibido ejecutar `VACUUM`/`ANALYZE` en apertura de repositorio o consultas de estado.
- Al concluir y verificar cada bloque lógico, ejecutar `git add <rutas-explícitas>` y `git commit` local en formato Conventional Commits con `[SPEC-002]` (sin `git push`).
