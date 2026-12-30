---

description: "Task list for SPEC-005: Motor de Recuperación Híbrida y Explicación Causal"
---

# Tasks: Motor de Recuperación Híbrida y Explicación Causal (`SPEC-005`)

**Input**: Design documents from `/specs/005-hybrid-rag-causal-explain/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/core-api-contract.md`, `contracts/cli-contract.md`, `quickstart.md`

**Tests**: Obligatorios por Constitución VII y `gittracer-tests` (unit tests, integración real con `git2` + SQLite + `SqliteVectorStore` sobre `fixtures/repos/`, y tests de contrato CLI sin red externa).

**Organization**: Tareas agrupadas por fase fundacional y por historia de usuario (`US1`–`US4`) para permitir verificación independiente e incrementos atómicos.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Ejecutable en paralelo (archivos distintos, sin dependencias sobre tareas incompletas).
- **[Story]**: Historia de usuario asociada (`US1`, `US2`, `US3`, `US4`).
- Todas las descripciones incluyen rutas exactas de archivo.

## Path Conventions

- Core: `crates/gittracer-core/src/`, `crates/gittracer-core/tests/`
- CLI: `crates/gittracer-cli/src/`, `crates/gittracer-cli/tests/`
- Fixtures: `fixtures/repos/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Preparar la estructura base del módulo `retrieval` sin añadir dependencias externas.

- [ ] T001 Confirmar línea base verde (`cargo test --workspace`) y estructura de `crates/gittracer-core/src/retrieval/` (`mod.rs`, `validation.rs`, `scoring.rs`, `engine.rs`, `related.rs`) alineada con `specs/005-hybrid-rag-causal-explain/plan.md`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Tipos de dominio, errores tipados, parsing ISO-8601 UTC, validación, motor de scoring puro y helpers SQLite de lectura filtrada requeridos por todas las historias de usuario.

**⚠️ CRITICAL**: Ninguna historia de usuario puede comenzar hasta completar esta fase.

- [ ] T002 [P] Añadir variantes `CoreError::InvalidQuery` y `CoreError::InvalidDateRange` (más `code()` y `to_envelope()`) en `crates/gittracer-core/src/error.rs` conforme a `data-model.md` §5
- [ ] T003 [P] Implementar `parse_iso8601_to_unix_seconds` y `parse_date_bound_utc` (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SSZ` y offsets `±HH:MM` normalizados a UTC, rechazando fechas inválidas con `CoreError::InvalidDateRange`) con unit tests en `crates/gittracer-core/src/time_utc.rs`
- [ ] T004 [P] Definir constantes de recuperación (`DEFAULT_RETRIEVAL_LIMIT`, `MAX_RETRIEVAL_LIMIT`, `MAX_QUERY_LEN_BYTES`, pesos base y umbrales de confianza) y tipos serializables (`ConfidenceLevel`, `RetrievalStatus`, `RetrievalIndexState`, `EvidenceGranularity`, `EvidenceSource`, `RetrievalFilters`, `RelatedTarget`, `PartialScores`, `SignalWeights`, `Evidence`, `RetrievalResult`, `RelatedCommit`) en `crates/gittracer-core/src/model.rs` citando campos restringidos en `data-model.md` (`RetrievalFilters.path`, `RetrievalFilters.follow_renames`, `RetrievalFilters.author`, `RetrievalFilters.from`, `RetrievalFilters.to`, `RetrievalFilters.limit`, `RelatedTarget`, `PartialScores.vector`, `PartialScores.structural`, `PartialScores.lineage`, `PartialScores.temporal`, `Evidence.commit_hash`, `Evidence.score`, `RetrievalResult.items`, `RetrievalResult.confidence`, `RetrievalResult.status`, `RetrievalResult.index_state`, `RetrievalResult.weights_used`, `RelatedCommit.shared_file_ids`, `RelatedCommit.score`)
- [ ] T005 Implementar validación de consulta (`validate_query`), límite (`validate_limit` en `1..=50`) y rango temporal (`validate_date_range`, exigiendo `from <= to`) con unit tests en `crates/gittracer-core/src/retrieval/validation.rs` (depende de T002, T003, T004)
- [ ] T006 [P] Implementar puntuación léxica acotada, señal temporal UTC, renormalización de pesos (`SignalWeights`), umbrales de `ConfidenceLevel` (incluyendo tope `Medium` cuando `index_state == Stale`), determinación de `EvidenceSource` y comparador determinista de desempate (`score DESC` → `structural + lineage DESC` → `commit_time DESC` → `commit_hash ASC`) con unit tests en `crates/gittracer-core/src/retrieval/scoring.rs` (depende de T004)
- [ ] T007 Añadir helpers SQLite de solo lectura para prefiltro duro (`resolve_file_ids_for_path`, `load_filtered_commits`, `load_commit_files_for_commits`, `count_commits_for_repo`) evitando consultas `N+1` en `crates/gittracer-core/src/db/queries.rs` (depende de T004)

