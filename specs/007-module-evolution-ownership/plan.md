# Implementation Plan: Evolución de Módulos, Ownership Básico y Clustering Base (`SPEC-007`)

**Branch**: `007-module-evolution-ownership` (crear `feature/007-module-evolution-ownership` desde `develop` al iniciar implementación) | **Date**: 2027-01-01 | **Spec**: [spec.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/spec.md)

**Input**: Feature specification from `specs/007-module-evolution-ownership/spec.md`

---

## Summary

Implementar la **Etapa 4** del roadmap (`SPEC-007`): cierre operativo de **ADR-03** (configuración explícita JSON opcional + fallback heurístico `root` / 2.º nivel para `crates/`, `packages/`, `apps/` / 1.er nivel), migración SQLite forward-only **v5 → v6** (`module_index_meta`, `modules`, `commit_modules`, `clusters`, `cluster_members`), integración idempotente en `reindex` full e incremental con detección de cambio de reglas (`rules_fingerprint`), APIs Core de solo lectura (`list_modules`, `module_evolution`, `ownership_stats`), agrupación determinista básica de commits relacionados por módulo/ventana temporal/paths solapados, comando CLI `gittracer module <name>` / `--list`, y fixture determinista `fixtures/repos/multi-module`.

---

## Technical Context

**Language/Version**: Rust (workspace existente, edition 2021)  
**Primary Dependencies**: `git2`, `rusqlite`, `serde`, `serde_json`, `sha2`, `thiserror`, `clap` (cero dependencias nuevas)  
**Storage**: SQLite local-first por repositorio (`CURRENT_SCHEMA_VERSION` 5 → 6) + archivo opcional `<data_dir>/<repo_id>/modules.json`  
**Testing**: Unit tests + integración real `git2`/SQLite en disco temporal (`tempfile`) + tests CLI (`exit_codes`, `--json`, salida humana) + fixture `fixtures/repos/multi-module`  
**Target Platform**: Desktop/CLI local-first (Windows, Linux, macOS)  
**Performance Goals**: `< 1s` para `gittracer module <name>` / `--list` sobre `multi-module`; indexación y clustering sin regresiones `O(n^2)` evidentes  
**Constraints**: Prohibido shell-out a `git`, prohibido `panic` / `unwrap` / `expect` en código no-test, prohibido añadir dependencias innecesarias, sin LLM ni red externa  
**Scale/Scope**: Repositorios pequeños/medianos en MVP; optimización para monorepos masivos queda en `SPEC-019` (Post-MVP)

---

## Constitution Check

*GATE: Evaluated before implementation and post-design.*

| Principio | Estado | Evaluación |
|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** | ✅ PASS | Refuerza **Pasado** (evolución de módulo y clusters base) y **Presente** (ownership real y commits cross-module). Respeta Etapa 4 sin adelantar Post-MVP (`SPEC-013`, `SPEC-014`, `SPEC-018`). |
| **II. Arquitectura Unidireccional y Local-First** | ✅ PASS | Toda la lógica reside en `gittracer-core`; `gittracer-cli` solo consume contratos públicos. Persistencia SQLite local y cero shell-out a `git`. |
| **III. Knowledge Layer Causal, Híbrido y Evidencia** | ✅ PASS | Módulos, ownership y clusters se derivan exclusivamente del historial real indexado (`git2`/SQLite) y preservan linaje `file_id` en renames. |
| **IV. Mutaciones Seguras (`preview → apply`)** | ✅ PASS | `SPEC-007` es estrictamente de lectura en consultas y CLI; no introduce mutaciones del working tree. |
| **V. Interfaces Consistentes y Contratos Tipados** | ✅ PASS | Nuevos contratos tipados con `CORE_API_VERSION`, `CoreError` serializable (`ModuleNotFound`, `InvalidModuleConfig`), salida humana en español, `--json` y exit codes estables (`0/1/2/10`). |
| **VI. Privacidad y Secretos** | ✅ PASS | 100% offline/local; sin transmisión externa ni secretos nuevos. |
| **VII. Testing Determinista con Fixtures Reales** | ✅ PASS | Introduce fixture `multi-module` con script generador + manifest y cubre migración `v5 → v6`, idempotencia incremental, ownership y CLI. |
| **Guardrail §11 — Instalador NSIS** | `N/A` | Shell Tauri (`crates/gittracer-tauri/`, `apps/desktop/`) aún no existe (inicia en Etapa 5 / `SPEC-008`). |

