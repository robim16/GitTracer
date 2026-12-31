---
description: "Task list for SPEC-006: Regresión selectiva y partial revert seguros"
---

# Tasks: Regresión Selectiva y Partial Revert Seguros (`SPEC-006`)

**Input**: Design documents from `specs/006-selective-restore-partial-revert/`
**Prerequisites**: [plan.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/plan.md), [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/spec.md), [research.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/research.md), [data-model.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/data-model.md), [core-api.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/contracts/core-api.md), [cli-contract.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/contracts/cli-contract.md), [quickstart.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/quickstart.md)

**Tests**: Obligatorios según Constitución VII, `guardrails.md §9` y `spec.md` (unit, integración real con `git2` + SQLite sobre `with-renames` y `dirty-worktree`, contrato `preview`/`apply` y CLI con exit codes).

**Organization**: Las tareas están organizadas por fase fundacional y por historia de usuario (US1, US2, US3) para permitir entregas incrementales y commits atómicos verificados.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Ejecutable en paralelo (archivos distintos, sin dependencia de tareas incompletas).
- **[Story]**: Historia de usuario (`US1`, `US2`, `US3`).
- Todas las descripciones incluyen rutas exactas.

---

## Phase 1: Setup (Fixture determinista)

**Purpose**: Disponer del repositorio fixture determinista `dirty-worktree` exigido por `SPEC-006`.

- [X] T001 Create deterministic generator script `fixtures/repos/generate_dirty_worktree.py` producing clean baseline commits plus one unstaged modified tracked file, one staged file, and one untracked file
- [X] T002 Run `fixtures/repos/generate_dirty_worktree.py` to generate `fixtures/repos/dirty-worktree/` and `fixtures/repos/dirty-worktree.manifest.json`, and update `fixtures/repos/README.md` with the new fixture documentation

---

## Phase 2: Foundational (Esquema SQLite v5, tipos de dominio y errores Core)

**Purpose**: Infraestructura compartida bloqueante para todas las historias de usuario (`US1`, `US2`, `US3`).

**⚠️ CRITICAL**: Ninguna tarea de `US1`, `US2` o `US3` debe iniciarse antes de completar esta fase.

- [X] T003 Bump `CURRENT_SCHEMA_VERSION` from `4` to `5` and append forward-only `MIGRATION_V5_SQL` (`pending_previews` table and index per `data-model.md`) in `crates/gittracer-core/src/db/migrations.rs`, leaving `v1..v4` untouched and updating `verify_required_tables`
- [X] T004 [P] Create transactional preview repository `crates/gittracer-core/src/db/preview_repo.rs` (`insert_pending_preview`, `get_pending_preview`, `mark_preview_consumed` enforcing single-use `PendingPreview.status` transition per `data-model.md`) and export module in `crates/gittracer-core/src/db/mod.rs`
- [X] T005 [P] Add typed error variants `AmbiguousDate`, `DirtyWorktree`, `PreviewExpired`, and `ApplyRejected` (with Spanish messages and `to_envelope()` details per `data-model.md`) in `crates/gittracer-core/src/error.rs`
- [X] T006 [P] Add domain structs/enums `RestoreTarget`, `OperationKind`, `PreviewStatus`, `PreviewWarningCode`, `PreviewWarning`, `FileDiff`, `DiffPreviewStats`, `DiffPreview`, `ApplyOptions`, `ApplyResult`, `AmbiguousDateCandidate`, `FileTargetSnapshot`, `PreviewSnapshot`, and `DEFAULT_PREVIEW_TTL_SECONDS = 900` (per `data-model.md`) in `crates/gittracer-core/src/model.rs`
- [X] T007 [P] Add pure helper `crates/gittracer-core/src/mutation/commit_msg.rs` formatting canonical restore and partial-revert commit messages with mandatory `"asistido por gitTracer"`, explicit reason, affected paths, and `preview_id`, plus unit tests
- [X] T008 [P] Add pure/read-only warning builder `crates/gittracer-core/src/mutation/warnings.rs` emitting `DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`, `ConflictDetected`, and `NoChanges` with Spanish messages and related paths, plus unit tests
- [X] T009 Implement temporal/causal resolver `crates/gittracer-core/src/mutation/resolve.rs` supporting `RestoreTarget::Commit` and `RestoreTarget::Date` (`YYYY-MM-DD` ambiguity detection returning `AmbiguousDate`, RFC 3339 `<= target_utc`, rename lineage via `file_id`, `PathNotFound` with nearest historical date hint) plus unit tests
- [X] T010 Implement in-memory diff and 3-way reverse-patch engine `crates/gittracer-core/src/mutation/diff_engine.rs` using `git2` without touching disk/index, returning unified diff, additions/deletions, and exact conflict detection (`has_conflict`)
- [X] T011 Implement atomic non-destructive apply engine `crates/gittracer-core/src/mutation/apply.rs` revalidating `pending_previews`, `HEAD`, target blob OIDs, clean target paths (leaving unrelated dirty/staged/untracked files intact), optional `create_branch`, conflict-free in-memory rebuild, selective `TreeBuilder` commit creation, and single-use `mark_preview_consumed`
- [X] T012 Create `crates/gittracer-core/src/mutation/mod.rs` exposing `preview_restore_file`, `preview_partial_revert`, `apply_restore`, `apply_partial_revert` (plus deterministic clock/TTL test variants) and re-export all public items and types in `crates/gittracer-core/src/lib.rs`
- [X] T013 Update `crates/gittracer-cli/src/exit_codes.rs` mapping `AmbiguousDate` → `1` and `DirtyWorktree` / `PreviewExpired` / `ApplyRejected` → `3` (`EXIT_PREVIEW_REQUIRED_OR_REJECTED`), with unit tests covering all new variants

