# Feature Specification: SPEC-003 — Detección de Renames y Seguimiento de Linaje de Archivos (Etapa 1, Parte 2)

**Spec ID**: `SPEC-003`  
**Feature Branch**: `feature/003-file-lineage-rename-tracking`  
**Etapa del plan**: Etapa 1 — Indexación básica (Semanas 2–4)  
**Precondición**: `SPEC-002` Done (fusionado en `develop`)  
**Created**: 2026-12-22  
**Status**: Ready for Planning  
**Input**: User description: "SPEC-003 (Etapa 1 — Indexación básica, parte 2): detección de renames y movimientos durante la indexación con `git2`, mantenimiento de `file_id` estable y registro de intervalos en `file_path_history` para preservar el linaje completo de cada archivo, operaciones de consulta del Core `file_history(path, follow_renames)` y `commit_summary(hash)`, comando CLI `gittracer history <path>` (salida humana cronológica destacando renames + `--json`), y fixture determinista `with-renames`."

---

## Resumen y Valor Causal

`SPEC-003` completa la **Etapa 1 (Indexación básica)** convirtiendo el índice de commits de `SPEC-002` en una **memoria real de linaje de archivos**. Mientras `SPEC-002` registró qué rutas fueron tocadas en cada commit, un rename o movimiento de carpeta en un repositorio real rompía la historia observable del archivo. Esta especificación añade la detección de renames por similitud mediante `libgit2` (`git2`), introduce la tabla `file_path_history` para registrar intervalos de rutas por cada `file_id` estable, habilita las consultas `file_history(path, follow_renames)` y `commit_summary(hash)` en el Core, expone `gittracer history <path>` en la CLI y añade el fixture determinista `fixtures/repos/with-renames`. Con ello, el usuario puede inspeccionar la evolución causal completa de un archivo desde su creación hasta su nombre actual (o hasta su eliminación) a través de múltiples renames y movimientos, preparando el terreno para embeddings y RAG híbrido (`SPEC-004`/`SPEC-005`) y regresión selectiva (`SPEC-006`).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Indexar renames y movimientos preservando `file_id` estable (Priority: P1)

Como usuario o consumidor técnico de gitTracer, necesito que la indexación (completa e incremental) detecte automáticamente los archivos renombrados o movidos entre commits mediante similitud de contenido con `git2`, manteniendo un único identificador estable `file_id` y registrando los intervalos históricos en `file_path_history`, para que la identidad del archivo sobreviva a reorganizaciones del proyecto.

**Why this priority**: Es la base indispensable para seguir la evolución real de cualquier archivo en repositorios no triviales; sin `file_id` estable ni `file_path_history`, ni el timeline de evolución ni el RAG filtrado por archivo ni la regresión selectiva (`SPEC-006`) pueden reconstruir el pasado correctamente.

**Independent Test**: Puede verificarse de manera independiente ejecutando `gittracer index --full` (y `reindex` del Core) sobre el fixture determinista `fixtures/repos/with-renames` en un directorio de datos temporal, inspeccionando las tablas SQLite `files`, `file_path_history` y `commit_files` para confirmar que la cadena de renames comparte un único `file_id`, que cada intervalo `[start_commit, end_commit]` es consistente y que la reindexación incremental posterior ante un nuevo rename extiende el linaje sin duplicar filas ni romper `file_id`.

**Acceptance Scenarios**:

1. **Given** el repositorio fixture `with-renames` con un archivo creado en `ruta_a`, modificado, renombrado a `ruta_b`, modificado y vuelto a renombrar a `ruta_c`, **When** se ejecuta la indexación completa, **Then** el sistema detecta cada rename con similitud ≥ 50%, asigna el mismo `file_id` determinista a toda la cadena `A → B → C`, registra los eventos `rename` en `commit_files` (con `old_path_at_commit` y `path_at_commit`) y persiste los tres intervalos secuenciales en `file_path_history` (`A` y `B` cerrados con `end_commit`, `C` abierto con `end_commit = NULL`).
2. **Given** un repositorio `with-renames` ya indexado donde se agrega un nuevo commit que renombra `ruta_c` a `ruta_d`, **When** se ejecuta indexación incremental (`gittracer index`), **Then** el indexador detecta el rename respecto al padre, reutiliza el `file_id` existente, cierra el intervalo de `ruta_c`, abre el intervalo de `ruta_d` con `end_commit = NULL` y actualiza `files.current_path` a `ruta_d` sin duplicar commits ni registros previos.
3. **Given** un archivo eliminado en un commit y posteriormente recreado en la misma ruta en otro commit distinto, **When** se indexa el repositorio, **Then** el archivo recreado recibe un nuevo `file_id` distinto, cerrando el intervalo del archivo anterior y abriendo uno independiente para el nuevo.
4. **Given** un commit donde se copia un archivo (el origen sigue existiendo intacto y aparece un archivo nuevo similar), **When** se indexa el repositorio, **Then** la copia se registra como `add` con un nuevo `file_id` independiente, preservando sin alteración el linaje del archivo origen.

