---

description: "Task list for SPEC-001 — Monorepo, Core API Base y CLI Inicial (Etapa 0 — Cimientos)"
---

# Tasks: SPEC-001 — Cimientos del Monorepo, Core API Base y CLI Inicial

**Input**: Design documents from `specs/001-monorepo-core-cli-foundation/`  
**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md), [data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md), [contracts/cli-contract.md](./contracts/cli-contract.md), [contracts/fixture-simple-linear.md](./contracts/fixture-simple-linear.md), [quickstart.md](./quickstart.md)

**Tests**: Explicitamente requeridos por [spec.md](./spec.md) (FR-011, FR-012, US1–US4) y [constitution.md](../../.specify/memory/constitution.md) (Principio VII: unit tests, integracion real con `git2` en disco temporal sin mockear `libgit2`, tests de contrato API/JSON y tests de proceso CLI sobre `simple-linear`).

**Organization**: Las tareas estan agrupadas por fase de infraestructura y por Historia de Usuario (`US1`–`US4`) para permitir implementacion y verificacion independiente de cada incremento.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Puede ejecutarse en paralelo (archivos distintos, sin dependencias sobre tareas incompletas)
- **[Story]**: Historia de usuario asociada (`US1`, `US2`, `US3`, `US4`) — presente unicamente en fases de historias de usuario
- Todas las tareas incluyen rutas exactas de archivo

## Path Conventions

