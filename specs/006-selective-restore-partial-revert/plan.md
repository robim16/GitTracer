# Implementation Plan: Regresión Selectiva y Partial Revert Seguros (`SPEC-006`)

**Branch**: `feature/006-selective-restore-partial-revert` | **Date**: 2026-12-31 | **Spec**: [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/006-selective-restore-partial-revert/spec.md)
**Input**: Feature specification from `specs/006-selective-restore-partial-revert/spec.md`

## Summary

Implementar en `gittracer-core` y `gittracer-cli` la **Etapa 3 — Regresión selectiva y partial revert**:

1. Resolución temporal/causal `path @ date | commit` siguiendo el linaje de renames (`file_id` y `file_path_history`), con detección de `AmbiguousDate` y `PathNotFound`.
2. Contrato estricto en dos fases **`preview` → `apply`**:
   - `preview_restore_file` y `preview_partial_revert`: solo lectura sobre working tree/índice/referencias; emiten `DiffPreview` con `preview_id`, expiración UTC (`900s` por defecto), estadísticas, diffs por archivo y advertencias (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`, `ConflictDetected`, `NoChanges`).
   - Persistencia de previews en SQLite local (nueva migración forward-only **v5**: tabla `pending_previews`) con ciclo de vida de un solo uso (`pending` → `consumed`).
   - `apply_restore` y `apply_partial_revert`: revalidación real con `git2` contra el snapshot guardado, aplicación atómica no destructiva (commit nuevo en rama actual o `--create-branch`), atribución `"asistido por gitTracer"` + motivo, y preservación de archivos sucios/staged/untracked no relacionados.
3. Subcomandos CLI `gittracer restore` y `gittracer revert-partial` (`--preview` default, `--apply`, `--preview-id`, `--message`, `--create-branch`, `--yes`, `--json`, salida en español, exit codes `0/1/2/3/10`).
4. Fixture determinista `fixtures/repos/dirty-worktree` y suite completa de pruebas unitarias, integración real (`git2` + SQLite), contrato y CLI sobre `with-renames` y `dirty-worktree`.

## Technical Context

**Language/Version**: Rust (workspace edition actual en `Cargo.toml`, `#![forbid(unsafe_code)]`, sin `unwrap`/`expect`/`panic` fuera de tests).
**Primary Dependencies**: Existentes en el workspace (`git2`, `rusqlite`, `serde`, `serde_json`, `sha2`, `thiserror`, `clap`). **Cero dependencias nuevas**.
**Storage**: SQLite local-first en `<app_data_dir>/repos/<repo_id>/index.db` (fuera de `.git`), migración forward-only `v4` → `v5` (`pending_previews`).
**Testing**: `cargo test`, `cargo clippy`, `cargo fmt --check`; tests de integración con `git2` y SQLite reales en disco temporal (`tempfile`) sobre `with-renames` y `dirty-worktree`; sin red ni mocks de `libgit2`.
**Target Platform**: Windows (principal), Linux/macOS compatibles.
**Project Type**: Monorepo Rust (`crates/gittracer-core`, `crates/gittracer-cli`).
**Constraints**:
- Prohibido shell-out a `git` en preview, revalidación o apply.
- Prohibido `reset --hard`, `git commit -am`, stash silencioso o escritura de marcadores `<<<<<<<`.
- Código y contratos en inglés; mensajes de usuario y documentación en español.
- Empaquetado NSIS (`guardrails.md §11`): `N/A — shell Tauri aún no implementado (Etapa 5)`.

## Constitution Check

*GATE: Passed pre-design and post-design.*

| Principio | Evaluación | Evidencia de cumplimiento |
|---|---|---|
| I. Identidad Causal y Prioridad de Valor | PASS | Etapa 3 exacta del roadmap; refuerza el pilar Futuro usando el linaje `file_id` y el índice causal. |
| II. Arquitectura Unidireccional y Local-First | PASS | Toda la lógica vive en `gittracer-core` con `git2` + SQLite fuera de `.git`; `gittracer-cli` solo adapta I/O y exit codes. |
| III. Knowledge Layer Causal e Híbrido | PASS | Reutiliza `file_path_history`, `commit_files` y `commits` de `SPEC-002`/`SPEC-003` para resolver renames y co-cambio de tests. |
| IV. Mutaciones Seguras (`preview` → `apply`) | PASS | Dos fases obligatorias, `preview_id` persistido con TTL y un solo uso, revalidación `git2`, commit/rama nueva no destructivo, atribución `"asistido por gitTracer"`. |
| V. Interfaces Consistentes y Tipadas | PASS | Errores tipados en `CoreError`, contratos JSON serializables, CLI con `--preview` default, `--json`, `NO_COLOR`, exit codes `0/1/2/3/10`. |
| VI. Privacidad y Secretos | PASS | 100% local offline; sin transmisión externa ni manejo de secretos. |
| VII. Testing Determinista | PASS | Fixtures reales `with-renames` y `dirty-worktree` sin mockear `libgit2`; cobertura unit, integración, contrato y CLI. |

## Project Structure

### Documentation (this feature)

```text
specs/006-selective-restore-partial-revert/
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

### Source Code (affected paths)

```text
crates/gittracer-core/src/
├── error.rs                    # Nuevos CoreError: AmbiguousDate, DirtyWorktree, PreviewExpired, ApplyRejected (+ helper candidatos)
├── model.rs                    # Tipos: RestoreTarget, OperationKind, PreviewStatus, PreviewWarningCode, PreviewWarning, FileDiff, DiffPreviewStats, DiffPreview, ApplyOptions, ApplyResult, AmbiguousDateCandidate
├── lib.rs                      # Re-exportaciones públicas de APIs y tipos de mutación segura
├── db/
│   ├── migrations.rs           # CURRENT_SCHEMA_VERSION = 5 + MIGRATION_V5_SQL (pending_previews)
│   └── preview_repo.rs         # CRUD transaccional de pending_previews (insert, get, mark_consumed)
└── mutation/
    ├── mod.rs                  # APIs públicas preview_restore_file, preview_partial_revert, apply_restore, apply_partial_revert (+ variantes con TTL/now para tests deterministas)
    ├── resolve.rs              # Parsing y resolución temporal/causal path @ date|commit siguiendo file_id
    ├── diff_engine.rs          # Diff en memoria (git2::Diff), reverse-patch in-memory (git2::Index / merge_trees) y detección de conflictos
    ├── warnings.rs             # DirtyWorktree, RenameDetected, RelatedTestsLikely, ConflictDetected, NoChanges
    ├── commit_msg.rs           # Formateo canónico del mensaje de commit con atribución "asistido por gitTracer"
    └── apply.rs                # Revalidación real con git2 y commit selectivo atómico (rama actual o create_branch)

crates/gittracer-core/tests/
└── mutation_integration.rs     # Suite de integración real sobre with-renames y dirty-worktree + migración v4→v5 + contrato preview/apply

crates/gittracer-cli/src/
├── cli.rs                      # Subcomandos Restore y RevertPartial
├── exit_codes.rs               # Mapeo de DirtyWorktree / PreviewExpired / ApplyRejected -> 3 y AmbiguousDate -> 1
├── output.rs                   # Render humano en español + --json para DiffPreview y ApplyResult
└── main.rs                     # Despacho de run_restore y run_revert_partial (--preview default, --apply sin --preview-id -> exit 3, --yes no salta preview)

crates/gittracer-cli/tests/
└── mutation_cli.rs             # Tests de CLI (stdout/stderr, --json, exit codes 0/1/2/3/10)

fixtures/repos/
├── generate_dirty_worktree.py  # Script determinista del fixture dirty-worktree
├── dirty-worktree.manifest.json
└── dirty-worktree/             # Fixture generado (tracked dirty, staged, untracked)
```

## Complexity Tracking

No existen violaciones constitucionales ni nuevas dependencias externas. Todas las decisiones siguen la arquitectura unidireccional existente (`CLI → Core → git2 + SQLite`).

## Phase Breakdown (for `/speckit-tasks`)

1. **Fase A — Fixture y Esquema**: Crear `dirty-worktree` (script + manifest + repo) y migración SQLite forward-only `v5` (`pending_previews` + `db/preview_repo.rs`).
2. **Fase B — Tipos y Errores Core**: Ampliar `error.rs` y `model.rs` con contratos tipados y pruebas unitarias de serialización/errores.
3. **Fase C — Motor de Preview y Resolución (`mutation/`)**: Implementar `resolve.rs`, `diff_engine.rs`, `warnings.rs`, `commit_msg.rs` y APIs `preview_restore_file` / `preview_partial_revert`.
4. **Fase D — Revalidación y Apply Atómico**: Implementar `apply.rs` y APIs `apply_restore` / `apply_partial_revert` con consumo único idempotente y preservación de worktree no relacionado.
5. **Fase E — CLI (`gittracer-cli`)**: Incorporar `restore` y `revert-partial`, exit codes y renderizado humano/JSON.
6. **Fase F — Tests de Aceptación y Verificación**: Integración real sobre `with-renames` y `dirty-worktree`, CLI tests, `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check`, build de producción y smoke test.