---

### User Story 2 - Consultar la evolución completa de un archivo y el detalle de un commit (Priority: P1)

Como usuario o consumidor del Core (CLI, UI futura o MCP), necesito consultar `file_history(path, follow_renames)` tanto por la ruta actual como por una ruta histórica renombrada o eliminada, y consultar `commit_summary(hash)` para obtener los metadatos estructurados y archivos afectados de un commit específico, con advertencia explícita si el índice está `stale`.

**Why this priority**: Expone el valor real del linaje a todas las interfaces consumidoras de `gittracer-core` sin obligarlas a recorrer el grafo Git ni acceder a SQLite directamente.

**Independent Test**: Puede verificarse de forma independiente ejecutando `file_history` (con `follow_renames = true` y `false`) sobre `with-renames` usando tanto la ruta final como la ruta original y una ruta inexistente, y llamando a `commit_summary` con un hash válido, un hash inexistente y un repositorio en estado `stale`.

**Acceptance Scenarios**:

1. **Given** el fixture `with-renames` indexado, **When** se llama `file_history("ruta_actual", follow_renames: true)`, **Then** retorna todas las entradas del linaje del archivo ordenadas cronológicamente de más reciente a más antiguo (desempate topológico determinista), incluyendo el `file_id`, `resolved_current_path`, estado activo/eliminado, `path_at_commit`, `old_path_at_commit` en renames, `change_type`, metadatos del commit e indicador `is_stale`.
2. **Given** el mismo índice, **When** se llama `file_history("ruta_antigua_ya_renombrada", follow_renames: true)`, **Then** resuelve el `file_id` más reciente asociado a esa ruta en `file_path_history` y devuelve el linaje completo hasta su ubicación actual (o hasta su eliminación si ya fue borrado).
3. **Given** el mismo índice, **When** se llama `file_history("ruta_antigua", follow_renames: false)`, **Then** devuelve únicamente los commits donde `path_at_commit` coincide exactamente con `"ruta_antigua"`, sin seguir renames hacia atrás ni hacia adelante.
4. **Given** un commit indexado (incluyendo un commit de rename o un commit raíz), **When** se llama `commit_summary(hash)`, **Then** retorna el resumen estructurado del commit (hash, padres, `is_merge`, autor, fecha UTC, asunto, cuerpo y lista de archivos afectados con `file_id`, `path_at_commit`, `old_path_at_commit?` y `change_type`).
5. **Given** un índice en estado `stale` (p. ej. tras un `git commit --amend` externo), **When** se consulta `file_history` o `commit_summary`, **Then** la operación no falla ni bloquea: devuelve los datos indexados disponibles marcando `is_stale: true` y el `stale_reason` correspondiente.

---

### User Story 3 - Inspeccionar la historia en terminal con `gittracer history <path>` (Priority: P1)

Como usuario de terminal, necesito ejecutar `gittracer history <path>` (con soporte para `--no-follow`, `--json`, `--repo <path>`, `--verbose` y `NO_COLOR`) para ver de un vistazo la evolución cronológica real de un archivo destacando claramente cada evento de rename, o consumir la salida estructurada JSON desde scripts y automatizaciones.

**Why this priority**: La CLI es ciudadana de primera clase en gitTracer y permite validar e inspeccionar el linaje completo antes de construir la UI desktop (`SPEC-008`).

**Independent Test**: Puede verificarse ejecutando `gittracer history <ruta-actual>`, `gittracer history <ruta-original>`, `gittracer history <ruta-antigua> --no-follow` y `--json` sobre `with-renames`, comprobando el contenido en `stdout`, las advertencias/errores en `stderr`, el respeto a `NO_COLOR` y los códigos de salida `0`, `1`, `2` y `10`.

**Acceptance Scenarios**:

