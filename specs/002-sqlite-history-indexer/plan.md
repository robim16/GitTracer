# Implementation Plan: SPEC-002 — Indexador de Historial en SQLite (Etapa 1, Parte 1)

**Branch**: `feature/002-sqlite-history-indexer` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)  
**Input**: Feature specification from [spec.md](./spec.md) (`Etapa 1 — Indexación básica`, Semanas 2–4)

---

## Summary

`SPEC-002` implementa la primera parte de la capa de conocimiento persistente (**Knowledge Layer**) de **gitTracer**: una base SQLite dedicada y local-first por repositorio en `<app_data_dir>/repos/<repo_id>/index.db` (nunca dentro de `.git`), gestionada exclusivamente desde `gittracer-core` mediante `rusqlite` (`bundled`) y migraciones versionadas estrictamente *forward-only* (`v1 -> v2`, con prueba automatizada de actualización desde versión previa). El recorrido de commits alcanzables desde `HEAD` y cálculo de diferencias por archivo (incluyendo commits raíz y commits `merge` multipadre comparados contra `parents[0]`) se ejecuta íntegramente con `git2` sin shell-out a `git`. Se añaden las operaciones públicas del Core (`reindex`, `index_status`, `get_index_job`, `wait_for_index_job`, `remove_repo_index`), ejecución en segundo plano no bloqueante con progreso en `index_jobs` y exclusión mutua por `repo_id`, upserts idempotentes por `(commit_hash, path_at_commit)`, detección de estado `behind` / `stale` en solo lectura sin `VACUUM`/`ANALYZE` en apertura, actualización del subcomando `gittracer status`, nuevo subcomando `gittracer index [--full] [--no-wait]`, y el fixture determinista `fixtures/repos/merge-commit`.

---

## Technical Context