- Workspace Cargo multi-crate en raiz (`Cargo.toml`), crates en `crates/gittracer-core/` y `crates/gittracer-cli/`
- Fixtures deterministas en `fixtures/repos/`
- Scripts de CI local en `scripts/` y workflow en `.github/workflows/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Inicializar el workspace Cargo multi-crate, configuracion de formato/gitignore y generador determinista del fixture `simple-linear`.

- [ ] T001 Create root Cargo workspace manifest in `Cargo.toml` (`members = ["crates/gittracer-core", "crates/gittracer-cli"]`, `resolver = "2"`) and formatting rules in `rustfmt.toml`
- [ ] T002 [P] Create `crates/gittracer-core/Cargo.toml` with `git2` (`0.21`, `default-features = false`, `features = ["vendored-libgit2"]`), `serde`, `serde_json`, `thiserror`, `sha2`, `dirs` and `tempfile` dev-dependency per `research.md`
- [ ] T003 [P] Create `crates/gittracer-cli/Cargo.toml` depending strictly on `gittracer-core` (unidirectional dependency rule), `clap` (`4`, `derive`), `serde_json`, and `tempfile` dev-dependency
- [ ] T004 [P] Update `.gitignore` to ignore materialized `fixtures/repos/simple-linear/` while keeping scripts and manifests tracked
- [ ] T005 [P] Create deterministic fixture generator script `fixtures/repos/generate_simple_linear.py`, expected SHA-1/UTC manifest `fixtures/repos/simple-linear.manifest.json`, and `fixtures/repos/README.md` per `contracts/fixture-simple-linear.md`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Construir los cimientos compartidos del Core y el esqueleto CLI que bloquean todas las historias de usuario (`CORE_API_VERSION`, `FeatureFlags`, `CoreError`, normalizacion, tiempo UTC, entidades de dominio, resolucion `app_data_dir`, arnes de tests reales y parser CLI).

**⚠️ CRITICAL**: Ninguna historia de usuario (`US1`–`US4`) debe comenzar antes de completar esta fase.

- [ ] T006 Implement `CORE_API_VERSION` (`"0.1.0"`) and `FeatureFlags` (`FeatureFlags.multimedia`, `FeatureFlags.ci_diagnostics`, `FeatureFlags.operator_mode` all defaulted to `false` per `data-model.md`) in `crates/gittracer-core/src/version.rs`
- [ ] T007 [P] Implement `CoreError` (`InvalidPath`, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied`, `IoError`, `GitError`) and `ErrorEnvelope` (`ErrorEnvelope.api_version`, `ErrorEnvelope.error` with English `code`, Spanish `message`, optional `details` per `data-model.md`) in `crates/gittracer-core/src/error.rs`
- [ ] T008 [P] Implement host path canonicalization (stripping Windows `\\?\` verbatim prefixes), POSIX `/` repo-relative path normalization (rejecting `./` and `..`), and deterministic `repo_id` `<slug>-<sha256_12>` derivation in `crates/gittracer-core/src/normalize.rs`
- [ ] T009 [P] Implement pure `std` UTC ISO-8601 formatter (`YYYY-MM-DDTHH:MM:SSZ`, supporting negative `git2::Time` epochs without `panic!`) in `crates/gittracer-core/src/time_utc.rs`
- [ ] T010 Implement Core domain entities (`RepoHandle` fields `api_version`, `repo_id`, `name`, `canonical_root`, `git_dir`, `is_worktree`, `data_dir`, `opened_at_utc`, `feature_flags`; `RepoStatus` fields `api_version`, `repo_id`, `name`, `canonical_root`, `git_dir`, `is_worktree`, `data_dir`, `workspace_initialized`, `index_state`, `head_branch`, `is_unborn`, `is_detached`, `head_commit`, `worktree`, `feature_flags`, `checked_at_utc`; `HeadCommit` fields `hash`, `short_hash`, `commit_time_utc`; `WorktreeSummary` fields `is_clean`, `staged`, `modified`, `untracked`, `entries`; `WorktreeEntry` fields `path`, `status`; and `LocalRepoWorkspace` fields `schema_version`, `core_api_version`, `repo_id`, `name`, `canonical_root`, `git_dir`, `is_worktree`, `created_at_utc`, `last_opened_at_utc` per `data-model.md`) in `crates/gittracer-core/src/model.rs`
- [ ] T011 Implement `app_data_dir` resolver (`GITTRACER_DATA_DIR` priority over OS local data dir + `gittracer`) and workspace path calculation (`<app_data_dir>/repos/<repo_id>`) in `crates/gittracer-core/src/data_dir.rs`
- [ ] T012 Create public library facade exporting `CORE_API_VERSION`, `FeatureFlags`, `CoreError`, `ErrorEnvelope`, domain models, and stub entrypoints in `crates/gittracer-core/src/lib.rs`
- [ ] T013 [P] Create real-disk `git2` deterministic fixture builder mirroring `simple-linear`, plus helpers for nested subdirs, symlinks, worktrees, unborn HEAD, dirty worktrees, and bare repos in `crates/gittracer-core/tests/support/mod.rs`
- [ ] T014 [P] Define `clap` v4 derive CLI structure (`open [path]`, `status`, global `--repo`, `--json`, `--verbose`) in `crates/gittracer-cli/src/cli.rs` and stable exit code mapper (`0`, `1`, `2`, `10`, reserving `3`) in `crates/gittracer-cli/src/exit_codes.rs`

**Checkpoint**: Base del workspace, contratos tipados, normalizacion, tiempo UTC, resolucion de directorio de datos y esqueleto CLI listos; las historias de usuario pueden comenzar.

---

## Phase 3: User Story 1 - Abrir y registrar un repositorio Git local con aislamiento local-first (Priority: P1) 🎯 MVP

**Goal**: Descubrir y abrir repositorios Git locales via `libgit2` (sin shell-out a `git`) desde raiz, subdirectorios anidados, symlinks o linked worktrees, creando o actualizando atomicamente `<data_dir>/repo-meta.json` fuera de `.git` mediante `open_repo` y `gittracer open [path]`.

**Independent Test**: Ejecutar `gittracer open fixtures/repos/simple-linear` (y tests de `open_repo`) con `GITTRACER_DATA_DIR` aislado; verificar exit code `0`, `RepoHandle` con `CORE_API_VERSION`, creacion atomica de `repo-meta.json` con `repo_id` identico para raiz/subdirectorio/symlink, re-apertura idempotente conservando `created_at_utc`, y cero cambios dentro de `.git` o working tree.

### Tests for User Story 1

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementacion**

- [ ] T015 [P] [US1] Write unit tests for `normalize.rs` (`\\?\` strip, slug fallback, deterministic `repo_id`), `time_utc.rs` (epoch `0`, negative epoch, ISO-8601 `Z`), and `FeatureFlags` defaults (`false`) in `crates/gittracer-core/src/normalize.rs`, `crates/gittracer-core/src/time_utc.rs`, and `crates/gittracer-core/tests/contract_core_api.rs`
- [ ] T016 [P] [US1] Write `open_repo` integration tests (real `git2` on `simple-linear`, nested subdir discovery, symlink canonical equivalence, linked `worktree` isolation with `is_worktree: true`, idempotent reopen preserving `created_at_utc`, and untouched `.git`/worktree) in `crates/gittracer-core/tests/integration_repo.rs`
- [ ] T017 [P] [US1] Write CLI integration tests for `gittracer open [path]` (default `.`, explicit path, `--repo`, `--json`, Spanish human output, `GITTRACER_DATA_DIR` isolation, and zero `.git` writes) in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 1

- [ ] T018 [US1] Implement atomic `LocalRepoWorkspace` persistence (`repo-meta.json` read/write via temp file + atomic rename, preserving `LocalRepoWorkspace.created_at_utc` and updating `LocalRepoWorkspace.last_opened_at_utc`, `LocalRepoWorkspace.schema_version`, `LocalRepoWorkspace.core_api_version` per `data-model.md`) in `crates/gittracer-core/src/data_dir.rs`
- [ ] T019 [US1] Implement `open_repo(path)` via `git2::Repository::discover` (pre-validating directory path, rejecting `bare` repos before touching disk, resolving `RepoHandle.name`, `RepoHandle.canonical_root`, `RepoHandle.git_dir`, `RepoHandle.is_worktree`, `RepoHandle.repo_id`, `RepoHandle.data_dir`, `RepoHandle.opened_at_utc`, `RepoHandle.api_version`, and `RepoHandle.feature_flags` per `data-model.md`) in `crates/gittracer-core/src/repo.rs` and expose in `crates/gittracer-core/src/lib.rs`
- [ ] T020 [US1] Implement `gittracer open [path]` command dispatch and Spanish human + `--json` renderers (`RepoHandle` JSON schema per `contracts/cli-contract.md`) in `crates/gittracer-cli/src/main.rs` and `crates/gittracer-cli/src/output.rs`

**Checkpoint**: `open_repo` y `gittracer open [path]` son completamente funcionales, idempotentes y testeables de forma independiente sobre `simple-linear` (MVP Etapa 0 de apertura listo).

---

## Phase 4: User Story 2 - Consultar estado básico del repositorio en formato humano y JSON determinista (Priority: P1)

**Goal**: Exponer consulta de solo lectura del estado presente del repositorio (`repo_status` y `gittracer status`) reportando rama/commit `HEAD` en UTC, resumen del working tree con rutas normalizadas `/` ordenadas lexicograficamente, soporte de `unborn HEAD`/detached HEAD, estado `"not_indexed"` y deteccion sin efectos colaterales de `workspace_initialized`.

**Independent Test**: Ejecutar `gittracer status` y `gittracer status --json` sobre `simple-linear` antes y despues de `gittracer open`, sobre un repo `git init` con 0 commits (`unborn HEAD`) y sobre un working tree sucio con subcarpetas; verificar `workspace_initialized` (`false` sin crear carpetas antes de `open`, `true` tras `open`), rutas POSIX `/` ordenadas, timestamps UTC y exit code `0`.

### Tests for User Story 2

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementacion**

- [ ] T021 [P] [US2] Write `repo_status` integration tests (read-only before `open` verifying no `data_dir` creation, `workspace_initialized: true` after `open`, `unborn HEAD` with `is_unborn: true` and `head_commit: null`, detached `HEAD`, dirty worktree with POSIX `/` lexicographically sorted `entries`, and submodule exclusion) in `crates/gittracer-core/tests/integration_repo.rs`
- [ ] T022 [P] [US2] Write CLI integration tests for `gittracer status` (default `.` and `--repo`, Spanish human output, `--json` schema validation against `contracts/cli-contract.md`, `index_state == "not_indexed"`, `checked_at_utc` UTC format, and clean `stderr`) in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 2

- [ ] T023 [US2] Implement read-only workspace check (`read_workspace_initialized` validating `<data_dir>/repo-meta.json` without creating directories) in `crates/gittracer-core/src/data_dir.rs`
- [ ] T024 [US2] Implement `repo_status(path)` via `git2` (`UnbornBranch` and detached `HEAD` handling, `StatusOptions` with `exclude_submodules(true)`, populating `RepoStatus.workspace_initialized`, `RepoStatus.index_state`, `RepoStatus.head_branch`, `RepoStatus.is_unborn`, `RepoStatus.is_detached`, `RepoStatus.head_commit`, `HeadCommit.hash`, `HeadCommit.short_hash`, `HeadCommit.commit_time_utc`, `RepoStatus.worktree`, `WorktreeSummary.is_clean`, `WorktreeSummary.staged`, `WorktreeSummary.modified`, `WorktreeSummary.untracked`, `WorktreeSummary.entries`, `WorktreeEntry.path`, `WorktreeEntry.status`, and `RepoStatus.checked_at_utc` per `data-model.md`) in `crates/gittracer-core/src/repo.rs` and export in `crates/gittracer-core/src/lib.rs`
- [ ] T025 [US2] Implement `gittracer status` command execution and Spanish human + deterministic `--json` rendering in `crates/gittracer-cli/src/main.rs` and `crates/gittracer-cli/src/output.rs`

**Checkpoint**: `US1` y `US2` operan de extremo a extremo en lectura y apertura sin shell-out a `git` y con contratos JSON deterministas.

---

## Phase 5: User Story 3 - Recibir diagnóstico técnico, errores tipados sin panic y control de salida en terminal (Priority: P2)

**Goal**: Garantizar manejo robusto de fallos sin `panic` en fronteras Core/IPC, normalizacion de errores CLI al exit code `1`, separacion estricta `stdout`/`stderr`, envoltura JSON de errores en `stderr` bajo `--json`, soporte `NO_COLOR`, y diagnostico completo con `--verbose`.

**Independent Test**: Invocar la CLI contra rutas vacias/inexistentes/de archivo/symlinks rotos (`1`), flags invalidos o conflicto `[path]`/`--repo` (`1`), directorios sin Git (`2`), repositorios `bare` (`2`), escenarios de permisos/corrupcion (`.git` dañado / `GITTRACER_DATA_DIR` bloqueado -> `10`), `NO_COLOR=1` (0 secuencias ANSI) y `--verbose` (tanto humano como combinado con `--json`); comprobar exit codes exactos y `stdout` vacio (0 bytes) en todo error.

### Tests for User Story 3

> **NOTE: Escribir primero estos tests y verificar que FALLAN antes de la implementacion**

- [ ] T026 [P] [US3] Write Core API contract and error tests (`InvalidPath`, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied` cleanup without orphan dirs, corrupted `.git` returning `GitError` without `panic!`, and `ErrorEnvelope` JSON structure) in `crates/gittracer-core/tests/contract_core_api.rs` and `crates/gittracer-core/tests/integration_repo.rs`
- [ ] T027 [P] [US3] Write CLI contract tests for error exit codes `1`/`2`/`10` (invalid `clap` flags -> `1`, `[path]` vs `--repo` conflict -> `1`, missing path/file -> `1`, non-repo -> `2`, `bare` -> `2`, corrupted `.git`/unwritable `GITTRACER_DATA_DIR` -> `10`), empty `stdout` on errors, JSON `ErrorEnvelope` on `stderr` with `--json`, `NO_COLOR=1` ANSI suppression, and `--verbose` human vs `--json --verbose` output in `crates/gittracer-cli/tests/cli_contract.rs`

