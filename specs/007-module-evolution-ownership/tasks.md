---
description: "Task list for SPEC-007 (007-module-evolution-ownership)"
---

# Tasks: Evolución de Módulos, Ownership Básico y Clustering Base (`SPEC-007`)

**Input**: Design documents from `specs/007-module-evolution-ownership/`

**Prerequisites**: [plan.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/plan.md), [spec.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/spec.md), [research.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/research.md), [data-model.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/data-model.md), [contracts/](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/contracts/), [quickstart.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/quickstart.md)

**Tests**: Se incluyen tareas obligatorias de tests unitarios, migración SQLite, integración real (`git2` + SQLite sobre `multi-module`) y contratos CLI, conforme al Principio VII de la Constitución y `gittracer-tests`.

**Organization**: Las tareas están agrupadas por fase y por Historia de Usuario (`US1`–`US4`) para permitir implementación incremental y verificación independiente.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Ejecutable en paralelo (archivos distintos, sin dependencia de tareas incompletas).
- **[Story]**: Historia de usuario asociada (`[US1]`, `[US2]`, `[US3]`, `[US4]`). Solo en fases de historia de usuario.
- Todas las rutas son relativas a la raíz del repositorio.

---

## Phase 1: Setup (Rama GitFlow y Fixture Determinista `multi-module`)

**Purpose**: Preparar la rama `feature/007-module-evolution-ownership` y el fixture determinista requerido por los tests de integración y CLI.

- [X] T001 Crear la rama `feature/007-module-evolution-ownership` desde `develop` y registrar los artefactos de spec/plan en un commit documental (`docs(spec): definir SPEC-007 module evolution and ownership`)
- [X] T002 Crear el script generador determinista `fixtures/repos/generate_multi_module.py` que construya un repositorio Git con archivos en raíz (`root`), módulos de primer nivel (`docs/`), módulos bajo prefijos contenedor (`crates/auth/`, `crates/billing/`), commits *cross-module*, un rename inter-módulo, múltiples autores (incluyendo email con capitalización mixta) y ráfagas de commits relacionados dentro de 7 días UTC
- [X] T003 Ejecutar `fixtures/repos/generate_multi_module.py` y generar `fixtures/repos/multi-module/` y `fixtures/repos/multi-module.manifest.json` (hashes, módulos, commits *cross-module*, autores y clusters esperados)
- [X] T004 [P] Actualizar `fixtures/repos/README.md` documentando el propósito y uso del nuevo fixture `multi-module`

---

## Phase 2: Foundational (Esquema SQLite v6, Errores, Modelos y ADR-03)

**Purpose**: Infraestructura bloqueante para todas las historias de usuario (`US1`–`US4`).

**⚠️ CRITICAL**: Ninguna historia de usuario debe iniciar hasta completar esta fase.