1. **Given** el fixture `with-renames` indexado, **When** el usuario ejecuta `gittracer history <ruta-actual> --repo fixtures/repos/with-renames`, **Then** la salida humana en `stdout` muestra en español el encabezado del archivo (ruta actual, `file_id`, total de eventos), lista cada commit en orden más reciente → más antiguo destacando visualmente los renames (p. ej. `rename: ruta_anterior -> ruta_nueva`, respetando `NO_COLOR`) y finaliza con código `0`.
2. **Given** el mismo índice, **When** el usuario ejecuta `gittracer history <ruta-actual> --json`, **Then** `stdout` contiene exclusivamente un JSON válido y determinista con `api_version`, `file_id`, `requested_path`, `resolved_current_path`, `is_deleted`, `follow_renames`, `is_stale`, `stale_reason?` y el arreglo `entries`.
3. **Given** un archivo consultado con `--no-follow`, **When** se ejecuta `gittracer history <ruta> --no-follow`, **Then** solo se muestran los eventos registrados exactamente en esa ruta y `follow_renames` es `false` en la salida `--json`.
4. **Given** un repositorio no indexado o una ruta que nunca existió en el índice, **When** se ejecuta `gittracer history <ruta>`, **Then** emite `NotIndexed` o `PathNotFound` en español por `stderr` (o `ErrorEnvelope` con `--json`), deja `stdout` vacío y retorna código `2`.
5. **Given** un repositorio con índice `stale`, **When** se ejecuta `gittracer history <ruta>`, **Then** imprime los datos disponibles en `stdout` con `is_stale: true` (en JSON) y emite una advertencia clara en español por `stderr` sugiriendo `gittracer index --full`, retornando código `0`.

---

### User Story 4 - Validar migración `v1 → v2` y fixture determinista `with-renames` (Priority: P2)

Como mantenedor del proyecto, necesito que la migración de esquema SQLite desde `v1` (`SPEC-002`) a `v2` sea estrictamente *forward-only* y verificada con una base real `v1`, y contar con el generador determinista y manifiesto de `fixtures/repos/with-renames`, para garantizar reproducibilidad offline y cero pérdida de datos al actualizar.

**Why this priority**: Protege las bases de datos creadas por `SPEC-002` y cumple el principio constitucional de testing determinista real sin mockear `libgit2`.

**Independent Test**: Puede verificarse regenerando `fixtures/repos/with-renames` en dos corridas independientes verificando hashes idénticos contra su manifiesto, y ejecutando una prueba automatizada que cree una DB en esquema `v1` con datos reales, la abra con `SPEC-003`, verifique el upgrade automático a `v2` y valide que no se perdieron commits ni archivos.

**Acceptance Scenarios**:

1. **Given** una base SQLite generada con el esquema `v1` de `SPEC-002` que contiene commits y archivos indexados, **When** el Core abre y migra la base al esquema `v2`, **Then** crea la tabla `file_path_history`, añade `old_path_at_commit` a `commit_files`, amplía la restricción de `change_type` para admitir `'rename'`, puebla intervalos iniciales en `file_path_history` para los archivos existentes y actualiza `schema_version` a `2` sin perder ningún registro previo.
2. **Given** el script generador offline de `fixtures/repos/with-renames`, **When** se ejecuta en dos corridas independientes, **Then** produce exactamente los mismos commits, hashes, autores, fechas UTC y escenarios requeridos (cadena de renames `A → B → C`, movimiento entre directorios, archivo eliminado y recreado en la misma ruta, y copia sin rename) coincidiendo al 100% con su manifiesto.

---

### Edge Cases