**Language/Version**: Rust `edition = "2021"`, `rust-version = "1.82"` (toolchain local verificada: `rustc 1.100.1` / `cargo 1.100.1`); Python `3.12.3` para generadores deterministas de fixtures  
**Primary Dependencies**:
- `gittracer-core`: `git2` `0.21` (`vendored-libgit2`), `rusqlite` `0.32` (`features = ["bundled"]`), `serde` `1`, `serde_json` `1`, `sha2` `0.10`, `dirs` `6`, `thiserror` `2`
- `gittracer-cli`: `gittracer-core` (path dependency), `clap` `4` (`derive`), `serde_json` `1`
- `dev-dependencies`: `tempfile` `3` (y `git2` en tests CLI)
*(Justificación detallada en [research.md](./research.md); sin Tokio, sin HTTP, sin ORM pesado ni proveedores de embeddings todavía).*  
**Storage**: SQLite local embebido por repositorio en `<app_data_dir>/repos/<repo_id>/index.db` (`WAL` en escritura; `SQLITE_OPEN_READ_ONLY` en consultas de estado), con tablas `schema_migrations`, `repositories`, `commits`, `files`, `commit_files` e `index_jobs`  
**Testing**: `cargo test --workspace` (unit tests de normalización/migraciones/idempotencia/errores, integración real en disco temporal con `git2` + SQLite sobre `simple-linear` y `merge-commit`, prueba obligatoria de upgrade `v1 -> v2`, corrupción/versión futura, background non-blocking, y tests CLI end-to-end sobre `stdout`/`stderr`/`NO_COLOR`/exit codes `0/1/2/10`) + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo fmt --all -- --check`  
**Target Platform**: Cross-platform desktop/CLI (Windows MSVC `x86_64-pc-windows-msvc`, Linux, macOS) 100% offline  
**Project Type**: Monorepo multi-crate Rust (`gittracer-core` + `gittracer-cli`) + fixtures deterministas Python  
**Performance Goals**:
- `reindex()` retorna `JobId` en `< 50 ms` sin bloquear el hilo llamador
- Indexación completa de `simple-linear` y `merge-commit` en `< 1 s`
- Walk lineal `O(N)` mediante `git2::Revwalk` sin recorridos redundantes ni `VACUUM`/`ANALYZE` en apertura  
**Constraints**:
- Prohibido shell-out a `git` en el hot path de indexación, revalidación y estado
- Prohibido escribir archivos SQLite o temporales dentro de `.git` o del working tree
- Cero `panic!` y `unsafe_code = "forbid"` en fronteras públicas
- Identificadores, errores `code`, SQL y JSON en **inglés**; textos/mensajes al usuario y documentación en **español**  
**Scale/Scope**: Etapa 1 Parte 1 (`SPEC-002` únicamente): persistencia SQLite e indexación full/incremental básica; excluye renames (`SPEC-003`), vectores/RAG (`SPEC-004`/`SPEC-005`), módulos (`SPEC-007`) y mutaciones (`SPEC-006`)

---

## Constitution Check

*GATE: Evaluado antes de Phase 0 (Research) y re-evaluado tras Phase 1 (Design & Contracts).*

| Principio Constitucional | Estado Pre-Design | Estado Post-Design | Verificación de Diseño en `SPEC-002` |
|---|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** *(NON-NEGOTIABLE)* | PASS | PASS | Cumple estrictamente Etapa 1 Parte 1 (`stages.md` / `development-plan.md`): cimenta la memoria estructurada de commits y archivos sin adelantar mutaciones ni capacidades Post-MVP (7–9). `FeatureFlags` siguen en `false`. |
| **II. Arquitectura Unidireccional y Local-First** | PASS | PASS | `gittracer-cli` consume únicamente la API pública de `gittracer-core`; `gittracer-core` opera 100% offline con `git2` + `rusqlite` (`bundled`) sin shell-out a `git`. Toda persistencia SQLite vive en `<app_data_dir>/repos/<repo_id>/index.db` fuera de `.git`, con migraciones *forward-only*, upserts idempotentes y cero `VACUUM`/`ANALYZE` en apertura. |
| **III. Knowledge Layer Causal, Híbrido y Basado en Evidencia** | PASS | PASS | Implementa walk `git2` completo e incremental por `last_indexed_commit` en segundo plano reportando progreso vía `index_jobs` y detección honesta de `behind` / `stale`. Deja explícitamente `file_path_history` para `SPEC-003` y vectores/RAG para `SPEC-004`/`SPEC-005` sin alucinar datos. |
| **IV. Mutaciones Seguras, No Destructivas y con Preview + Aprobación** *(NON-NEGOTIABLE)* | PASS | PASS | `SPEC-002` no muta el working tree, `.git` ni el historial de commits; `remove_repo_index` limpia únicamente el directorio aislado de datos locales de la aplicación. |
| **V. Interfaces Consistentes, Contratos Tipados y UX de Alta Densidad** | PASS | PASS | `CORE_API_VERSION = "0.2.0"` (aditivo SemVer), `CoreError` tipado sin `panic` (`NotIndexed`, `StaleIndexRequiresFull`, `IndexJobInProgress`, `IndexJobNotFound`, `IndexCorrupted`, `UnsupportedSchemaVersion`), rutas normalizadas con `/`, fechas UTC ISO-8601 (`Z`), CLI con `--repo`, `--json`, `--verbose`, `NO_COLOR`, separación `stdout`/`stderr` y códigos `0/1/2/10`. |
| **VI. Privacidad, Gestión de Secretos y Side-Channel Multimedia** | PASS | PASS | Todo almacenamiento permanece local; `remove_repo_index` garantiza limpieza total al desvincular repositorio; sin llamadas externas ni multimedia. |
| **VII. Testing Determinista con Repositorios Reales y Contratos Verificados** *(NON-NEGOTIABLE)* | PASS | PASS | Integración real contra `git2` y SQLite en disco temporal (sin mockear `libgit2`) sobre `simple-linear` y el nuevo fixture determinista `merge-commit`; prueba explícita de upgrade *forward-only* `v1 -> v2`, pruebas de idempotencia, `stale`, corrupción/versión futura y contrato CLI completo. |
| **Idioma, Higiene GitFlow y Compuertas** | PASS | PASS | Rama `feature/002-sqlite-history-indexer` creada desde `develop`; `.agents/` excluido en `.gitignore`; commits atómicos locales planificados por bloque; `README.md` y `scripts/ci-local.ps1` actualizados en el alcance. |

**Resultado del Gate**: **APROBADO SIN VIOLACIONES** (`Complexity Tracking` vacío).

---

## Project Structure

### Documentation (this feature)

```text
specs/002-sqlite-history-indexer/
├── spec.md                              # Especificación aprobada (Etapa 1 Parte 1)
├── plan.md                              # Este archivo (/speckit-plan)
├── research.md                          # Decisiones técnicas Phase 0 (rusqlite, migraciones v1->v2, git2, background jobs)
├── data-model.md                        # Esquema SQLite (v1/v2), reglas de upsert, entidades y máquina de estados
├── quickstart.md                        # Guía de validación manual y compuerta CI
├── checklists/
│   └── requirements.md                  # Checklist de calidad del spec
└── contracts/
    ├── core-api.md                      # Contratos Core API (CORE_API_VERSION = "0.2.0")
    ├── cli-contract.md                  # Contrato CLI (gittracer index [--full] [--no-wait] + status actualizado)
    └── fixture-merge-commit.md          # Contrato del fixture determinista merge-commit