### Implementation for User Story 3

- [ ] T028 [US3] Harden `data_dir.rs` and `repo.rs` rollback cleanup on `PermissionDenied` / `IoError` and ensure exhaustive `git2::Error` -> `CoreError` mapping without `unwrap()`/`expect()` panics across public boundaries in `crates/gittracer-core/src/data_dir.rs` and `crates/gittracer-core/src/repo.rs`
- [ ] T029 [US3] Implement `Cli::try_parse()` custom error handling normalizing `clap` usage errors and `[path]`/`--repo` conflicts to exit code `1` (`CliUsageError` JSON on `stderr` when `--json` is present) in `crates/gittracer-cli/src/main.rs` and `crates/gittracer-cli/src/exit_codes.rs`
- [ ] T030 [US3] Implement `IsTerminal` + `NO_COLOR` gating, strict `stdout`/`stderr` separation, JSON `ErrorEnvelope` writer on `stderr`, and `--verbose` technical diagnostic section (`canonical_root`, `git_dir`, `data_dir`, `CORE_API_VERSION`, `feature_flags`, sorted `WorktreeEntry` paths) in `crates/gittracer-cli/src/output.rs`

**Checkpoint**: Todos los errores esperados, canales de terminal, `NO_COLOR` y `--verbose` cumplen `contracts/cli-contract.md` y `spec.md` sin `panic`.