**Checkpoint**: Base lista — implementación de historias de usuario puede comenzar.

---

## Phase 3: User Story 1 - Consulta Causal en Lenguaje Natural con Evidencia Verificable (Priority: P1) 🎯 MVP

**Goal**: Exponer `explain_query` / `explain_query_with_provider` en `gittracer-core` y `gittracer explain <query>` en `gittracer-cli` retornando `RetrievalResult` determinista con `Evidence`, `partial_scores`, `score` y `confidence`.

**Independent Test**: Indexar `simple-linear` con `DeterministicLocalProvider`, invocar `explain_query` y `gittracer explain "<query>"` (humano, `--json`, `--verbose`) y verificar `commit_hash` reales en SQLite, scores en `[0.0, 1.0]`, determinismo y exit code `0`.

### Implementation for User Story 1

- [ ] T008 [US1] Implementar pipeline híbrido principal (`explain_query_internal`: verificación de `NotIndexed`, estado de índice y compatibilidad vectorial `VectorIndexIncompatible`, `VectorStore::search` único, cruce `O(C)` con candidatos, verificación SQLite de cada `Evidence`, ensamblado de `RetrievalResult`) en `crates/gittracer-core/src/retrieval/engine.rs` (depende de T005, T006, T007)
- [ ] T009 [US1] Exponer `explain_query` (con `EmbeddingConfig::from_env()` y fallback `DeterministicLocalProvider`), `explain_query_with_provider` y constantes en `crates/gittracer-core/src/retrieval/mod.rs`, y reexportar en `crates/gittracer-core/src/lib.rs` (depende de T008)
- [ ] T010 [P] [US1] Añadir subcomando `Commands::Explain { query, path, author, from, to, limit }` en `crates/gittracer-cli/src/cli.rs` conforme a `contracts/cli-contract.md`
- [ ] T011 [P] [US1] Actualizar mapeo de exit codes (`InvalidQuery` e `InvalidDateRange` → `1`, `VectorIndexIncompatible` → `2`) y su unit test en `crates/gittracer-cli/src/exit_codes.rs`
- [ ] T012 [P] [US1] Implementar formateadores `write_explain_success` (salida humana respetando `NO_COLOR`, modo `--verbose` con `partial_scores` y `weights_used`, y salida `--json`) en `crates/gittracer-cli/src/output.rs`
- [ ] T013 [US1] Conectar handler `run_explain` en `crates/gittracer-cli/src/main.rs` emitiendo aviso por `stderr` ante `index_state == stale` (depende de T009, T010, T011, T012)

### Tests for User Story 1

- [ ] T014 [P] [US1] Crear tests de integración de `explain_query` (evidencia real en SQLite, scores en `[0,1]`, determinismo en ejecuciones repetidas, `merge-commit`, ausencia de mutación en disco) en `crates/gittracer-core/tests/retrieval_integration.rs`
- [ ] T015 [P] [US1] Crear tests de contrato CLI para `gittracer explain` (salida humana, `--json`, `--verbose`, `NO_COLOR`, exit code `0`, `InvalidQuery` exit `1`) en `crates/gittracer-cli/tests/cli_explain.rs`

**Checkpoint**: `US1` funcional y verificable de forma independiente (MVP mínimo de `SPEC-005`).