- [X] T005 Añadir las variantes `ModuleNotFound { module: String }` e `InvalidModuleConfig { path: String, reason: String }` en `crates/gittracer-core/src/error.rs` (incluyendo `code()` y `to_envelope()`)
- [X] T006 [P] Mapear `CoreError::ModuleNotFound` (`EXIT_NOT_FOUND_OR_UNSUPPORTED = 2`) y `CoreError::InvalidModuleConfig` (`EXIT_USAGE_OR_VALIDATION = 1`) y actualizar los tests unitarios en `crates/gittracer-cli/src/exit_codes.rs`
- [X] T007 [P] Añadir los tipos serializables `ModuleSource`, `ModuleRule`, `ModuleConfig`, `ModuleSummary`, `ModuleCommitEntry`, `ModuleClusterSummary`, `ModuleEvolution`, `OwnershipTarget`, `OwnershipEntry` y `OwnershipSummary` en `crates/gittracer-core/src/model.rs` respetando `data-model.md` (`ModuleSource`, `ModuleSummary`, `ModuleEvolution`, `OwnershipEntry`, `OwnershipSummary`)
- [X] T008 Implementar la migración forward-only `v5 -> v6` (`CURRENT_SCHEMA_VERSION = 6`, `006_modules_and_clusters`) en `crates/gittracer-core/src/db/migrations.rs` creando `module_index_meta` (`data-model.md`: `module_index_meta.repo_id`, `rules_fingerprint`, `heuristic_version`, `config_json`, `updated_at`), `modules` (`data-model.md`: `modules.module_id`, `repo_id`, `name`, `path_prefix`, `is_root`, `source`), `commit_modules` (`data-model.md`: `commit_modules.commit_hash`, `module_id`), `clusters` (`data-model.md`: `clusters.cluster_id`, `repo_id`, `module_id`, `label`, `window_days`, `created_at`) y `cluster_members` (`data-model.md`: `cluster_members.cluster_id`, `commit_hash`, `score`) más sus 4 índices
- [X] T009 [P] Escribir prueba de migración `v5 -> v6` sin pérdida de datos en `crates/gittracer-core/tests/migration_v5_to_v6.rs` verificando que se preservan `commits`, `files`, `commit_files`, `file_path_history`, `embeddings` y `pending_previews`
- [X] T010 Implementar carga/validación de `modules.json` opcional en `<data_dir>/<repo_id>/modules.json`, normalización de rutas, resolución ADR-03 (`path -> module` con *longest prefix match*, `root`, 2.º nivel para `crates/`/`packages/`/`apps/`, 1.er nivel para el resto), `module_id` determinista (`mod-<16hex>`) y `rules_fingerprint` SHA-256 en `crates/gittracer-core/src/modules/config.rs` (con unit tests cubriendo todos los casos borde de ADR-03 e `InvalidModuleConfig`)
- [X] T011 Crear el repositorio SQL `crates/gittracer-core/src/db/module_repo.rs` con operaciones de lectura/escritura idempotentes para `module_index_meta`, `modules`, `commit_modules`, `clusters` y `cluster_members` y exponer el módulo en `crates/gittracer-core/src/db/mod.rs`
- [X] T012 Integrar el poblamiento de `modules`, `commit_modules` y validación de `rules_fingerprint` en `crates/gittracer-core/src/indexer/mod.rs` (modo `Full`: reemplazo atómico; modo `Incremental`: `StaleIndexRequiresFull` si cambia `rules_fingerprint` o falta `module_index_meta`, en caso contrario upsert idempotente solo de commits nuevos)
- [X] T013 Crear `crates/gittracer-core/src/modules/mod.rs` y re-exportar APIs y tipos públicos en `crates/gittracer-core/src/lib.rs`

**Checkpoint**: Fundación lista — las migraciones, el mapeo ADR-03 y la indexación de módulos/huella funcionan y pueden probarse independientemente.

---

## Phase 3: User Story 1 - Descubrir y listar módulos del repositorio (Priority: P1) 🎯 MVP

**Goal**: Permitir listar todos los módulos detectados (explícitos, heurísticos y `root`) con conteos reales de commits y archivos.

**Independent Test**: Indexar `fixtures/repos/multi-module` y verificar que `list_modules()` y `gittracer module --list [--json]` devuelven los módulos esperados en orden determinista, incluyendo módulos explícitos vacíos (`0` commits / `0` archivos) y `root` (`is_root = true`).

### Implementation for User Story 1

- [X] T014 [US1] Implementar `list_modules(path: &Path) -> Result<Vec<ModuleSummary>, CoreError>` en `crates/gittracer-core/src/modules/mod.rs` ordenando por `is_root ASC, name ASC` e incluyendo módulos explícitos vacíos desde `modules.json` (`contracts/core-api.md`)
- [X] T015 [US1] Agregar subcomando `Commands::Module` con soporte para `--list` en `crates/gittracer-cli/src/cli.rs`, formateo humano (español, `NO_COLOR`) y JSON en `crates/gittracer-cli/src/output.rs`, y despacho en `crates/gittracer-cli/src/main.rs` (`contracts/cli-contract.md`)

### Tests for User Story 1

- [X] T016 [P] [US1] Añadir tests de integración para `list_modules()` (módulos por defecto, `root`, módulo explícito vacío y `NotIndexed`) en `crates/gittracer-core/tests/module_evolution.rs`
- [X] T017 [P] [US1] Añadir tests CLI para `gittracer module --list` (humano, `--json`, `NotIndexed` exit code `2`) en `crates/gittracer-cli/tests/module_cli.rs`

**Checkpoint**: `US1` completamente funcional y verificable de forma independiente (MVP mínimo de navegación por módulo).

---

## Phase 4: User Story 2 - Inspeccionar evolución causal de un módulo en un rango temporal (Priority: P1)

**Goal**: Exponer el historial cronológico y métricas agregadas de un módulo, marcando commits *cross-module*, atribuyendo renames inter-módulo al destino y manejando rangos vacíos o inválidos.