---

## Phase 6: User Story 4 - Validar determinismo con el fixture `simple-linear` y compuerta de CI local (Priority: P2)

**Goal**: Asegurar reproducibilidad exacta del fixture `fixtures/repos/simple-linear` en ejecuciones offline independientes y proveer una compuerta de CI local/reproducible (`fmt`, `clippy`, `test`, `build --release`).

**Independent Test**: Ejecutar dos veces limpias `python fixtures/repos/generate_simple_linear.py` verificando hashes identicos contra `fixtures/repos/simple-linear.manifest.json` y contra los hashes producidos por `crates/gittracer-core/tests/support/mod.rs`, y ejecutar `scripts/ci-local.ps1` en verde offline.

### Tests for User Story 4

- [ ] T031 [P] [US4] Add cross-verification integration test asserting `support/mod.rs` `git2` fixture commits and UTC timestamps match `fixtures/repos/simple-linear.manifest.json` verbatim in `crates/gittracer-core/tests/integration_repo.rs`

### Implementation for User Story 4

- [ ] T032 [US4] Verify `fixtures/repos/generate_simple_linear.py` produces deterministic SHA-1 hashes matching `fixtures/repos/simple-linear.manifest.json` across repeated clean runs in offline mode (fixing line endings / `core.autocrlf = false` if needed)
- [ ] T033 [P] [US4] Create local CI verification script `scripts/ci-local.ps1` running `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release --workspace`, and deterministic fixture regeneration check
- [ ] T034 [P] [US4] Create CI workflow `.github/workflows/ci.yml` mirroring the local CI gates (`fmt`, `clippy`, `test`, `build --release`, fixture determinism)