**Checkpoint**: Fundaciones del Core, migración `v5` y exit codes listos y compilables.

---

## Phase 3: User Story 1 - Previsualizar y restaurar un archivo siguiendo renames (Priority: P1) 🎯 MVP

**Goal**: Permitir `preview_restore_file` y `apply_restore` (Core y CLI `gittracer restore`) siguiendo renames (`file_id`), sin modificar disco en preview y creando commit/rama nueva atribuida en apply.

**Independent Test**: Sobre una copia temporal de `with-renames`, `preview_restore_file` no cambia disco ni `HEAD` y emite `RenameDetected`; `apply_restore` con `preview_id` vigente crea commit nuevo restaurando solo el contenido en el path actual con `"asistido por gitTracer"` y motivo; `--apply` sin `--preview-id` retorna exit code `3` sin mutar.

- [X] T014 [US1] Add `Restore` subcommand (`<path> --to <date|commit> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes]`) in `crates/gittracer-cli/src/cli.rs`
- [X] T015 [US1] Implement Spanish human and `--json` renderers for `DiffPreview` and `ApplyResult` (respecting `NO_COLOR`, data to `stdout`, warnings/errors to `stderr`) in `crates/gittracer-cli/src/output.rs`
- [X] T016 [US1] Wire `run_restore` in `crates/gittracer-cli/src/main.rs` enforcing `--preview` default, `--yes` never skipping preview, `--apply` without `--preview-id` printing preview and exiting with `3`, and `--apply --preview-id <id>` calling `apply_restore`
- [X] T017 [P] [US1] Write integration tests for `preview_restore_file` / `apply_restore` on `with-renames` (rename tracking, `RenameDetected`, untouched disk on preview, new commit scoped to target path, attribution, `AmbiguousDate`, `PathNotFound`, `create_branch` success and existing-branch rejection) in `crates/gittracer-core/tests/mutation_integration.rs`
- [X] T018 [P] [US1] Write CLI tests for `gittracer restore` (default `--preview` exit `0`, `--apply` without `--preview-id` exit `3`, `--yes` alone no mutation, `--apply --preview-id` exit `0`, `--json` output, `AmbiguousDate` exit `1`, `PathNotFound` exit `2`) in `crates/gittracer-cli/tests/mutation_cli.rs`

**Checkpoint**: User Story 1 (`restore`) completamente funcional y verificada de forma independiente.

---

## Phase 4: User Story 2 - Previsualizar y ejecutar un `partial revert` acotado por rutas (Priority: P1)

**Goal**: Permitir `preview_partial_revert` y `apply_partial_revert` (Core y CLI `gittracer revert-partial`) exclusivamente sobre las rutas solicitadas, resolviendo renames y abortando atómicamente ante conflictos.

**Independent Test**: Sobre un repo temporal con commit multi-archivo y renames, `preview_partial_revert` genera diff solo de las rutas pedidas (con `RelatedTestsLikely`/`RenameDetected`/`ConflictDetected` según corresponda) sin tocar disco; `apply_partial_revert` revierte solo esas rutas o aborta con `ApplyRejected` sin marcadores `<<<<<<<`.