**Independent Test**: Ejecutar `module_evolution()` y `gittracer module <name> [--from] [--to] [--json]` sobre `multi-module` y verificar conteos, `cross_module = true`, `touched_modules`, rango vacío (exit `0`), `ModuleNotFound` (exit `2`) e `InvalidDateRange` (exit `1`).

### Implementation for User Story 2

- [X] T018 [US2] Implementar `module_evolution(path: &Path, module: &str, from: Option<&str>, to: Option<&str>) -> Result<ModuleEvolution, CoreError>` en `crates/gittracer-core/src/modules/mod.rs` reutilizando la validación de rangos UTC existente, calculando `cross_module` y `touched_modules` por commit, atribuyendo renames inter-módulo al módulo destino y retornando lista vacía con `commit_count = 0` en rangos válidos sin actividad (`contracts/core-api.md`)
- [X] T019 [US2] Ampliar `Commands::Module` en `crates/gittracer-cli/src/cli.rs`, `crates/gittracer-cli/src/output.rs` y `crates/gittracer-cli/src/main.rs` para aceptar `<name>`, `--from <UTC>`, `--to <UTC>` y validar exclusión mutua con `--list` (`contracts/cli-contract.md`)

### Tests for User Story 2

- [X] T020 [P] [US2] Añadir tests de integración de `module_evolution` (commits exclusivos, *cross-module*, rename inter-módulo, rango vacío `Ok`, `ModuleNotFound` e `InvalidDateRange`) en `crates/gittracer-core/tests/module_evolution.rs`
- [X] T021 [P] [US2] Añadir tests CLI para `gittracer module <name>` (salida humana con `[cross-module]`, `--json`, rango vacío exit `0`, módulo inexistente exit `2`, rango invertido exit `1`, exclusión `--list` + `<name>` exit `1`) en `crates/gittracer-cli/tests/module_cli.rs`

**Checkpoint**: `US1` y `US2` operativas de extremo a extremo.

---

## Phase 5: User Story 3 - Consultar ownership objetivo por módulo o ruta (Priority: P1)

**Goal**: Calcular y exponer ownership objetivo basado en commits únicos y archivos tocados agrupados por `author_email` normalizado en minúsculas, soportando módulos y rutas con seguimiento de renames.

**Independent Test**: Invocar `ownership_stats(Module | Path, from?, to?)` sobre `multi-module` y comprobar que `ownership_score` suma `100.0` (± `0.01`), consolida emails con distinta capitalización, separa emails distintos del mismo nombre, sigue renames en rutas y retorna `0`/vacío sin `NaN` en ausencia de actividad.

### Implementation for User Story 3

- [X] T022 [US3] Implementar la lógica pura de cálculo de ownership (`author_email.trim().to_ascii_lowercase()`, `display_name` más reciente, `commit_share_pct`, `file_touch_share_pct`, `ownership_score = 0.5 * commit_share_pct + 0.5 * file_touch_share_pct` y orden determinista) en `crates/gittracer-core/src/modules/ownership.rs` con unit tests de frontera (vacío, empate, mayúsculas)
- [X] T023 [US3] Implementar `ownership_stats(path: &Path, target: OwnershipTarget, from: Option<&str>, to: Option<&str>) -> Result<OwnershipSummary, CoreError>` en `crates/gittracer-core/src/modules/mod.rs` soportando `OwnershipTarget::Module` y `OwnershipTarget::Path` (resolviendo `file_id` con seguimiento de renames)
- [X] T024 [US3] Integrar la sección de ownership en la salida humana y el campo `ownership` en `--json` de `gittracer module <name>` en `crates/gittracer-cli/src/output.rs` y `crates/gittracer-cli/src/main.rs`

### Tests for User Story 3

- [X] T025 [P] [US3] Añadir tests de integración de `ownership_stats` (por módulo, por path siguiendo renames, emails mixtos, emails distintos del mismo nombre, rango vacío, módulo vacío y `PathNotFound`) en `crates/gittracer-core/tests/module_evolution.rs`
- [X] T026 [P] [US3] Verificar la tabla de ownership y payload JSON de `ownership` en `crates/gittracer-cli/tests/module_cli.rs`

**Checkpoint**: `US1`, `US2` y `US3` completas y testeadas.

---

## Phase 6: User Story 4 - Agrupación básica de commits relacionados (Priority: P2)