Los casos borde obligatorios (cadenas `A → B → C`, ciclos `A → B → A`, archivo eliminado y recreado en la misma ruta, copia vs. rename, consulta sobre ruta antigua renombrada o eliminada, umbral de similitud del 50%, rename + modificación simultánea, múltiples renames/intercambios en un mismo commit, commits merge con renames y archivos binarios/vacíos) se especifican en detalle en la sección [Casos Borde y Comportamientos Límite](#casos-borde-y-comportamientos-límite).

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Detección de Renames con `git2`)**: Durante el recorrido de indexación (completa e incremental), `gittracer-core` DEBE detectar renames y movimientos de archivos entre un commit y su padre de comparación utilizando detección por similitud de `libgit2` (`git2::Diff::find_similar` con umbral por defecto de **50%**). Queda PROHIBIDO hacer shell-out al binario `git`.
- **FR-002 (Esquema SQLite `v2` y Migración Forward-Only)**: La versión `v2` del esquema SQLite DEBE añadir la tabla `file_path_history`, añadir la columna nullable `old_path_at_commit` a `commit_files` y admitir el tipo de cambio `rename` en `commit_files.change_type` (`add|mod|del|rename`). La migración `v1 → v2` DEBE ser atómica, *forward-only*, inicializar intervalos en `file_path_history` para los registros existentes de `v1` y contar con una prueba automatizada que actualice una base `v1` real sin pérdida de datos.
- **FR-003 (Identidad Estable `file_id` e Intervalos de Linaje)**: El indexador DEBE mantener el mismo `file_id` a través de toda la cadena de renames de un archivo y registrar cada tramo continuo de ruta en `file_path_history` con `(file_id, path, start_commit, end_commit NULL)`. La generación de `file_id` en indexación completa DEBE ser determinista a partir de `(repo_id, first_seen_commit, initial_path)`.
- **FR-004 (Exclusión de Copias y Separación de Archivos Recreados)**: El indexador DEBE detectar únicamente **renames** (no copias: si el origen sigue existiendo, el destino recibe un nuevo `file_id` como `add`). Cuando un archivo se elimina (`del`) y posteriormente se recrea (`add`) en la misma ruta, la recreación DEBE recibir un nuevo `file_id` independiente.
- **FR-005 (Consulta Core `file_history`)**: `gittracer-core` DEBE exponer `file_history(target, path, follow_renames)` en modo de solo lectura. Con `follow_renames: true` (valor por defecto), resuelve el `file_id` más reciente asociado a la ruta normalizada en `file_path_history` y devuelve todo su linaje ordenado de más reciente a más antiguo. Con `follow_renames: false`, devuelve únicamente los eventos cuya `path_at_commit` coincide exactamente con la ruta solicitada.
- **FR-006 (Consulta Core `commit_summary`)**: `gittracer-core` DEBE exponer `commit_summary(target, hash)` en modo de solo lectura retornando los metadatos del commit (`hash`, `parent_hashes`, `is_merge`, autor, fecha UTC, asunto, cuerpo), la lista de archivos afectados (con `file_id`, `path_at_commit`, `old_path_at_commit?` y `change_type`) y el estado de frescura del índice (`is_stale`, `stale_reason?`).
- **FR-007 (Advertencia No Bloqueante ante Índice `stale`)**: Las consultas `file_history` y `commit_summary` NO DEBEN bloquearse ni abortar cuando el índice está en estado `stale`; DEBEN devolver los datos indexados disponibles incluyendo explícitamente `is_stale: true` y `stale_reason`.
- **FR-008 (Errores Tipados Específicos)**: El catálogo `CoreError` DEBE incluir `PathNotFound` (exit `2`), `CommitNotFound` (exit `2`) e `InvalidCommitHash` (exit `1`), manteniendo `NotIndexed` (exit `2`), `InvalidPath` (exit `1`) y el contrato `ErrorEnvelope` en español sin emitir `panic` en límites públicos/IPC.
- **FR-009 (Comando CLI `gittracer history <path>`)**: `gittracer-cli` DEBE implementar `gittracer history <path> [--no-follow]` (soportando los flags globales `--repo <path>`, `--json`, `--verbose` y `NO_COLOR`). La salida humana en `stdout` debe presentarse en español, ordenada de más reciente a más antiguo y destacando claramente los eventos `rename` (`old_path -> new_path`). La salida `--json` debe emitir un objeto estructurado único por `stdout`. Las advertencias de índice `stale` y los errores deben escribirse por `stderr`.
- **FR-010 (Fixture Determinista `with-renames`)**: El proyecto DEBE añadir el generador offline determinista y el manifiesto JSON bajo `fixtures/repos/` para `with-renames`, cubriendo al menos: (a) cadena de renames `A → B → C`, (b) movimiento entre directorios, (c) rename acompañado de edición parcial (por encima del umbral del 50%), (d) archivo eliminado y posteriormente recreado en la misma ruta, y (e) copia de archivo sin rename.

---

### Contratos Observables (Core API, Esquema SQLite y CLI)

1. **Core API (`gittracer-core`)**:
   - `file_history(target, path: &str, follow_renames: bool) -> Result<FileHistoryResult, CoreError>` (solo lectura; `follow_renames` por defecto `true` en wrappers/CLI).
     - `FileHistoryResult`:
       `{ api_version, repo_id, file_id, requested_path, resolved_current_path, is_deleted, follow_renames, is_stale, stale_reason?, total_entries, has_multiple_lineages_for_path, entries: [FileHistoryEntry] }`
     - `FileHistoryEntry`:
       `{ commit_hash, parent_hashes, is_merge, author_name, author_email, authored_at, message_subject, path_at_commit, old_path_at_commit?, change_type }`
     - `ChangeType`: `"add" | "mod" | "del" | "rename"` (serialización `snake_case`).
   - `commit_summary(target, hash: &str) -> Result<CommitSummary, CoreError>` (solo lectura).
     - `CommitSummary`:
       `{ api_version, repo_id, hash, parent_hashes, is_merge, author_name, author_email, authored_at, message_subject, message_body, is_stale, stale_reason?, files: [CommitFileSummary] }`
     - `CommitFileSummary`:
       `{ file_id, path_at_commit, old_path_at_commit?, change_type, diff_summary? }`
   - Constante interna de similitud por defecto: `DEFAULT_RENAME_THRESHOLD: u16 = 50`.
   - `CORE_API_VERSION`: incremento menor compatible (`0.3.0` o siguiente versión minor documentada) por adición de operaciones y variantes de error sin romper contratos existentes de `SPEC-002`.