**Checkpoint**: Fixture determinista y compuerta de CI local/automatizada completados y verificados en entorno offline.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Documentacion obligatoria, auditoria de guardarrailes/calidad de codigo y validacion final de extremo a extremo.

- [ ] T035 [P] Update `README.md` with verified Stage 0 project layout, Rust/MSVC prerequisites, local CI commands, `gittracer open` / `gittracer status` CLI examples (`--json`, `--verbose`, `NO_COLOR`, `GITTRACER_DATA_DIR`), and `simple-linear` fixture usage
- [ ] T036 Audit `crates/gittracer-core` and `crates/gittracer-cli` for zero `git` binary shell-outs, English identifiers/comments, Spanish user-facing strings, DRY helpers, and zero clippy/compiler warnings
- [ ] T037 Run full `specs/001-monorepo-core-cli-foundation/quickstart.md` validation (materialize `simple-linear`, execute `scripts/ci-local.ps1`, run live smoke tests with compiled `target/release/gittracer` binary, and confirm `git status` keeps parent repo clean)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: Sin dependencias — inicia inmediatamente (`T002`–`T005` en paralelo tras `T001`).
- **Foundational (Phase 2)**: Depende de Phase 1 — **BLOQUEA** todas las historias de usuario (`US1`–`US4`).
  - `T006`–`T009`, `T013`, `T014` pueden ejecutarse en paralelo; `T010`–`T012` integran los modulos base.
- **User Story 1 (Phase 3, P1 🎯 MVP)**: Depende de Phase 2. Habilita `open_repo` y `gittracer open [path]`.
- **User Story 2 (Phase 4, P1)**: Depende de Phase 2 y del workspace `data_dir.rs` de `US1` para probar transicion `workspace_initialized: false -> true`, manteniendo lectura independiente sin `open` previo.
- **User Story 3 (Phase 5, P2)**: Depende de `US1` y `US2` (endurece errores, `try_parse()`, `NO_COLOR`, `stdout`/`stderr` y `--verbose` sobre ambos comandos).
- **User Story 4 (Phase 6, P2)**: Depende de Phase 1 (`T005`), Phase 2 (`T013`) y la suite verde de `US1`–`US3` para validar la compuerta CI completa.
- **Polish (Phase 7)**: Depende de `US1`–`US4` completadas.