---

## Project Structure

### Documentation (this feature)

```text
specs/007-module-evolution-ownership/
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

### Source Code (repository root)

```text
crates/gittracer-core/src/
├── error.rs                    # Añadir ModuleNotFound e InvalidModuleConfig
├── model.rs                    # Añadir tipos Module*, Ownership*, Cluster*
├── lib.rs                      # Re-exportar APIs y tipos nuevos
├── db/
│   ├── migrations.rs           # CURRENT_SCHEMA_VERSION = 6 + MIGRATION_V6_SQL
│   └── module_repo.rs          # Nuevo: upserts y lecturas SQL para modules, commit_modules, clusters
├── modules/                    # Nuevo módulo de dominio
│   ├── mod.rs                  # Re-exportaciones + APIs list_modules, module_evolution, ownership_stats
│   ├── config.rs               # Carga/validación de modules.json, ADR-03 path→module y rules_fingerprint
│   ├── clustering.rs           # Agrupación básica determinista por módulo, ventana 7d y file_id solapados
│   └── ownership.rs            # Cálculo objetivo por author_email normalizado (commits + archivos)
└── indexer/
    └── mod.rs                  # Integrar poblamiento de módulos/clusters en Full e Incremental + check fingerprint

crates/gittracer-cli/src/
├── cli.rs                      # Subcomando `module` (--list | <name>, --from, --to)
├── exit_codes.rs               # Mapear ModuleNotFound (2) e InvalidModuleConfig (1)
├── output.rs                   # Formateo humano (español, NO_COLOR) y JSON para `module`
└── main.rs                     # Despacho de `Commands::Module`

fixtures/repos/
├── generate_multi_module.py    # Nuevo: generador determinista de repo multi-module
├── multi-module.manifest.json  # Nuevo: manifest esperado (módulos, cross-module, renames, autores, clusters)
└── multi-module/               # Nuevo: fixture generado

crates/gittracer-core/tests/
├── migration_v5_to_v6.rs       # Upgrade preservando datos previos
└── module_evolution.rs         # Integración real con git2 + SQLite sobre multi-module

crates/gittracer-cli/tests/
└── module_cli.rs               # Tests CLI (humano, --json, rango vacío, exit codes 0/1/2)
```

---

## Execution Strategy (Commits Atómicos)

1. **Rama feature**: Crear `feature/007-module-evolution-ownership` a partir de `develop` (y commitear docs de spec/plan si aún están sin trackear).
2. **Bloque 1 — Fixture `multi-module`**: Generador Python determinista + manifest + repo generado.
3. **Bloque 2 — Esquema v6 + Modelos + Errores**: `error.rs`, `model.rs`, `db/migrations.rs` (`v5 → v6`), `db/module_repo.rs` y test de migración.
4. **Bloque 3 — Dominio `modules/` + Integración en `indexer/`**: `config.rs` (ADR-03), `ownership.rs`, `clustering.rs`, `modules/mod.rs` y enganche en `indexer/mod.rs` con chequeo de `rules_fingerprint`.
5. **Bloque 4 — CLI `gittracer module`**: `cli.rs`, `exit_codes.rs`, `output.rs`, `main.rs`.
6. **Bloque 5 — Tests de integración y CLI + verificación final**: `module_evolution.rs`, `module_cli.rs`, `cargo fmt`, `cargo clippy`, `cargo test --workspace`, smoke test CLI.

---

## Complexity Tracking

No hay violaciones constitucionales. Cero dependencias externas añadidas (`serde_json` y `sha2` ya están en el workspace).