2. **Esquema SQLite (Versión 2)**:
   - `file_path_history` *(nueva)*:
     - `id` (INTEGER PK autoincremental o clave compuesta determinista)
     - `repo_id` (TEXT NOT NULL)
     - `file_id` (TEXT NOT NULL, FK → `files(file_id)`)
     - `path` (TEXT NOT NULL, normalizado con `/`)
     - `start_commit` (TEXT NOT NULL, FK → `commits(hash)`)
     - `end_commit` (TEXT NULL, FK → `commits(hash)`; `NULL` indica intervalo activo o aún no cerrado)
     - Índices: `(repo_id, path)` para resolución rápida de rutas históricas y `(file_id, start_commit)` para reconstrucción de linaje.
   - `commit_files` *(evolución `v1 → v2`)*:
     - Nueva columna `old_path_at_commit` (TEXT NULL, normalizado con `/`; poblada solo cuando `change_type = 'rename'`).
     - Restricción `CHECK (change_type IN ('add', 'mod', 'del', 'rename'))`.
   - `files`: mantiene `file_id`, `repo_id`, `current_path`, `first_seen_commit`, `last_seen_commit`, actualizando `current_path` y `last_seen_commit` cuando un rename mueve el archivo a una nueva ruta. (Nota: en `v2`, `UNIQUE(repo_id, current_path)` debe considerar archivos eliminados y recreados en la misma ruta: un archivo eliminado conserva su `file_id` histórico en `files`, y solo el archivo actualmente vivo o más reciente posee esa `current_path` activa; en la migración/esquema se modelará con estado `is_deleted` o índice único parcial para rutas activas `WHERE is_deleted = 0`).

3. **CLI (`gittracer-cli`)**:
   - `gittracer history <path> [--no-follow]`:
     - Flags globales heredados: `--repo <path>`, `--json`, `--verbose`, respeto de `NO_COLOR`.
     - `follow_renames` es `true` por defecto; `--no-follow` lo establece en `false`.
     - Salida humana en `stdout`: resumen del linaje en español (`file_id`, ruta actual, estado activo/eliminado, cantidad de commits) y lista de eventos del más reciente al más antiguo destacando cada `rename` (`rename: old_path -> new_path`).
     - Salida `--json`: único objeto JSON `FileHistoryResult` en `stdout`.
     - Si `is_stale == true`: aviso en español por `stderr` (`Advertencia: el índice está desactualizado (stale). Ejecuta 'gittracer index --full' para actualizarlo.`) manteniendo exit code `0`.

---

### Key Entities *(include if feature involves data)*

- **FilePathInterval (`file_path_history`)**: Intervalo de vigencia de una ruta normalizada para un `file_id` concreto, delimitado por el commit de inicio (`start_commit`) y el commit de cierre (`end_commit`, `NULL` mientras permanece activo).
- **IndexedFile (`files`)**: Entidad lógica de un archivo a lo largo del tiempo, identificada por su `file_id` estable y determinista, su ruta más reciente (`current_path`), los commits extremos (`first_seen_commit`, `last_seen_commit`) y si se encuentra eliminado (`is_deleted`).
- **CommitFileEntry (`commit_files`)**: Cambio atómico de un commit sobre un archivo (`add`, `mod`, `del`, `rename`), registrando opcionalmente `old_path_at_commit` en renames.
- **FileHistoryResult / FileHistoryEntry**: Proyección de solo lectura del linaje temporal de un archivo (con o sin seguimiento de renames), incluyendo metadatos de frescura del índice (`is_stale`).
- **CommitSummary / CommitFileSummary**: Proyección de solo lectura del detalle de un commit y todos los archivos que afectó.

---

## Reglas de Negocio e Invariantes

1. **Identidad Estable y Determinismo de `file_id`**:
   - Todo archivo rastreado recibe un `file_id` determinista derivado de `(repo_id, first_seen_commit, initial_path)` en indexación completa. Dos indexaciones completas (`--full`) sobre el mismo estado del repositorio DEBEN producir exactamente los mismos `file_id`.
   - Un rename detectado en un commit conserva el `file_id` del origen; un archivo creado desde cero, copiado o recreado tras una eliminación previa recibe un nuevo `file_id`.
2. **Integridad de Intervalos en `file_path_history`**:
   - Para un mismo `file_id`, un intervalo abierto (`end_commit IS NULL`) solo existe mientras el archivo permanezca activo en esa ruta. Al renombrarse (`A → B`), el intervalo de `A` se cierra con el commit de rename y se abre un nuevo intervalo para `B`. Al eliminarse (`del`), el intervalo vigente se cierra con el commit de eliminación y `files.is_deleted` pasa a `1`.
   - Ante un ciclo (`A → B → A`), no se fusionan intervalos discontinuos: se abre un nuevo intervalo para `A` manteniendo el mismo `file_id`.