### Within Each User Story

1. Escribir pruebas unitarias, de contrato o integracion (`[P]`) y comprobar que fallan antes de implementar.
2. Implementar helpers/persistencia del Core antes de las operaciones publicas (`open_repo`, `repo_status`).
3. Exponer en `gittracer-core/src/lib.rs` antes de conectar el comando en `gittracer-cli`.
4. Verificar `cargo fmt`, `cargo clippy` y `cargo test` por bloque antes de cada commit atomico local en la rama `feature/001-monorepo-core-cli-foundation`.

### Parallel Opportunities

- **Phase 1**: `T002`, `T003`, `T004`, `T005` en paralelo tras `T001`.
- **Phase 2**: `T007`, `T008`, `T009`, `T013`, `T014` en paralelo junto/tras `T006`.
- **Phase 3 (US1)**: `T015`, `T016`, `T017` en paralelo antes de `T018`–`T020`.
- **Phase 4 (US2)**: `T021`, `T022` en paralelo antes de `T023`–`T025`.
- **Phase 5 (US3)**: `T026`, `T027` en paralelo antes de `T028`–`T030`.
- **Phase 6 (US4)**: `T031`, `T033`, `T034` en paralelo.

---

## Parallel Example: User Story 1

```text
# Tests en paralelo (Phase 3 - US1):
Task T015: Unit tests in crates/gittracer-core/src/normalize.rs, time_utc.rs, tests/contract_core_api.rs
Task T016: Integration tests for open_repo in crates/gittracer-core/tests/integration_repo.rs
Task T017: CLI tests for gittracer open in crates/gittracer-cli/tests/cli_contract.rs

# Implementacion secuencial dependiente (Phase 3 - US1):
Task T018 -> Task T019 -> Task T020
```

---

## Implementation Strategy

### MVP First (Phase 1 + Phase 2 + User Story 1)

1. Completar Phase 1 (Setup del workspace Cargo + generador `simple-linear`) y Phase 2 (Foundational Core + esqueleto CLI).
2. Completar Phase 3 (**US1 — P1**: `open_repo` + `gittracer open [path]` con aislamiento en `app_data_dir`).
3. **STOP and VALIDATE**: Confirmar pruebas verdes de `US1` sobre `simple-linear` antes de avanzar.

### Incremental Delivery & Atomic Commits (GitFlow)

1. Trabajar en la rama `feature/001-monorepo-core-cli-foundation` creada desde `develop`.
2. Bloque 1 (Setup + Foundational) → verificar compilacion y commit atomico `chore(workspace): initialize Cargo workspace and core foundation [SPEC-001]`.
3. Bloque 2 (US1 + US2 Core & CLI) → verificar tests de integracion `git2` y contratos CLI/JSON y commits atomicos (`feat(core): ...`, `feat(cli): ...`).
4. Bloque 3 (US3 Error handling, `NO_COLOR`, `--verbose`) → verificar tests de codigos de salida `0/1/2/10` y `stdout`/`stderr` y commit atomico.
5. Bloque 4 (US4 Fixture determinism + CI local/GitHub + Polish `README.md`) → ejecutar compuerta completa (`quickstart.md`) con binario `--release` en vivo y commits atomicos finales (sin `git push` automatico).

---

## Notes

- `[P]` = archivos independientes, sin dependencias pendientes.
- `[US1]`–`[US4]` vinculan cada tarea con su historia de usuario en [spec.md](./spec.md).
- Todas las restricciones de campos de entidades en `T006`, `T007`, `T010`, `T018`, `T019` y `T024` remiten a su definicion canonica en [data-model.md](./data-model.md).
- Prohibido mockear `libgit2` en tests de integracion o ejecutar `git` por shell-out desde `crates/gittracer-core` o `crates/gittracer-cli`.