- [X] T019 [US2] Add `RevertPartial` subcommand (`<commit> --paths <p1,p2> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes]`) in `crates/gittracer-cli/src/cli.rs`
- [X] T020 [US2] Wire `run_revert_partial` in `crates/gittracer-cli/src/main.rs` with path parsing/deduplication, `--preview` default, `--yes` guard, `--apply` without `--preview-id` exiting with `3`, and `--apply --preview-id <id>` calling `apply_partial_revert`
- [X] T021 [P] [US2] Add integration tests for `preview_partial_revert` / `apply_partial_revert` (multi-file commit scoped strictly to requested paths, rename resolution via `file_id`, `RelatedTestsLikely`, conflict warning on preview and atomic `ApplyRejected` without `<<<<<<<` on apply, empty diff rejection) in `crates/gittracer-core/tests/mutation_integration.rs`
- [X] T022 [P] [US2] Add CLI tests for `gittracer revert-partial` (default preview exit `0`, `--apply` without `--preview-id` exit `3`, scoped revert exit `0`, conflict exit `3`, `--json`) in `crates/gittracer-cli/tests/mutation_cli.rs`

**Checkpoint**: User Stories 1 y 2 (`restore` y `revert-partial`) verificadas e independientes.

---

## Phase 5: User Story 3 - Protección ante working tree sucio, expiración y cambios concurrentes (Priority: P2)

**Goal**: Garantizar los invariantes de seguridad sobre `dirty-worktree`, expiración de `preview_id`, reintento idempotente y cambio de `HEAD`/blobs entre `preview` y `apply`, además de migración `v4` → `v5`.

**Independent Test**: Sobre una copia temporal de `dirty-worktree`, `preview_*` emite `DirtyWorktree` con exit `0`; `apply_*` sobre archivo sucio/staged falla con `DirtyWorktree` (exit `3`); `apply_*` sobre archivo limpio preserva intactos los otros archivos sucios/staged/untracked; `PreviewExpired` y `ApplyRejected` fallan limpiamente sin mutar.

- [X] T023 [P] [US3] Add integration tests on `dirty-worktree` (preview warns without blocking/mutating, apply rejects dirty/staged target with `DirtyWorktree`, apply succeeds on unrelated clean file preserving modified/staged/untracked files without stash) in `crates/gittracer-core/tests/mutation_integration.rs`
- [X] T024 [P] [US3] Add contract tests for `PreviewExpired` (deterministic expired TTL), reused `preview_id` (`ApplyRejected`), `HEAD` moved between preview and apply (`ApplyRejected`), target blob changed between preview and apply (`ApplyRejected`), and SQLite forward-only migration `v4` → `v5` in `crates/gittracer-core/tests/mutation_integration.rs`
- [X] T025 [P] [US3] Add CLI tests verifying exit code `3` for `DirtyWorktree`, `PreviewExpired`, and `ApplyRejected` on `dirty-worktree` and reused/expired previews in `crates/gittracer-cli/tests/mutation_cli.rs`

**Checkpoint**: Todos los invariantes de seguridad y contratos de `SPEC-006` cubiertos por tests reales.

---

## Phase 6: Polish & Verification

**Purpose**: Verificación integral de calidad, compilación y documentación antes de proponer cierre/merge.

- [X] T026 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --workspace` fixing any findings
- [X] T027 Execute production build (`cargo build --release`) and CLI smoke tests per `specs/006-selective-restore-partial-revert/quickstart.md` (recording NSIS status as `N/A — shell Tauri aún no implementado (Etapa 5)`)
- [X] T028 Update `README.md` (if needed) with `gittracer restore` / `gittracer revert-partial` usage and `dirty-worktree` fixture entry

---

## Dependencies & Execution Order

- **Phase 1 (Setup)** → **Phase 2 (Foundational)** → **Phase 3 (US1)** → **Phase 4 (US2)** → **Phase 5 (US3)** → **Phase 6 (Polish)**.
- Tareas paralelizables `[P]` dentro de cada fase:
  - Phase 2: `T004`, `T005`, `T006`, `T007`, `T008` pueden ejecutarse en paralelo tras/junto a `T003`.
  - Phase 3: `T017` y `T018` en paralelo una vez integrado `T016`.
  - Phase 4: `T021` y `T022` en paralelo una vez integrado `T020`.
  - Phase 5: `T023`, `T024` y `T025` en paralelo.

## Implementation Strategy

- **MVP Increment**: Completar Phases 1, 2 y 3 entrega `gittracer restore` completo y seguro siguiendo renames con preview obligatorio.
- **Commits atómicos**: Registrar un commit Conventional Commits referenciando `[SPEC-006]` al cerrar cada bloque verificado (fixture, esquema `v5` + tipos/errores, motor `mutation/`, CLI + tests US1/US2/US3, docs).