3. **Semántica de `follow_renames`**:
   - `follow_renames: true` (default): sigue el `file_id` completo independientemente de si el usuario consultó la ruta actual o una ruta histórica.
   - `follow_renames: false` (`--no-follow`): restringe el resultado exclusivamente a los registros con `path_at_commit == requested_path`.
4. **Orden Temporal Determinista**:
   - `file_history` devuelve siempre las entradas en orden **cronológico descendente** (más reciente → más antiguo).
   - En caso de empate en `authored_at` (mismo segundo UTC), el desempate es determinista: primero por ancestría/orden topológico del grafo DAG y luego por orden lexicográfico descendente de `commit_hash`.
5. **Solo Lectura y Transparencia ante `stale`**:
   - `file_history` y `commit_summary` son operaciones estrictamente de solo lectura: no modifican SQLite, `.git`, ni el working tree, y no ejecutan `VACUUM` ni `ANALYZE`.
   - Si el índice está `stale`, nunca ocultan la condición ni inventan historia: devuelven la información indexada acompañada de `is_stale: true` y `stale_reason`.
6. **Idioma y Contratos**:
   - Identificadores, nombres de APIs, columnas SQL, códigos de error y claves JSON permanecen en inglés (`snake_case`).
   - Mensajes de error, advertencias y salida humana CLI se entregan en español.

---

## Casos Borde y Comportamientos Límite

1. **Cadenas de múltiples renames (`A → B → C → D`) y movimientos entre carpetas**:
   - Todos los pasos conservan un único `file_id` aunque cambien simultáneamente de nombre y de directorio (p. ej. `src/a.txt` → `lib/b.txt` → `pkg/core/c.txt`).
   - Consultar cualquiera de las rutas (`A`, `B`, `C` o `D`) con `follow_renames = true` devuelve la historia completa.
2. **Ciclo de rename (`A → B → A`)**:
   - El archivo mantiene el mismo `file_id`. `file_path_history` registra tres intervalos distintos: `[c1, c2]` para `A`, `[c2, c3]` para `B` y `[c3, NULL]` para `A`.
3. **Archivo eliminado y luego recreado en la misma ruta**:
   - Commit `c1`: `add foo.txt` → `file_id_1`, intervalo `foo.txt [c1, NULL]`.
   - Commit `c2`: `del foo.txt` → cierra `file_id_1` (`foo.txt [c1, c2]`, `is_deleted = true`).
   - Commit `c3`: `add foo.txt` → nuevo `file_id_2`, intervalo `foo.txt [c3, NULL]`, `is_deleted = false`.
   - Al consultar `foo.txt` con `follow_renames = true`, se selecciona el linaje más reciente (`file_id_2`) y se marca `has_multiple_lineages_for_path: true`.
4. **Copia vs. rename**:
   - Si un commit añade `copy.txt` idéntico a `orig.txt` mientras `orig.txt` permanece en el árbol, `git2` no lo trata como rename (no se activa detección de copias). `orig.txt` conserva su `file_id` y `copy.txt` nace con un `file_id` nuevo (`change_type = "add"`).
5. **Intercambio de nombres en el mismo commit (`A → B` y `B → A`)**:
   - Los dos deltas se resuelven a partir de la foto del árbol padre antes de actualizar `files.current_path` e intervalos en una sola transacción por commit, evitando colisiones de unicidad temporal en `files` y preservando correctamente ambos `file_id`.
6. **Rename con modificación de contenido (umbral de similitud)**:
   - Por defecto, `rename_threshold = 50` (50%). Un archivo renombrado con ediciones menores (similitud ≥ 50%) se vincula al `file_id` anterior; una reescritura casi total (similitud < 50%) se indexa como `del` + `add` con nuevo `file_id`.
7. **Consulta sobre ruta antigua ya renombrada o eliminada**:
   - Si la ruta perteneció a un archivo renombrado o eliminado, `file_history` no falla con `PathNotFound`: resuelve su `file_id` desde `file_path_history`, reporta `resolved_current_path` e `is_deleted` (`true` si fue borrado, `false` si sigue activo en otra ruta).
8. **Indexación de commits merge y commits raíz**:
   - En commits raíz (`0` padres), todos los archivos se comparan contra un árbol vacío (`add`).
   - En commits merge (`2+` padres), la detección de renames se ejecuta en el diff contra el primer padre (`parents[0]`), manteniendo consistencia con `SPEC-002`.