```

### Source Code (repository root)

```text
GitTracer/
├── Cargo.toml                           # Añadir rusqlite = { version = "0.32", features = ["bundled"] } en [workspace.dependencies]
├── Cargo.lock                           # Actualizado tras incorporar rusqlite
├── README.md                            # Documentar comando gittracer index, fixture merge-commit y flujo de índice SQLite
├── scripts/
│   └── ci-local.ps1                     # Añadir verificación determinista de generate_merge_commit.py --verify
├── crates/
│   ├── gittracer-core/
│   │   ├── Cargo.toml                   # Dependencia rusqlite.workspace = true
│   │   ├── src/
│   │   │   ├── lib.rs                   # Exportar reindex, index_status, get_index_job, wait_for_index_job, remove_repo_index y nuevos tipos
│   │   │   ├── version.rs               # Actualizar CORE_API_VERSION = "0.2.0"
│   │   │   ├── error.rs                 # Nuevas variantes CoreError (NotIndexed, StaleIndexRequiresFull, IndexJobInProgress, IndexJobNotFound, IndexCorrupted, UnsupportedSchemaVersion)
│   │   │   ├── model.rs                 # IndexState ampliado, IndexMode, IndexJobStatus, StaleReason, IndexJobInfo, IndexJobHandle, IndexStatus, RemoveRepoIndexResult
│   │   │   ├── data_dir.rs              # Helpers de ruta index.db y limpieza atómica remove_repo_data_dir
│   │   │   ├── repo.rs                  # Actualizar repo_status para consultar index_state real en modo solo lectura; helpers git2 de ancestría/HEAD
│   │   │   ├── db/
│   │   │   │   ├── mod.rs               # Apertura RW/RO sin VACUUM/ANALYZE, verificación de integridad/versión y operaciones CRUD idempotentes
│   │   │   │   └── migrations.rs        # Motor forward-only (CURRENT_SCHEMA_VERSION = 2, v1 tablas base, v2 index_jobs e índices)
│   │   │   └── indexer/
│   │   │       ├── mod.rs               # Coordinador background (JobCoordinator, reindex, index_status, get_index_job, wait_for_index_job, remove_repo_index)
│   │   │       └── walker.rs            # Walk DAG con git2::Revwalk (Topological|Time|Reverse), diff contra parents[0]/empty tree, normalización de paths
│   │   └── tests/
│   │       ├── support/
│   │       │   └── mod.rs               # Añadir builder determinista de merge-commit y helpers de test para DB v1/corrupta/futura
│   │       ├── contract_core_api.rs     # Contratos CORE_API_VERSION = "0.2.0", ErrorEnvelope de nuevos errores, flags
│   │       ├── integration_migrations.rs# Test obligatorio de upgrade v1 -> v2, detección IndexCorrupted y UnsupportedSchemaVersion
│   │       └── integration_indexer.rs   # Tests reales git2+SQLite: simple-linear, merge-commit, incremental, idempotencia, unborn, stale (amend/reset/gc), fallo mid-job, background non-blocking, remove_repo_index
│   └── gittracer-cli/
│       ├── src/
│       │   ├── cli.rs                   # Añadir Commands::Index { full, no_wait } y worker interno oculto para --no-wait
│       │   ├── main.rs                  # Dispatch de index / status actualizado / worker desacoplado
│       │   ├── output.rs                # Renderizado humano en español y JSON para index + status actualizado
│       │   └── exit_codes.rs            # Mapeo actualizado de CoreError -> 0 / 1 / 2 / 10
│       └── tests/
│           └── cli_contract.rs          # Tests de proceso real para gittracer index [--full] [--no-wait], status post-index, stale, NO_COLOR y exit codes
└── fixtures/
    └── repos/
        ├── README.md                    # Documentar merge-commit y comando de verificación
        ├── generate_merge_commit.py     # Generador determinista offline de fixtures/repos/merge-commit/
        └── merge-commit.manifest.json   # Hashes SHA-1, padres del merge, archivos y fechas UTC esperadas
```

**Structure Decision**: Se mantiene el workspace Cargo unidireccional establecido en `SPEC-001` (`gittracer-core` + `gittracer-cli`) sin añadir crates extra ni dependencias pesadas de red/async, organizando la nueva persistencia y el indexador bajo los submódulos cohesivos `crates/gittracer-core/src/db/` y `crates/gittracer-core/src/indexer/`.

---

## Complexity Tracking

> **No aplica**: Todos los gates constitucionales pasaron sin excepciones ni violaciones.