---

## Phase 4: User Story 2 - Filtrado Estructural Estricto y Aislamiento con Seguimiento de Renames (Priority: P1)

**Goal**: Garantizar aislamiento duro (`AND`) por `--path` (siguiendo renames vía `file_id` en `file_path_history`), `--author` (insensible a mayúsculas) y rango UTC (`--from`/`--to`) sin contaminación cruzada.

**Independent Test**: Sobre `with-renames`, consultar con `--path <ruta-actual>` y `--path <ruta-historica>` verificando el mismo `file_id`, `path_at_commit` correcto en cada evento y 0% de commits de otros archivos; validar intersección con `--author`, `--from` y `--to`.

### Implementation for User Story 2

- [ ] T016 [US2] Validar y refinar en `crates/gittracer-core/src/retrieval/engine.rs` la resolución de `RetrievalFilters.path` con `RetrievalFilters.follow_renames` (`data-model.md` §3), intersección `AND` con `author`, `from` y `to`, `PathNotFound` si no existe en `files`/`file_path_history`, y propagación de `path_at_commit` + `file_id` en cada `Evidence`

### Tests for User Story 2

- [ ] T017 [P] [US2] Añadir tests de integración en `crates/gittracer-core/tests/retrieval_integration.rs` cubriendo: filtro `--path` actual vs histórica en `with-renames`, 0% contaminación entre `file_id`s, combinación `AND` de `author` + `[from, to]` (incluyendo extremos semiabiertos), `PathNotFound` para ruta inexistente, e intersección vacía con `items: []` y `"no encontrado"`
- [ ] T018 [P] [US2] Añadir tests CLI en `crates/gittracer-cli/tests/cli_explain.rs` cubriendo `--path`, `--author`, `--from`, `--to`, `--limit`, `InvalidDateRange` (exit `1`) y `PathNotFound` (exit `2`)

**Checkpoint**: `US1` y `US2` cumplen aislamiento estricto y seguimiento de renames.

---

## Phase 5: User Story 3 - Política Estricta Anti-Alucinación ante Falta de Evidencia o Índice Incompleto (Priority: P1)

**Goal**: Asegurar respuestas honestas (`"no encontrado"` / `"índice incompleto"`, `confidence: low`), degradación controlada sin vectores (`no_vectors`), tope `confidence <= medium` cuando `stale` y error explícito ante `VectorIndexIncompatible`.

**Independent Test**: Ejecutar consultas sobre: repo no indexado (`NotIndexed`), índice vacío (`empty`), índice con commits sin embeddings (`no_vectors`), índice `stale` (commit nuevo tras indexar), espacio vectorial incompatible (`VectorIndexIncompatible`) y query sin coincidencias.

### Implementation for User Story 3

- [ ] T019 [US3] Verificar y completar en `crates/gittracer-core/src/retrieval/engine.rs` los casos `Empty`, `NoVectors` (renormalización de pesos sin señal `vector`), `Stale` (tope `confidence <= Medium` con `stale_reason`), `NotFound` (`"no encontrado"`), `IncompleteIndex` (`"índice incompleto"`) y rechazo `VectorIndexIncompatible`

### Tests for User Story 3

- [ ] T020 [P] [US3] Añadir tests de integración anti-alucinación en `crates/gittracer-core/tests/retrieval_integration.rs` para `NotIndexed`, índice `empty`, índice `no_vectors`, índice `stale` (tope `medium`), `VectorIndexIncompatible` y consulta sin coincidencias (`items: []`, `confidence: low`, `"no encontrado"`)
- [ ] T021 [P] [US3] Añadir tests CLI en `crates/gittracer-cli/tests/cli_explain.rs` verificando aviso `stale` por `stderr`, exit `0` con `"no encontrado"`/`"índice incompleto"` y exit `2` para `NotIndexed` y `VectorIndexIncompatible`

**Checkpoint**: `US1`, `US2` y `US3` (todas las historias P1) están completas y verificadas.

---

## Phase 6: User Story 4 - Descubrimiento de Commits Relacionados (`related_commits`) (Priority: P2)