**Goal**: Agrupar commits relacionados por módulo, ventana temporal (7 días UTC por defecto) y `file_id`/rutas solapadas, persistiendo resultados deterministas en `clusters` y `cluster_members`.

**Independent Test**: Indexar `multi-module` dos veces (y reindexar incrementalmente) verificando que se generan clusters esperados sin LLM, con scores en `[0.0, 1.0]` y cero duplicados en `clusters`/`cluster_members`.

### Implementation for User Story 4

- [X] T027 [US4] Implementar agrupación determinista *single-linkage* (mismo módulo + ventana `DEFAULT_CLUSTER_WINDOW_DAYS = 7` + solapamiento de `file_id`, `cluster_id = clu-<16hex>`, etiqueta determinista sin LLM y `score` acotado en `[0.0, 1.0]`) en `crates/gittracer-core/src/modules/clustering.rs` con unit tests
- [X] T028 [US4] Conectar `clustering.rs` al flujo de `reindex` (en `Full` reemplaza clusters; en `Incremental` recalcula solo los módulos afectados) en `crates/gittracer-core/src/indexer/mod.rs` y exponer los clusters en `module_evolution` (`crates/gittracer-core/src/modules/mod.rs`) y en la salida humana/`--json` de `crates/gittracer-cli/src/output.rs`

### Tests for User Story 4

- [X] T029 [P] [US4] Añadir tests de integración de clustering determinista e idempotencia ante doble reindexación incremental (y detección de `StaleIndexRequiresFull` al cambiar `modules.json`) en `crates/gittracer-core/tests/module_evolution.rs`

**Checkpoint**: Todas las historias de usuario (`US1`–`US4`) implementadas y verificadas.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Verificación integral de compilación, calidad, smoke test y documentación antes de cerrar la spec.

- [X] T030 Ejecutar `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test --workspace` corrigiendo cualquier advertencia o error
- [X] T031 Ejecutar el smoke test de `specs/007-module-evolution-ownership/quickstart.md` contra `fixtures/repos/multi-module` verificando salidas humanas, `--json`, rango vacío y exit codes `0/1/2`
- [X] T032 [P] Actualizar `README.md` si corresponde documentando el nuevo subcomando `gittracer module` y el fixture `multi-module`
- [X] T033 Registrar estado final de `SPEC-007` (NSIS: `N/A — shell Tauri aún no implementado`), verificar `git status` limpio y dejar la rama `feature/007-module-evolution-ownership` lista para confirmación de merge `--no-ff` a `develop`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: Sin dependencias — inicia primero (crea rama `feature/*` y fixture `multi-module`).
- **Phase 2 (Foundational)**: Depende de Phase 1 — bloquea todas las historias de usuario (`US1`–`US4`).
- **Phase 3 (US1 — P1)**: Depende de Phase 2.
- **Phase 4 (US2 — P1)**: Depende de Phase 2 y extiende `Commands::Module` creado en US1.
- **Phase 5 (US3 — P1)**: Depende de Phase 2 y se integra en la salida de `gittracer module <name>` de US2.
- **Phase 6 (US4 — P2)**: Depende de Phase 2 y enriquece `module_evolution` (`US2`) e `indexer`.
- **Phase 7 (Polish)**: Depende de la finalización de `US1`–`US4`.

### Parallel Opportunities

- `T004` en paralelo tras `T003`.
- `T006`, `T007`, `T009` en paralelo con `T005`/`T008` cuando corresponda.
- Dentro de cada historia de usuario, las pruebas de integración (`module_evolution.rs`) y CLI (`module_cli.rs`) marcadas con `[P]` pueden escribirse en paralelo.
- `T032` (documentación) en paralelo durante la validación final.

---

## Implementation Strategy

### MVP First (Solo US1)
1. Completar Phase 1 (`multi-module`) + Phase 2 (esquema v6, ADR-03, `indexer`).
2. Completar Phase 3 (`US1`: `list_modules` + `gittracer module --list`).
3. Validar independientemente antes de avanzar a `US2`–`US4`.

### Incremental Delivery (Etapa 4 completa)
1. Commits atómicos locales por bloque verificado (`feat(fixture)`, `feat(db)`, `feat(modules)`, `feat(cli)`, `test(modules)`), siempre dentro de `feature/007-module-evolution-ownership` y sin `git push` automático.
2. Instalador NSIS: `N/A — shell Tauri aún no implementado` (aplica desde Etapa 5 / `SPEC-008`).