9. **Rutas no normalizadas y archivos vacíos/binarios**:
   - Rutas con separadores `\`, `./` o barras redundantes se normalizan con `/` relativo a la raíz del repo antes de consultar (heredado de `SPEC-001`).
   - Un archivo vacío (`0` bytes) que se mueve de ruta no debe causar `panic` ni falsos renames masivos entre múltiples archivos vacíos añadidos y eliminados en el mismo commit (se aplica la heurística estándar de `libgit2`).

---

## Errores Esperados y Manejo de Fallos

| Error Core (`CoreError`) | Condición de disparo | Exit Code CLI | Canal | Comportamiento y recuperación |
|---|---|---|---|---|
| `InvalidPath` / *(Validación CLI)* | Ruta vacía, `..` que escapa del repo o flags inválidos | `1` | `stderr` | Aborta antes de abrir SQLite; `stdout` vacío. Mensaje en español. |
| `InvalidCommitHash` *(nuevo)* | Hash vacío o con caracteres no hexadecimales / longitud inválida en `commit_summary` | `1` | `stderr` | Aborta antes de consultar SQLite; `stdout` vacío. Mensaje en español. |
| `StaleIndexRequiresFull` | `gittracer index` incremental sobre índice `stale` *(heredado de `SPEC-002`)* | `1` | `stderr` | Indica ejecutar `gittracer index --full`. |
| `RepoNotFound` / `BareRepositoryUnsupported` | Ruta sin repo Git válido o repositorio `bare` | `2` | `stderr` | Sin escrituras en `app_data_dir`. |
| `NotIndexed` | `file_history` o `commit_summary` sobre repositorio sin base SQLite | `2` | `stderr` | Indica ejecutar `gittracer index` primero. |
| `PathNotFound` *(nuevo)* | Ruta normalizada ausente tanto en `files` como en `file_path_history` | `2` | `stderr` | Informa que la ruta no existe en el historial indexado. |
| `CommitNotFound` *(nuevo)* | Hash hexadecimal válido ausente en `commits` | `2` | `stderr` | Informa que el commit no se encuentra en el índice (sugiere reindexar si es reciente). |
| `IndexCorrupted` / `UnsupportedSchemaVersion` / `GitError` / `IoError` | Fallo interno de SQLite, versión futura, `libgit2` o E/S | `10` | `stderr` | Encapsula sin `panic`; `stdout` vacío. |

- **Regla de envoltura `--json`**: Todos los errores mantienen el contrato `ErrorEnvelope` (`api_version`, `error.code`, `error.message`, `error.details?`) por `stderr`, dejando `stdout` con `0` bytes.
- **Advertencia `stale` en consultas**: No es un error; retorna exit code `0`, entrega los datos en `stdout` con `is_stale: true` y emite la advertencia en español por `stderr`.

---

## Seguridad y Mutaciones

- `SPEC-003` es estrictamente de **solo lectura** respecto al working tree, al staging area y a `.git`.
- Todas las escrituras de indexación y migración `v1 → v2` ocurren exclusivamente en la base SQLite local aislada bajo `<app_data_dir>/repos/<repo_id>/`.
- No existe transmisión de red ni dependencias de proveedores LLM o de embeddings.
- Las operaciones `preview`/`apply` y el exit code `3` permanecen fuera de alcance hasta `SPEC-006` y `SPEC-012`.

---

## Fuera de Alcance

Quedan explícitamente **excluidos** de `SPEC-003` y diferidos a especificaciones posteriores:

- **Embeddings, `diff_summary` enriquecidos y `VectorStore`**: `sqlite-vec` / `LanceDB`, tabla `embeddings` y `EmbeddingProvider` (`SPEC-004`).
- **RAG híbrido y explicaciones en lenguaje natural**: `explain_query`, `related_commits` y `gittracer explain` (`SPEC-005`).
- **Operaciones de regresión selectiva, restore y partial revert**: resolución `path @ date`, `preview_*`, `apply_*`, `DiffPreview`, CLI `restore` / `revert-partial` (`SPEC-006`).
- **Evolución por módulos, ownership y clustering**: tablas `modules`, `commit_modules`, `clusters`, `cluster_members`, CLI `gittracer module` y fixture `multi-module` (`SPEC-007`, `SPEC-013`).
- **Detección de copias (`copy_threshold`) y blame semántico línea a línea**: diferidos a mejoras futuras (`SPEC-014`).
- **UI Desktop, Agent Orchestrator y servidor MCP**: Tauri 2 + Svelte 5 (`SPEC-008`, `SPEC-009`), TypeScript orchestrator (`SPEC-010`) y MCP server (`SPEC-011`).

---

## Guardarrailes Aplicados y Decisiones Abiertas

### Guardarrailes aplicados (`constitution.md` y `guardrails.md`)
- **Principio I (Prioridad de Valor)**: Cierra la Etapa 1 (Knowledge Layer: evolución de archivos a través de renames) antes de abrir RAG, mutaciones, UI o MCP.
- **Principio II (Arquitectura Unidireccional y Local-First)**: `gittracer-cli` consume únicamente `gittracer-core`; detección de renames vía `git2` sin shell-out; persistencia SQLite aislada fuera de `.git`; migración *forward-only* `v1 → v2`; cero `VACUUM`/`ANALYZE` en apertura.
- **Principio III (Knowledge Layer Causal)**: Preserva `file_id` estable mediante `file_path_history`, reporta `is_stale` de forma transparente y no inventa historia.
- **Principio V (Contratos Tipados y Consistentes)**: Cero `panic` en límites públicos; rutas normalizadas con `/`; fechas UTC ISO-8601; CLI con salida humana en español, `--json`, `NO_COLOR`, `stdout`/`stderr` separados y exit codes estables (`0/1/2/10`).
- **Principio VII (Testing Determinista)**: Integración real con `git2` y SQLite (sin mockear `libgit2`) contra `with-renames`, `simple-linear` y `merge-commit`, más prueba obligatoria de migración `v1 → v2`.

### Decisiones abiertas (diferidas a etapas futuras)
- **ADR-01 (`SPEC-004`)**: Elección definitiva entre `sqlite-vec` y `LanceDB` como `VectorStore`.
- **ADR-02 (`SPEC-004`)**: Modelo de embeddings por defecto y política de caché local.
- **ADR-03 (`SPEC-007`)**: Granularidad exacta de `Module`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Indexar `fixtures/repos/with-renames` en modo completo detecta el 100% de los renames definidos en su manifiesto, asigna un único `file_id` estable a la cadena `A → B → C` y persiste los intervalos exactos en `file_path_history`, completándose en menos de 1 segundo en entorno local.
- **SC-002**: Consultar `gittracer history <ruta-actual>` y `gittracer history <ruta-original>` sobre `with-renames` (tanto en formato humano como `--json`) devuelve el 100% de los commits del linaje en orden descendente determinista destacando cada evento `rename`.
- **SC-003**: Consultar `gittracer history <ruta-antigua> --no-follow` devuelve exclusivamente los commits registrados exactamente en esa ruta (`0` eventos de otras rutas).
- **SC-004**: El archivo eliminado y recreado en la misma ruta dentro de `with-renames` produce exactamente `2` valores `file_id` distintos, y la copia de archivo produce un nuevo `file_id` independiente sin mezclar el linaje del origen.
- **SC-005**: Dos indexaciones completas consecutivas sobre `with-renames` generan exactamente los mismos `file_id`, conteos de filas e intervalos en `file_path_history` (`0` duplicados y `100%` determinismo).
- **SC-006**: La prueba de migración *forward-only* `v1 → v2` actualiza una base SQLite generada con el esquema `v1` de `SPEC-002` preservando el 100% de commits y archivos previos y creando intervalos iniciales válidos en `file_path_history`.
- **SC-007**: Ante índice `stale`, `file_history`, `commit_summary` y `gittracer history` devuelven los datos indexados con `is_stale: true` y advertencia por `stderr` (exit code `0`); ante `NotIndexed`, `PathNotFound` y `CommitNotFound` retornan código `2` sin `panic`; y el 100% de las operaciones dejan `.git` y el working tree intactos.
- **SC-008**: El generador offline de `fixtures/repos/with-renames` produce exactamente los mismos commits y marcas UTC en dos corridas independientes, y la compuerta de CI local (`cargo test`, `cargo clippy`, `cargo fmt --check`, `cargo build`) finaliza en verde con `0` advertencias críticas.

---

## Assumptions

- **Umbral de similitud fijo por defecto (`50%`)**: Para `SPEC-003` se usa el estándar de Git (`50%`) en `git2::DiffFindOptions::rename_threshold`, sin exponer flags de tuning en la CLI para mantener la experiencia simple y predecible.
- **Detección de renames en commits merge**: Se evalúa únicamente contra `parents[0]`, consistente con el cálculo de `commit_files` definido en `SPEC-002`.
- **Resolución de rutas ambiguas (archivo eliminado y recreado)**: Al consultar una ruta que tuvo múltiples `file_id` históricos con `follow_renames = true`, se devuelve el linaje más reciente y se informa `has_multiple_lineages_for_path: true` en la respuesta JSON.
- **Coincidencia de hash en `commit_summary`**: Acepta el hash hexadecimal completo (40 caracteres) o un prefijo hexadecimal único de al menos 7 caracteres si es inequívoco en el índice; si no coincide ningún commit, retorna `CommitNotFound`.
- **Idioma**: Todos los mensajes humanos CLI, descripciones de error y advertencias `stale` se redactan en español; identificadores Rust, DDL SQL, códigos de error y claves JSON permanecen en inglés.