**Goal**: Implementar `related_commits` / `related_commits_with_provider` aceptando `RelatedTarget::Commit` o `RelatedTarget::Path`, excluyendo el propio commit de entrada, respetando `limit` (`1..=50`, default `10`) y orden determinista.

**Independent Test**: Invocar `related_commits` sobre `with-renames` y `merge-commit` con un `commit_hash` y con un `path`, comprobando exclusión del commit fuente, `shared_file_ids`, `reasons`, `limit` y errores `CommitNotFound`/`PathNotFound`/`InvalidCommitHash`.

### Implementation for User Story 4

- [ ] T022 [US4] Implementar `related_commits_internal` en `crates/gittracer-core/src/retrieval/related.rs` (soporte `RelatedTarget::Commit` y `RelatedTarget::Path`, exclusión del commit propio, solapamiento de `file_id`, similitud vectorial si existe, cercanía temporal y etiquetas `reasons` en español) y reexportar `related_commits` / `related_commits_with_provider` en `crates/gittracer-core/src/retrieval/mod.rs` y `crates/gittracer-core/src/lib.rs` (depende de T008)

### Tests for User Story 4

- [ ] T023 [P] [US4] Añadir tests de integración para `related_commits` (`Commit`, `Path` siguiendo renames, exclusión del propio hash, `limit`, orden determinista, `CommitNotFound`, `PathNotFound`, `InvalidCommitHash`) en `crates/gittracer-core/tests/retrieval_integration.rs`

**Checkpoint**: Todas las historias (`US1`–`US4`) están completas e independientemente verificadas.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Verificación integral de compilación, estilo, tests, `quickstart.md` y documentación.

- [ ] T024 Ejecutar `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test --workspace`, corrigiendo cualquier advertencia o fallo
- [ ] T025 Ejecutar validación end-to-end de `specs/005-hybrid-rag-causal-explain/quickstart.md` contra un repo fixture real (salida humana, `--json`, `--verbose`, filtros, `"no encontrado"` y errores `exit 1/2`)
- [ ] T026 Revisar y actualizar `README.md` si es necesario para documentar el nuevo subcomando `gittracer explain <query>` y el estado de `SPEC-005`

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: Sin dependencias.
- **Phase 2 (Foundational)**: Depende de Phase 1 — **bloquea** todas las historias.
- **Phase 3 (US1, P1)**: Depende de Phase 2.
- **Phase 4 (US2, P1)**: Depende de T008 (Phase 3 engine base).
- **Phase 5 (US3, P1)**: Depende de T008 (Phase 3 engine base); puede ejecutarse en paralelo con tests de US2 una vez estable `engine.rs`.
- **Phase 6 (US4, P2)**: Depende de T008 (reutiliza helpers de carga y scoring).
- **Phase 7 (Polish)**: Depende de todas las fases anteriores.

### Parallel Opportunities

- Phase 2: `T002`, `T003`, `T004` en paralelo; luego `T005`, `T006`, `T007` en paralelo.
- Phase 3: `T010`, `T011`, `T012` en paralelo mientras se completa `T008`/`T009`; luego `T014` y `T015` en paralelo.
- Phases 4–6: tests de integración y CLI (`T017`/`T018`, `T020`/`T021`, `T023`) marcados `[P]` por archivo independiente.

---

## Implementation Strategy

1. Completar **Phase 1 + Phase 2** (fundación determinista, tipos, errores, `time_utc`, `scoring`, `queries`) y verificar compilación + unit tests → commit atómico.
2. Completar **Phase 3 (`US1`)** (MVP: `explain_query` + `gittracer explain` + tests) y verificar → commit atómico.
3. Completar **Phase 4 (`US2`) + Phase 5 (`US3`)** (aislamiento de filtros/renames + anti-alucinación/`stale`/`no_vectors`/`VectorIndexIncompatible`) y verificar → commit atómico.
4. Completar **Phase 6 (`US4`)** (`related_commits` + tests) y verificar → commit atómico.
5. Completar **Phase 7** (`fmt`, `clippy`, `test`, `quickstart.md`, `README.md`) y verificar → commit atómico final.
