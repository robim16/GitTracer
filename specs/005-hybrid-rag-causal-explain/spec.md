# Feature Specification: Motor de Recuperación Híbrida y Explicación Causal (`SPEC-005`)

**Feature Branch**: `feature/005-hybrid-rag-causal-explain`

**Created**: 2026-12-30

**Status**: Draft

**Etapa del Plan**: Etapa 2 — Knowledge queries + RAG v1 (Semanas 4–6, parte 2)

**Precondición**: `SPEC-004` (`004-vector-store-embeddings-pipeline`) Done

**Skills de Referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`

**Input**: User description: "Genera el spec para SPEC-005 (Etapa 2 — Knowledge queries + RAG v1, parte 2): motor de recuperación híbrida y multi-granular del Knowledge Layer combinando similitud vectorial con filtros estructurales (`path`, `author`, rango temporal UTC), linaje (`file_id` incluyendo renames) y señal temporal; operación Core `explain_query(natural_language, filters?) -> RetrievalResult` (con `Evidence`, scores parciales por señal y `confidence: low|medium|high`) y `related_commits`; política estricta anti-alucinación ('no encontrado' / 'índice incompleto' o `low` sin inventar commits ni rutas); y comando CLI `gittracer explain <query>` con filtros por ruta, autor y fechas."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Consulta Causal en Lenguaje Natural con Evidencia Verificable (Priority: P1)

Como desarrollador que investiga el historial de un repositorio local, quiero hacer una pregunta en lenguaje natural desde el núcleo de conocimiento o la línea de comandos (`gittracer explain <query>`) y recibir una lista ordenada de evidencias verificables (hash de commit, rutas, autor, fecha UTC, fragmento real, scores parciales por señal y nivel de confianza `low|medium|high`), para comprender por qué existe un cambio sin depender de memoria humana ni de respuestas inventadas.

**Why this priority**: Es el núcleo del pilar **Pasado** de gitTracer (comprensión semántica y causal basada en evidencia real recuperada del índice local) y habilita tanto el flujo de CLI como las futuras capas de chat, UI y MCP.

**Independent Test**: Indexar un repositorio fixture (`simple-linear` o `with-renames`) con embeddings deterministas locales, ejecutar `explain_query` y `gittracer explain "<pregunta>"` (en formato humano y `--json`), y verificar que cada evidencia retorne un `commit_hash` existente en SQLite, scores parciales coherentes en `[0, 1]` y nivel de confianza acorde a los umbrales definidos.

**Acceptance Scenarios**:

1. **Given** un repositorio indexado con commits y vectores consistentes, **When** el usuario ejecuta `explain_query` o `gittracer explain "<query>"`, **Then** el sistema devuelve un `RetrievalResult` ordenado de forma determinista con `items` de `Evidence` (hash de commit, `path`/`path_at_commit` si aplica, `file_id`, autor, fecha UTC, fragmento real del mensaje o `diff_summary`, `source`, scores parciales y `score` final) y `confidence` (`low|medium|high`).
2. **Given** el usuario ejecuta `gittracer explain "<query>" --json`, **When** la consulta es válida, **Then** la salida se escribe por `stdout` en JSON tipado serializable con código de salida `0`, y los errores se envían por `stderr`.
3. **Given** el usuario ejecuta `gittracer explain "<query>" --verbose`, **When** existen resultados, **Then** la salida humana muestra el desglose de scores parciales por señal (`vector`, `structural`, `lineage`, `temporal`) y el estado del índice.

---

### User Story 2 - Filtrado Estructural Estricto y Aislamiento con Seguimiento de Renames (Priority: P1)

Como desarrollador que investiga un archivo, autor o ventana temporal específica, quiero restringir la consulta causal con filtros (`--path`, `--author`, `--from`, `--to`, `--limit`) y tener la garantía de que el sistema sigue el linaje completo del archivo (`file_id` incluyendo renames) sin contaminar los resultados con commits de otros archivos ni de otros rangos.

**Why this priority**: Sin aislamiento estricto por ruta, autor y fecha, la recuperación semántica pierde precisión en repositorios reales y rompe la trazabilidad cuando un archivo fue renombrado.

**Independent Test**: Sobre el fixture `with-renames`, ejecutar consultas filtrando por la ruta actual y por una ruta histórica del mismo archivo; verificar que ambos filtros resuelvan el mismo `file_id`, devuelvan únicamente commits de ese linaje y excluyan por completo commits de otros archivos.

**Acceptance Scenarios**:

1. **Given** un repositorio indexado con renames (`with-renames`), **When** el usuario consulta con `--path <ruta-actual>` o `--path <ruta-historica>`, **Then** el sistema resuelve el `file_id` en `file_path_history` (`follow_renames = true` por defecto), incluye commits previos y posteriores al rename con su `path_at_commit`, y no devuelve commits de ningún otro `file_id`.
2. **Given** un repositorio indexado con múltiples autores y fechas, **When** el usuario combina `--author`, `--from` y `--to` (UTC), **Then** únicamente se retornan evidencias que cumplan todos los filtros activos simultáneamente (intersección lógica `AND`).
3. **Given** una ruta que sí existe en el historial indexado pero no tiene commits que cumplan el resto de filtros (p. ej. rango temporal disjunto o autor distinto), **When** el usuario ejecuta la consulta, **Then** el sistema responde con éxito (`exit 0`), `items: []`, `confidence: low` y mensaje explícito `"no encontrado"`.

---

### User Story 3 - Política Estricta Anti-Alucinación ante Falta de Evidencia o Índice Incompleto (Priority: P1)

Como desarrollador que confía en gitTracer para tomar decisiones sobre el código, quiero que el sistema nunca invente commits, rutas ni autorías cuando no haya coincidencias, cuando el índice esté vacío, `stale` o le falten embeddings; en su lugar, debe informar explícitamente `"no encontrado"` o `"índice incompleto"` con confianza `low` (o acotada a `medium` si el índice está `stale`).

**Why this priority**: La veracidad basada en evidencia es un principio constitucional no negociable de gitTracer; cualquier respuesta inventada invalida el valor del producto.

**Independent Test**: Consultar un repositorio con índice vacío, con índice `stale` (commit nuevo no indexado), sin embeddings generados y con una consulta sin relación con el historial; comprobar que el resultado nunca contenga hashes o rutas inexistentes y reporte el estado exacto del índice y la confianza correspondiente.

**Acceptance Scenarios**:

1. **Given** un repositorio indexado cuyo historial no contiene evidencia relevante para la consulta, **When** el usuario ejecuta `explain_query`, **Then** el sistema devuelve `items: []` (o solo coincidencias reales con score bajo), `confidence: low` y estado/mensaje `"no encontrado"` sin fabricar commits ni rutas.
2. **Given** un repositorio con índice SQLite existente pero vacío o sin embeddings, **When** el usuario ejecuta `explain_query`, **Then** el sistema no falla con `NotIndexed`; degrada a coincidencia estructural cuando sea posible, marca el estado como incompleto (`incomplete`), informa `"índice incompleto"` cuando no haya evidencia suficiente y limita la confianza según la evidencia real disponible.
3. **Given** un repositorio cuyo índice está marcado como `stale` por cambios externos o commits nuevos en `HEAD`, **When** el usuario ejecuta `explain_query`, **Then** el sistema incluye la advertencia de índice `stale` en la respuesta y acota `confidence` como máximo a `medium` aunque el score numérico supere `0.75`.

---

### User Story 4 - Descubrimiento de Commits Relacionados (`related_commits`) (Priority: P2)

Como desarrollador que ya identificó un commit o archivo de interés, quiero consultar `related_commits(target, limit)` para descubrir otros commits conectados por linaje (`file_id`), similitud vectorial y cercanía temporal, con el fin de rastrear el contexto completo de un cambio.

**Why this priority**: Complementa `explain_query` habilitando exploración causal horizontal y preparando las bases para clustering visual y regresión selectiva en etapas posteriores.

**Independent Test**: Invocar `related_commits` pasando un `commit_hash` válido y un `path` válido sobre un repositorio fixture indexado; verificar que el commit de entrada se excluya de los resultados, que se respete `limit` (por defecto `10`, máximo `50`) y que los resultados estén ordenados determinísticamente.

**Acceptance Scenarios**:

1. **Given** un `commit_hash` presente en el índice, **When** se invoca `related_commits(hash, limit)`, **Then** el sistema retorna hasta `limit` commits relacionados (excluyendo el propio `hash`), priorizados por combinación de solapamiento de `file_id`, similitud vectorial y cercanía temporal.
2. **Given** un `path` presente en el historial indexado, **When** se invoca `related_commits(path, limit)`, **Then** el sistema resuelve su `file_id` (siguiendo renames) y retorna hasta `limit` commits relacionados al linaje de ese archivo con sus scores parciales.

---

### Edge Cases

- **Índice inexistente**: Consultar un repositorio que nunca fue indexado retorna error tipado `NotIndexed` (CLI exit `2`).
- **Índice vacío, `stale` o sin embeddings**: No falla con error fatal; incluye `index_state` / `warnings` en `RetrievalResult`, degrada a señal estructural si faltan vectores y nunca inventa evidencia.
- **Query vacía o solo espacios**: Error de validación `InvalidQuery` (CLI exit `1`).
- **Query excesivamente larga**: Error de validación `InvalidQuery` (CLI exit `1`) si supera el límite máximo documentado para evitar sobrecarga innecesaria del embedder.
- **Rango de fechas inválido**: Fecha sin formato ISO 8601 UTC / zona explícita o `from > to` retorna `InvalidDateRange` (CLI exit `1`).
- **Filtro `path` inexistente**: Si la ruta normalizada no existe en `files` ni en `file_path_history`, retorna `PathNotFound` (CLI exit `2`).
- **Filtro `path` válido pero sin intersección**: Si la ruta existe en el historial pero no coincide con `author`, `from`/`to` o la consulta, retorna éxito (exit `0`) con `items: []`, `confidence: low` y mensaje `"no encontrado"`.
- **Renames en filtro `path`**: Filtrar por ruta actual o por ruta histórica expande al mismo `file_id` (`follow_renames = true` por defecto), devolviendo cada evidencia con su `path_at_commit`.
- **Empate exacto de score**: Se desempata de forma determinista por: (1) mayor señal estructural/linaje combinada, (2) fecha de commit UTC más reciente (`commit_time DESC`), y (3) `commit_hash` lexicográfico ascendente.
- **Espacio vectorial incompatible**: Si el `VectorStore` persistido pertenece a otro proveedor, modelo o dimensionalidad, retorna `VectorIndexIncompatible` (CLI exit `2` al requerir reindexación vectorial), sin mezclar espacios vectoriales ni degradar silenciosamente.
- **Límite `limit` fuera de rango**: `limit == 0` o `limit > MAX_LIMIT` (`50`) se rechaza con error de validación (CLI exit `1`); si se omite, se usa el valor por defecto (`10`).
- **Ausencia de cambios en disco**: `explain_query`, `related_commits` y `gittracer explain` son estrictamente de solo lectura y nunca modifican el working tree ni `.git`.

## Reglas de Negocio e Invariantes

- **RN-01 — Ponderación Híbrida Determinista**: La puntuación final `score` en `[0.0, 1.0]` fusiona cuatro señales con pesos por defecto documentados en el contrato:
  - Similitud vectorial (`vector`): `0.55`
  - Coincidencia estructural (`structural`: path, author, rango temporal, coincidencia léxica acotada en mensaje/resumen): `0.25`
  - Linaje (`lineage`: pertenencia al mismo `file_id` a través de renames): `0.15`
  - Señal temporal (`temporal`: proximidad a la ventana temporal solicitada o recencia cuando la consulta es temporal): `0.05`
  Cuando una señal no aplica (p. ej. no hay vectores disponibles o no hay referencia temporal), los pesos de las señales aplicables se **renormalizan** para sumar `1.0`.
- **RN-02 — Umbrales de Confianza (`confidence`)**:
  - `high`: `top_score >= 0.75`, respaldado por al menos una señal semántica (`vector`) o estructural (`structural`) fuerte, **y** el índice **no** está en estado `stale` crítico.
  - `medium`: `0.45 <= top_score < 0.75`, **o** `top_score >= 0.75` cuando el índice está marcado como `stale` (en cuyo caso `confidence` se acota como máximo a `medium`).
  - `low`: `top_score < 0.45`, `items` está vacío, o el índice no contiene evidencia suficiente.
- **RN-03 — Invariante Anti-Alucinación (NO NEGOCIABLE)**: Toda entrada de `Evidence` en `RetrievalResult` **DEBE** referenciar un `commit_hash` (y `path` / `file_id` cuando aplique) verificado en SQLite local. Si no existe evidencia suficiente, el sistema responde explícitamente `"no encontrado"` o `"índice incompleto"` con `confidence: low`. Queda **PROHIBIDO** fabricar commits, rutas, autores o invocar un LLM externo desde `gittracer-core`.
- **RN-04 — Aislamiento Estricto por Filtros**: Cuando se especifican filtros (`path`, `author`, `from`, `to`), el filtrado actúa como **compuerta dura (`AND`)**: ninguna evidencia fuera del conjunto permitido puede aparecer en el resultado, independientemente de cuán alta sea su similitud vectorial.
- **RN-05 — Seguimiento de Linaje (`file_id`)**: Por defecto (`follow_renames = true`), todo filtro `path` se normaliza relativo a la raíz del repositorio y se resuelve contra `file_path_history` para abarcar todas las rutas históricas y actuales del mismo `file_id`.
- **RN-06 — Multi-granularidad Extensible**: Cada `Evidence` declara su granularidad (`granularity`: `commit` o `commit_file` en v1), conservando el vínculo a `commit_hash` y `file_id` para permitir escalar hacia `module` y `cluster` en `SPEC-007` sin romper el contrato.
- **RN-07 — Determinismo de Ranking**: Dada la misma base SQLite, el mismo espacio vectorial, la misma consulta y los mismos filtros, el orden y las puntuaciones retornadas deben ser idénticos en ejecuciones repetidas.
- **RN-08 — Local-First y Solo Lectura**: Toda recuperación se ejecuta localmente contra SQLite y `VectorStore` sin requerir red ni acceder a servicios externos (salvo si el usuario configuró explícitamente un `EmbeddingProvider` externo fuera del modo offline). Ninguna operación de `SPEC-005` realiza mutaciones sobre Git ni el working tree.
- **RN-09 — Seguridad `preview`/`apply`**: **N/A (solo lectura)** — `SPEC-005` no expone ni ejecuta mutaciones del repositorio; todas sus operaciones son estrictamente de consulta.

## Casos Borde y Comportamientos Límite

1. **Índice vacío tras `index` en repo sin commits o recién inicializado**: Devuelve `RetrievalResult` con `items: []`, `confidence: low`, indicador de estado `incomplete` / mensaje `"índice incompleto"`.
2. **Índice con commits en SQLite pero cero embeddings generados**: Degrada a búsqueda estructural/linaje/temporal renormalizando pesos; si no encuentra coincidencias relevantes devuelve `"no encontrado"` / `"índice incompleto"` con `confidence: low`.
3. **Índice `stale` con commits nuevos en `HEAD` no indexados**: Consulta los commits ya indexados, incluye `index_state: stale` (con `stale_reason` si existe) y acota `confidence` máximo a `medium`.
4. **Filtros `author` con diferencias de mayúsculas/minúsculas o coincidencia parcial**: Se normaliza de forma determinista para coincidencia insensible a mayúsculas contra nombre o correo indexado del autor, manteniendo el valor real del commit en la respuesta.
5. **Rango temporal con un solo extremo (`--from` sin `--to`, o `--to` sin `--from`)**: Se interpreta como intervalo semiabierto inclusivo en UTC (`>= from` o `<= to`).
6. **Commit de merge**: Participa en la recuperación con su metadata real (`is_merge`), sin duplicar evidencias para el mismo `(commit_hash, path)`.
7. **Fragmentos truncados**: El campo `fragment` de `Evidence` proviene del mensaje de commit o `diff_summary` acotado (ya truncado en `SPEC-004`), evitando exponer diffs masivos.

## Errores Esperados y Manejo de Fallos

| Código de error (`CoreError`) | Cuándo ocurre | Exit code CLI | Mensaje / Recuperación al usuario (español) |
|---|---|---|---|
| `NotIndexed` | El repositorio no ha sido indexado aún en SQLite local. | `2` | Informa que el repositorio no está indexado e indica ejecutar `gittracer index`. |
| `PathNotFound` | El filtro `--path` o target de `related_commits` no existe ni en `files` ni en `file_path_history`. | `2` | Indica la ruta normalizada no encontrada en el historial indexado. |
| `CommitNotFound` | El `commit_hash` solicitado en `related_commits` no existe en el índice local. | `2` | Indica el hash ausente y sugiere ejecutar `gittracer index` si es reciente. |
| `InvalidQuery` *(nuevo)* | La consulta es vacía, solo espacios o excede la longitud máxima permitida. | `1` | Explica el motivo de validación de la consulta sin tocar el índice. |
| `InvalidDateRange` *(nuevo)* | `--from` o `--to` no tiene formato UTC/ISO 8601 válido o `from > to`. | `1` | Indica el formato esperado (ISO 8601 UTC / zona explícita) y la invalidez del rango. |
| `InvalidPath` | Ruta vacía, absoluta fuera del repo o intento de traversal (`..`). | `1` | Reutiliza el error de normalización existente de `SPEC-001`. |
| `InvalidCommitHash` | Hash de commit mal formado o prefijo ambiguo en `related_commits`. | `1` | Reutiliza el error existente de `SPEC-003`. |
| `VectorIndexIncompatible` | El espacio vectorial persistido no coincide con el proveedor/modelo/dimensionalidad solicitados. | `2` | Indica incompatibilidad de espacio vectorial y sugiere reconstruir el índice vectorial; **no** mezcla espacios ni falla silenciosamente. |
| `EmbeddingProviderError` / `VectorStoreError` | Falla al calcular el embedding de la consulta o al leer el store vectorial. | `10` | Reporta el error estructurado sin filtrar secretos ni producir `panic`. |
| `IndexCorrupted` / `UnsupportedSchemaVersion` | Base SQLite dañada o versión de esquema futura. | `10` | Reutiliza los errores existentes de `SPEC-002`. |

*Nota*: Todas las respuestas de error en CLI `--json` utilizan el `ErrorEnvelope` estándar estampado con `CORE_API_VERSION`. Ninguna falla puede generar `panic` en los límites de `gittracer-core`.

## Requirements *(mandatory)*

### Functional Requirements

#### Contratos Core (`gittracer-core`)

- **FR-001**: El Core **DEBE** exponer la operación `explain_query(repo, natural_language, filters?) -> Result<RetrievalResult, CoreError>` (solo lectura, serializable en JSON y libre de `panic`).
- **FR-002**: El Core **DEBE** exponer la operación `related_commits(repo, target, limit?) -> Result<Vec<RelatedCommit>, CoreError>` aceptando un `commit_hash` o un `path` normalizado (`RelatedTarget`), excluyendo el propio commit de entrada cuando aplique y usando `limit` por defecto `10` (máximo `50`).
- **FR-003**: El tipo `RetrievalFilters` **DEBE** soportar `path` (con `follow_renames: bool` por defecto `true`), `author`, `from` (UTC), `to` (UTC) y `limit` (por defecto `10`, máximo `50`).
- **FR-004**: El tipo `RetrievalResult` **DEBE** incluir:
  - `query`: consulta normalizada recibida.
  - `items`: lista ordenada de `Evidence`.
  - `confidence`: `low | medium | high`.
  - `status`: indicador explícito (`ok | not_found | incomplete_index`).
  - `message`: mensaje breve localizado en español (p. ej. `"no encontrado"`, `"índice incompleto"` cuando aplique).
  - `index_state`: estado del índice consultado (`fresh | stale | empty | no_vectors`), incluyendo `stale_reason` si está `stale`.
  - `weights_used`: pesos efectivamente aplicados tras renormalización.
  - `total_candidates`: cantidad de candidatos evaluados antes de aplicar `limit`.
- **FR-005**: Cada `Evidence` **DEBE** incluir `commit_hash`, `commit_time` (UTC), `author_name`, `author_email`, `path_at_commit` (opcional), `file_id` (opcional), `granularity` (`commit | commit_file`), `source` (`vector | structure | hybrid`), `fragment` (texto real truncado), `score` final en `[0.0, 1.0]` y `partial_scores` (`vector`, `structural`, `lineage`, `temporal`).
- **FR-006**: El motor híbrido **DEBE** ejecutar recuperación combinando similitud vectorial (vía trait `VectorStore` y `EmbeddingProvider` de `SPEC-004`), filtros estructurales (`path`, `author`, rango UTC), linaje (`file_id` desde `file_path_history`) y señal temporal, aplicando las reglas de ponderación y renormalización **RN-01** y desempate determinista.
- **FR-007**: El motor **DEBE** garantizar aislamiento absoluto de filtros (**RN-04**): ningún resultado fuera de `path` (incluyendo su linaje `file_id`), `author` o `[from, to]` puede incluirse en `items`.
- **FR-008**: El motor **DEBE** aplicar la política anti-alucinación (**RN-03**), verificando que todo `commit_hash` y ruta devueltos existan en SQLite local y acotando `confidence` según **RN-02** (incluyendo el tope `medium` cuando el índice esté `stale`).
- **FR-009**: El Core **DEBE** extender `CoreError` con `InvalidQuery` e `InvalidDateRange` preservando los códigos existentes y serialización vía `ErrorEnvelope`.
- **FR-010**: La recuperación de `explain_query` y `related_commits` **NO DEBE** realizar shell-out a `git`, **NO DEBE** invocar LLMs externos ni contener prompts de LLM, y **NO DEBE** modificar el working tree ni `.git`.

#### Interfaz CLI (`gittracer-cli`)

- **FR-011**: La CLI **DEBE** implementar `gittracer explain <query>` aceptando los flags:
  - `--path <path>`
  - `--author <author>`
  - `--from <iso-utc>`
  - `--to <iso-utc>`
  - `--limit <n>`
  - Flags globales existentes: `--repo <path>`, `--json`, `--verbose` (y respeto a `NO_COLOR`).
- **FR-012**: En salida humana por defecto, `gittracer explain` **DEBE** mostrar cabecera con `confidence`, estado del índice (advirtiendo si es `stale` o `incomplete`), y lista ordenada de evidencias con hash corto, fecha UTC, autor, `path_at_commit` y fragmento real; con `--verbose` **DEBE** incluir `partial_scores` y `weights_used`.
- **FR-013**: Cuando no existan coincidencias suficientes, la salida humana **DEBE** mostrar claramente `"no encontrado"` o `"índice incompleto"`, y la salida `--json` **DEBE** reflejar `status`, `confidence: "low"` y `message` correspondientes con código de salida `0`.
- **FR-014**: Los exit codes de `gittracer explain` **DEBEN** alinearse con el contrato CLI: `0` OK (incluyendo resultado vacío `"no encontrado"`), `1` error de validación (`InvalidQuery`, `InvalidDateRange`, `InvalidPath`, `InvalidCommitHash`, `limit` inválido), `2` recurso/índice faltante o incompatible (`NotIndexed`, `PathNotFound`, `CommitNotFound`, `VectorIndexIncompatible`), `10` error interno Git/Core/VectorStore.

### Key Entities

- **`RetrievalQuery` / `RetrievalFilters`**: Representa la pregunta en lenguaje natural y las restricciones estructurales opcionales (`path`, `follow_renames`, `author`, `from`, `to`, `limit`).
- **`RetrievalResult`**: Contenedor tipado con `query`, `items`, `confidence`, `status`, `message`, `index_state`, `weights_used` y `total_candidates`.
- **`Evidence`**: Unidad verificable de conocimiento causal vinculada a un commit real (y opcionalmente a un archivo/`file_id` con `path_at_commit`), fragmento real truncado, granularidad (`commit | commit_file`), fuente (`vector | structure | hybrid`), `score` final y `partial_scores`.
- **`PartialScores`**: Desglose numérico normalizado en `[0.0, 1.0]` para cada señal (`vector`, `structural`, `lineage`, `temporal`).
- **`SignalWeights`**: Pesos aplicados en la fusión híbrida (`vector`, `structural`, `lineage`, `temporal`), renormalizados para sumar `1.0` según señales activas.
- **`RelatedTarget` / `RelatedCommit`**: Entrada (`commit_hash` o `path`) y resultado tipado de `related_commits` con scores parciales y razón de relación.

### Alcance Negativo (Fuera de alcance)

Quedan explícitamente **fuera de alcance** de `SPEC-005`:
- Generación narrativa con LLM externo acoplado a `gittracer-core` (el Core solo devuelve evidencia estructurada verificable; la síntesis con LLM pertenece a capas superiores).
- Panel de chat o UI de escritorio (`SPEC-008` y `SPEC-009`, Etapa 5).
- Evolución de módulos, `ownership_stats` y clustering persistido (`SPEC-007`, Etapa 4).
- Mutaciones del repositorio (`restore`, `revert-partial`, `preview`/`apply` — `SPEC-006`, Etapa 3).
- Servidor MCP y tools para agentes externos (`SPEC-011`, Etapa 6).
- Multimedia, diagnóstico profundo de CI y Modo Operador (Post-MVP).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001 (Precisión con evidencia verificable)**: El 100% de los elementos `Evidence` devueltos por `explain_query` y `related_commits` en los repositorios fixture (`simple-linear`, `with-renames`, `merge-commit`) corresponden a commits y rutas realmente existentes en el índice local (0% de evidencia fabricada).
- **SC-002 (Aislamiento estricto por filtro)**: En consultas filtradas por `path` (tanto por ruta actual como por ruta histórica en `with-renames`), `author` o rango temporal `[from, to]`, el 100% de las evidencias devueltas satisfacen todos los filtros activos (0% de contaminación cruzada).
- **SC-003 (Anti-alucinación verificable)**: El 100% de las consultas sin coincidencias o sobre índice vacío devuelven `items: []`, `confidence: low` y estado/mensaje explícito `"no encontrado"` o `"índice incompleto"`, y el 100% de las consultas sobre índice `stale` acotan `confidence` a máximo `medium` con advertencia visible.
- **SC-004 (Determinismo)**: Ejecutar la misma consulta dos veces consecutivas sobre el mismo índice produce exactamente el mismo orden de `Evidence`, `partial_scores`, `score` final y `confidence`.
- **SC-005 (Cobertura de tests y contratos)**: Tests unitarios (fusión de scores, renormalización, umbrales de confianza, desempate, validación de query/fechas), tests de integración reales con `git2` + SQLite + `VectorStore` sobre `fixtures/repos/` y tests de contrato CLI (salida humana, `--json`, `--verbose` y exit codes `0/1/2/10`) pasan en verde sin depender de red externa.
- **SC-006 (Rendimiento razonable)**: En un fixture local de tamaño mediano, `explain_query` y `related_commits` responden en menos de 1 segundo usando el proveedor determinista local y sin escaneos `O(n^2)` evidentes.

## Datos, Índice y Guardarrailes Aplicados

- **Datos e índice**: Reutiliza las tablas SQLite y el `VectorStore` de `SPEC-002`, `SPEC-003` y `SPEC-004` (`commits`, `files`, `commit_files`, `file_path_history`, `embeddings`, metadata de `VectorIndexMeta` y estado `index_jobs`/`stale`). No requiere cambios destructivos en el esquema existente ni migraciones hacia atrás; cualquier índice SQLite adicional de lectura (si aplica durante el plan) será aditivo y forward-only.
- **Guardarrailes verificados**:
  - *Pilar causal*: Refuerza directamente la comprensión causal del **Pasado** mediante recuperación híbrida basada en evidencia real.
  - *Orden de etapas*: Etapa 2 parte 2 (`SPEC-005`), con `SPEC-004` como precondición cerrada.
  - *Arquitectura unidireccional*: Toda la lógica reside en `gittracer-core`; `gittracer-cli` solo parsea flags y formatea la salida.
  - *Sin acoplar vendors en Core*: Reutiliza `EmbeddingProvider` y `VectorStore` abstractos; cero prompts o SDKs de LLM en el Core.
  - *Local-first y solo lectura*: Sin red obligatoria, sin shell-out a `git` y sin mutaciones.
  - *Tests deterministas*: Repositorios reales en disco temporal con `git2` y proveedor de embeddings determinista offline.
  - *Instalador NSIS*: `N/A — shell Tauri aún no implementado (Etapa 5)`.

## Decisiones Abiertas

- Ninguna decisión bloqueante queda abierta para `SPEC-005`. Los detalles de implementación interna (como la fórmula exacta de puntuación léxica acotada para la señal `structural` o si se añade un índice auxiliar SQLite por `author`/`commit_time` para acelerar filtrado) se resolverán en `/speckit-plan`.
- *Nota de continuidad*: La extensión de `granularity` y filtros a `module` y `cluster` se completará en `SPEC-007` (Etapa 4, ADR-03).

## Assumptions

- `SPEC-001` a `SPEC-004` ya están implementadas y proporcionan `RepoHandle`, `VectorStore`, `EmbeddingProvider`, `DeterministicLocalProvider`, `file_path_history` y `diff_summary` truncado.
- El proveedor de embeddings por defecto en pruebas automatizadas es `DeterministicLocalProvider` (offline y determinista).
- Los timestamps de entrada y salida se expresan en UTC (o con desplazamiento explícito normalizado a UTC según `time_utc.rs`).
- El límite máximo por defecto de resultados (`limit = 10`, máximo `50`) cubre adecuadamente flujos de CLI, chat y MCP sin sobrecargar la salida.
- El contrato de mensajes orientados al usuario final en CLI/Core (`message` y textos de error) está localizado en español, mientras que los identificadores técnicos, nombres de campos JSON y códigos de error permanecen en inglés.
