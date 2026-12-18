# Feature Specification: SPEC-002 — Indexador de Historial en SQLite (Etapa 1, Parte 1)

**Spec ID**: `SPEC-002`  
**Feature Branch**: `feature/002-sqlite-history-indexer`  
**Etapa del plan**: Etapa 1 — Indexación básica (Semanas 2–4)  
**Precondición**: `SPEC-001` Done (fusionado en `develop`)  
**Created**: 2026-12-17  
**Status**: Completed  
**Input**: User description: "SPEC-002 — 002-sqlite-history-indexer: persistencia local-first en SQLite por repositorio (nunca dentro de `.git`), esquema inicial (`repositories`, `commits`, `files`, `commit_files`, `index_jobs`), migraciones versionadas forward-only con prueba de actualización desde versión previa, recorrido de historial mediante `git2` (prohibido shell-out a `git` en el hot path), indexación completa e incremental desde `last_indexed_commit` con upserts idempotentes por `(commit_hash, path)`, seguimiento de progreso no bloqueante mediante `index_jobs` e `index_status`, detección de estado `stale` ante cambios externos no rastreados (fetch/reset/gc), limpieza del índice local al remover un repositorio de gitTracer, comando CLI `gittracer index [--full]` y fixture determinista `merge-commit`."

---

## Resumen y Valor Causal

`SPEC-002` construye el primer cimiento persistente de la **Knowledge Layer** de **gitTracer**: la captura local-first del historial de commits y archivos afectados de cada repositorio en su propia base de datos SQLite aislada fuera de `.git`, recorriendo el grafo Git directamente mediante `libgit2` (`git2`) sin shell-out al binario `git`. Sobre este almacenamiento versionado, idempotente y ejecutable en segundo plano sin bloquear consumidores interactivos, gitTracer registra quién cambió qué archivo y cuándo (incluyendo commits `merge` con múltiples padres), detecta cuándo el índice quedó desactualizado (`behind`) o inconsistente (`stale`) frente a cambios externos y permite limpiar por completo el índice local al desvincular un repositorio. Esta base habilita de forma directa la detección de renames (`SPEC-003`), los vectores y el RAG híbrido (`SPEC-004`/`SPEC-005`) y las acciones seguras informadas por el historial (`SPEC-006`).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Indexar el historial completo e incremental de un repositorio en SQLite local-first (Priority: P1)

Como usuario o consumidor técnico de gitTracer, necesito indexar el historial de commits y archivos modificados de un repositorio Git local (tanto en una pasada completa inicial como incrementalmente cuando `HEAD` avanza) para construir una memoria estructurada, persistente y libre de duplicados fuera de `.git`, sin reindexar commits ya procesados cuando el historial avanza linealmente.

**Why this priority**: Sin un índice persistente confiable, idempotente e incremental del historial de commits y archivos en SQLite, no es posible habilitar seguimiento de linaje (`SPEC-003`), embeddings (`SPEC-004`), consultas causales (`SPEC-005`) ni vistas de evolución en escritorio (`SPEC-008`).

**Independent Test**: Puede verificarse de manera independiente ejecutando `gittracer index` (y llamando a `reindex` del Core) sobre el fixture `simple-linear` y sobre el nuevo fixture `merge-commit` con `GITTRACER_DATA_DIR` apuntando a un directorio temporal, agregando luego un nuevo commit lineal y re-ejecutando `gittracer index` para comprobar que solo se procesan los commits nuevos sin duplicar filas en `commits`, `files` ni `commit_files` y sin crear archivos dentro de `.git`.

**Acceptance Scenarios**:

1. **Given** el repositorio fixture `simple-linear` con historial conocido y sin índice SQLite previo, **When** el usuario ejecuta `gittracer index --repo fixtures/repos/simple-linear` (o `--json`), **Then** el sistema inicializa el archivo SQLite aislado bajo `<app_data_dir>/repos/<repo_id>/`, aplica las migraciones iniciales, recorre todos los commits alcanzables desde `HEAD` mediante `git2`, persiste los registros en `repositories`, `commits`, `files`, `commit_files` e `index_jobs`, actualiza `last_indexed_commit` al commit `HEAD` actual, finaliza con código `0` y deja `.git` y el working tree intactos.
2. **Given** un repositorio ya indexado cuyo `HEAD` avanzó linealmente con nuevos commits (localmente o tras `fetch` + fast-forward), **When** el usuario ejecuta `gittracer index` sin `--full`, **Then** el indexador detecta que `last_indexed_commit` es ancestro estricto de `HEAD`, procesa únicamente los commits nuevos desde `last_indexed_commit` hasta `HEAD`, actualiza `last_indexed_commit`, no duplica commits ni relaciones `(commit_hash, path)` existentes y retorna código `0`.
3. **Given** un repositorio ya indexado cuyo `HEAD` no cambió desde la última indexación, **When** el usuario vuelve a ejecutar `gittracer index` (o `gittracer index --full`), **Then** los upserts idempotentes por `commit_hash` y `(commit_hash, path)` garantizan exactamente el mismo conteo de commits y entradas de archivo sin errores ni duplicados.
4. **Given** el repositorio fixture `merge-commit` con ramificación y al menos un commit merge multipadre, **When** se ejecuta la indexación completa, **Then** el índice almacena todos los commits del grafo alcanzable desde `HEAD`, marca el commit merge con `is_merge = true` y su lista ordenada de padres en `parent_hashes_json`, y registra en `commit_files` los cambios netos respecto a su primer padre sin omitir commits de las ramas integradas.

---

### User Story 2 - Consultar estado del índice, progreso no bloqueante y detección de `stale` (Priority: P1)

Como consumidor del Core (UI Desktop, CLI o agente) o usuario de terminal, necesito consultar en cualquier momento el estado real del índice (`index_status` y `gittracer status`) y el progreso de trabajos activos en segundo plano (`index_jobs`), así como recibir advertencia clara cuando el índice se vuelve `stale` por cambios externos en Git (como `rebase`, `amend`, `reset` o `gc`), para nunca operar sobre conocimiento histórico obsoleto ni bloquear la interfaz durante indexaciones.

**Why this priority**: La Constitución exige indexación en segundo plano no bloqueante y detección explícita de estado `stale` para proteger la veracidad causal del sistema y preparar la UI reactiva (`SPEC-008`).

**Independent Test**: Puede verificarse de forma independiente disparando `reindex` desde el Core en modo no bloqueante y consultando `index_status` hasta completitud; ejecutando `gittracer index --no-wait` y `gittracer status --json`; y provocando un `git commit --amend` o `git reset` externo para verificar la transición automática a `stale` y el rechazo seguro de actualización incremental sin `--full`.

**Acceptance Scenarios**:

1. **Given** un repositorio válido sobre el que se invoca `reindex` en el Core API, **When** la operación inicia, **Then** retorna un `JobId` de inmediato sin bloquear al invocador, registra un trabajo en `index_jobs` con estado `running` y progreso actualizable, y `index_status` refleja el trabajo activo hasta su transición final a `completed`.
2. **Given** un repositorio ya indexado donde externamente se agrega un commit (`behind`) o se reescribe historia mediante `amend`, `rebase`, `reset` o `gc --prune` (`stale`), **When** el usuario ejecuta `gittracer status` (o `gittracer status --json`) o el Core consulta `index_status`, **Then** el sistema detecta de forma de solo lectura el estado exacto (`"behind"` o `"stale"` según ancestría/existencia de `last_indexed_commit`) sin ejecutar `VACUUM` ni `ANALYZE` y sin modificar la base SQLite ni `.git`.
3. **Given** un repositorio cuyo índice está en estado `stale` debido a historial reescrito o divergente, **When** el usuario ejecuta `gittracer index` sin `--full`, **Then** el sistema no mezcla commits huérfanos con la nueva línea de historia: aborta la operación incremental con el error tipado `StaleIndexRequiresFull` en `stderr` (exit code `1` en CLI) indicando en español que debe ejecutarse `--full`.
4. **Given** ese mismo repositorio en estado `stale`, **When** el usuario ejecuta `gittracer index --full`, **Then** el indexador reconstruye atómicamente el índice a partir del `HEAD` vigente, limpia registros obsoletos de la historia previa reescrita y deja el índice en estado `indexed`.

---

### User Story 3 - Garantizar migraciones versionadas forward-only, tolerancia a fallos y limpieza al remover repositorio (Priority: P2)

Como usuario o mantenedor de gitTracer, necesito que el esquema SQLite evolucione mediante migraciones versionadas *forward-only* verificadas desde versiones previas, maneje con seguridad corrupción o versiones futuras incompatibles de esquema, resista fallos o cancelaciones a mitad de un trabajo sin corromper `last_indexed_commit` y elimine por completo los datos locales al remover el repositorio de gitTracer.

**Why this priority**: Protege la integridad de los datos locales del usuario a lo largo de múltiples versiones del MVP y garantiza el cumplimiento estricto de privacidad y limpieza local-first al desvincular un proyecto.

**Independent Test**: Puede verificarse de manera independiente: (1) abriendo una base SQLite creada con una versión de esquema anterior y verificando el upgrade automático *forward-only*; (2) inyectando una base corrupta o con versión futura para validar los errores tipados sin sobrescritura accidental; (3) simulando un fallo a mitad de recorrido comprobando que `last_indexed_commit` no avanza; y (4) invocando la limpieza del repositorio y verificando la eliminación total de su directorio en `GITTRACER_DATA_DIR`.

**Acceptance Scenarios**:

1. **Given** una base SQLite local perteneciente a una versión de esquema anterior soportada (`schema_version < CURRENT_SCHEMA_VERSION`), **When** el Core abre el índice del repositorio para indexar o actualizar, **Then** ejecuta en orden las migraciones *forward-only* pendientes dentro de transacción, actualiza `schema_version` y conserva íntegros los registros previos.
2. **Given** una base SQLite con `schema_version` mayor que la soportada por el binario actual o con archivo SQLite corrupto, **When** se intenta abrir o consultar el índice, **Then** el sistema falla sin `panic` devolviendo `UnsupportedSchemaVersion` o `IndexCorrupted` (exit code `10` en CLI) sin sobrescribir ni borrar automáticamente la base de datos existente (permitiendo reconstrucción explícita solo mediante `--full` si está corrupta).
3. **Given** una indexación interrumpida o fallida a mitad de procesamiento, **When** ocurre el error o cancelación, **Then** `index_jobs` registra el estado `failed` (o `cancelled`) con el detalle del error, `last_indexed_commit` no avanza hacia commits no completados y una ejecución posterior no deja commits duplicados ni datos inconsistentes.
4. **Given** un repositorio previamente abierto e indexado en `<app_data_dir>/repos/<repo_id>/`, **When** se invoca la operación Core de limpieza/desvinculación (`remove_repo_index`), **Then** elimina todo el directorio aislado del repositorio en `app_data_dir` (base SQLite, archivos auxiliares WAL/SHM y `repo-meta.json`) sin tocar `.git` ni el working tree, y las consultas posteriores reportan `workspace_initialized: false` e `index_state: "not_indexed"`.

---

### User Story 4 - Validar indexación multipadre con el fixture determinista `merge-commit` y la CLI `gittracer index` (Priority: P2)

Como mantenedor del proyecto, necesito contar con el fixture determinista `fixtures/repos/merge-commit` (generado por script offline reproducible) y la cobertura completa de `gittracer index [--full] [--no-wait]` en humano y `--json`, para validar el comportamiento observable del indexador sobre historia lineal y ramificada con merges antes de avanzar a `SPEC-003`.

**Why this priority**: La Constitución prohíbe avanzar de feature o etapa sin fixtures deterministas reales en disco (sin mockear `libgit2`) y pruebas de contrato Core y CLI en verde.

**Independent Test**: Puede verificarse regenerando `fixtures/repos/merge-commit` en dos corridas independientes comprobando hashes idénticos contra su manifiesto y ejecutando las pruebas de integración del Core y CLI contra `simple-linear` y `merge-commit`.

**Acceptance Scenarios**:

1. **Given** el script generador de `fixtures/repos/merge-commit`, **When** se ejecuta en dos corridas independientes sin red, **Then** genera exactamente los mismos commits, padres múltiples en el commit merge, autores y marcas UTC definidas en su manifiesto.
2. **Given** los fixtures `simple-linear` y `merge-commit`, **When** se ejecuta `gittracer index [--full] [--json]` y luego `gittracer status --json`, **Then** los conteos de commits indexados, `last_indexed_commit`, `is_merge` y `index_state: "indexed"` coinciden al 100% con el manifiesto esperado de cada fixture, respetando `stdout`/`stderr`, `NO_COLOR` y los códigos de salida estables.

---

### Edge Cases

Los casos borde obligatorios (repositorios vacíos con `unborn HEAD`, commits merge con 2 o más padres y commits raíz, historial reescrito por `amend`/`rebase`/`reset`/`gc` o cambio de rama que vuelve `stale` al índice, fallos o cancelación a mitad de indexación, concurrencia de trabajos activos, limpieza al desvincular repositorio, archivos no UTF-8/binarios y linked worktrees) quedan detallados en la sección [Casos Borde y Comportamientos Límite](#casos-borde-y-comportamientos-límite).

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Persistencia SQLite Local-First por Repositorio)**: El núcleo DEBE almacenar una base de datos SQLite dedicada por repositorio dentro de su espacio aislado bajo `<app_data_dir>/repos/<repo_id>/` (p. ej. `index.db`). Queda PROHIBIDO crear, escribir o modificar archivos SQLite, WAL/SHM o temporales dentro de `.git` o del working tree del repositorio.
- **FR-002 (Esquema Relacional Inicial)**: La versión inicial de la base SQLite DEBE definir las tablas `repositories`, `commits`, `files`, `commit_files` e `index_jobs` (junto con el control interno de versión de esquema). En `SPEC-002`, `files` DEBE asignar un identificador determinista provisional `file_id` por `(repo_id, current_path)` sin crear todavía `file_path_history` ni lógica de renames (`SPEC-003`).
- **FR-003 (Migraciones Versionadas Forward-Only)**: El módulo de persistencia DEBE incluir un motor de migraciones versionadas estrictamente *forward-only* y atómicas por versión. Toda migración DEBE estar acompañada de una prueba automatizada que abra una base de datos de una versión previa y valide su actualización limpia al esquema actual sin pérdida de datos.
- **FR-004 (Recorrido de Historial vía `git2` sin Shell-Out)**: Toda lectura de commits, grafos de padres, árboles y diffs para poblar el índice o calcular estado `behind`/`stale` DEBE ejecutarse mediante `libgit2` (`git2`). Queda PROHIBIDO invocar al binario externo `git` por shell-out en el hot path de indexación, revalidación o consulta de estado.
- **FR-005 (Indexación Completa e Incremental)**: El Core y la CLI DEBEN soportar indexación completa (`Full`) e incremental (`Incremental`) a partir de `repositories.last_indexed_commit` hasta `HEAD`, recorriendo únicamente los commits aún no alcanzados cuando `last_indexed_commit` es ancestro de `HEAD`.
- **FR-006 (Idempotencia de Upserts)**: La escritura de commits, archivos y relaciones archivo-commit DEBE ser idempotente mediante upserts claveados por `hash` en `commits`, `(repo_id, current_path)` en `files` y `(commit_hash, path_at_commit)` en `commit_files`. Reindexar los mismos commits nunca debe producir filas duplicadas ni errores por clave repetida.
- **FR-007 (Seguimiento de Progreso No Bloqueante)**: El Core API DEBE exponer `reindex(target, mode)` retornando un `JobId` de forma no bloqueante mientras la indexación progresa en segundo plano, registrando ciclo de vida (`running`, `completed`, `failed`, `cancelled`), conteo/porcentaje de progreso, errores y marcas UTC en `index_jobs`, y permitiendo consultar el estado agregado mediante `index_status(target)` (y consulta del job).
- **FR-008 (Detección de Estado `behind` y `stale`)**: `index_status` y `repo_status` DEBEN evaluar en modo de solo lectura si el índice está al día (`indexed`), pendiente de avance lineal (`behind`) o inconsistente frente a cambios externos no rastreados (`stale`, ante `gc --prune`, `amend`, `rebase`, `reset` o cambio a rama divergente). Si el índice está `stale`, la indexación incremental sin `--full` DEBE rechazarse con error tipado `StaleIndexRequiresFull`.
- **FR-009 (Mantenimiento SQLite Fuera del Hot Path)**: Queda PROHIBIDO ejecutar `VACUUM` o `ANALYZE` durante `open_repo`, `repo_status`, `index_status` o la apertura rutinaria de la conexión SQLite.
- **FR-010 (Limpieza del Índice al Remover Repositorio)**: El Core DEBE exponer una operación explícita (`remove_repo_index`) para desvincular un repositorio eliminando de forma segura su directorio aislado completo en `<app_data_dir>/repos/<repo_id>/` (SQLite + metadatos locales) sin afectar `.git` ni el working tree.
- **FR-011 (Comando CLI `gittracer index` y Actualización de `status`)**: `gittracer-cli` DEBE implementar `gittracer index [--full] [--no-wait]` (soportando `--repo <path>`, `--json`, `--verbose` y `NO_COLOR`) y actualizar `gittracer status` para reportar el estado real del índice (`not_indexed`, `indexed`, `behind`, `stale`, `indexing`), `last_indexed_commit` y conteo de commits indexados cuando exista base de índice.
- **FR-012 (Fixture Determinista `merge-commit`)**: El proyecto DEBE añadir el generador determinista y manifiesto bajo `fixtures/repos/` para `merge-commit` (incluyendo al menos una rama divergente y un commit merge multipadre con autoría y fechas UTC fijas reproducibles offline).

---

### Contratos Observables (Core API, Esquema SQLite y CLI)

1. **Core API (`gittracer-core`)**:
   - `IndexMode`: `Full | Incremental` (en `reindex`); la CLI resuelve el modo efectivo según estado (`not_indexed` → `Full`, `indexed`/`behind` → `Incremental`, `stale` sin `--full` → error `StaleIndexRequiresFull`, `--full` → `Full`).
   - `IndexState`: evolución compatible hacia adelante del enum existente en `SPEC-001` con los valores serializados en `snake_case`: `"not_indexed"`, `"indexed"`, `"behind"`, `"stale"`, `"indexing"`.
   - `reindex(target, mode: IndexMode) -> Result<IndexJobHandle, CoreError>`: valida el repositorio, verifica que no exista otro job `running` para el mismo `repo_id`, inicializa el espacio aislado y la DB SQLite (si es `Full` sobre `not_indexed` o `stale`), crea el registro en `index_jobs` y lanza la ejecución en segundo plano retornando `job_id` e información inicial sin bloquear.
   - `index_status(target) -> Result<IndexStatus, CoreError>`: operación de **solo lectura** (no crea DB ni directorios si faltan) que retorna `{ api_version, repo_id, index_state, schema_version, last_indexed_commit, head_commit, indexed_commits_count, is_stale, stale_reason?, active_job?, last_job?, checked_at_utc }`.
   - `get_index_job(target, job_id) -> Result<IndexJobInfo, CoreError>` (y helper/espera para consumidores síncronos como CLI cuando no se pasa `--no-wait`): consulta el progreso actualizado de un trabajo específico en `index_jobs`.
   - `remove_repo_index(target) -> Result<RemoveRepoIndexResult, CoreError>`: rechaza si hay indexación activa (`IndexJobInProgress`) y elimina `<app_data_dir>/repos/<repo_id>/` de forma limpia e idempotente, devolviendo si existían datos eliminados y la ruta limpiada.
   - Actualización de `repo_status(target)`: conserva todos los campos de `SPEC-001` y rellena `index_state` con el estado real (`not_indexed`, `indexed`, `behind`, `stale`, `indexing`) en modo solo lectura.

2. **Esquema SQLite Inicial (Versión 1)**:
   - `repositories`: `id` (PK), `root_path`, `created_at` (UTC ISO-8601), `last_indexed_commit` (NULL si unborn o sin completar), `index_version` (entero de versión de esquema).
   - `commits`: `repo_id` (FK), `hash` (PK), `author_name`, `author_email`, `authored_at` (UTC ISO-8601), `message_subject`, `message_body`, `parent_hashes_json` (arreglo JSON ordenado de hashes padre), `is_merge` (booleano/entero `0|1`).
   - `files`: `repo_id`, `file_id` (PK estable provisional por `(repo_id, current_path)`), `current_path` (normalizado con `/`), `first_seen_commit`, `last_seen_commit`, restricción única `(repo_id, current_path)`.
   - `commit_files`: `commit_hash` (FK), `file_id` (FK), `path_at_commit` (normalizado con `/`), `change_type` (`add|mod|del`), `diff_summary` (`NULL` o resumen ligero sin blobs masivos en `SPEC-002`; reservado para expansión en `SPEC-004`), clave única `(commit_hash, path_at_commit)`.
   - `index_jobs`: `job_id` (PK), `repo_id`, `mode` (`full|incremental`), `status` (`running|completed|failed|cancelled`), `processed_commits`, `total_commits` (nullable), `progress` (`0.0..=1.0`), `error` (nullable), `started_at` (UTC ISO-8601), `finished_at` (nullable, UTC ISO-8601).

3. **CLI (`gittracer-cli`)**:
   - `gittracer index [--full] [--no-wait]`:
     - Objetivo por `--repo <path>` o `.` por defecto.
     - Sin `--no-wait` (default): espera la finalización del trabajo mostrando avance/resumen en español en `stdout` (respetando `NO_COLOR`), o emitiendo un único JSON estructurado al terminar cuando se pasa `--json`.
     - Con `--no-wait`: inicia el job en background y retorna inmediatamente el `job_id` y estado `"running"` en español o JSON.
     - Con `--full`: fuerza reindexación completa reconstruyendo el índice desde cero (también permite recuperarse de `stale` o `IndexCorrupted`).
   - `gittracer status`: actualizado para mostrar en salida humana y `--json` el estado real del índice (`index_state`), `last_indexed_commit` (si existe) y resumen cuando está `stale` o `behind`.

---

### Key Entities *(include if feature involves data)*

- **RepositoryIndexMeta (`repositories`)**: Registro raíz de persistencia del repositorio en su base SQLite; vincula `repo_id`, `root_path`, fecha de creación UTC, el puntero `last_indexed_commit` y la versión del esquema.
- **IndexedCommit (`commits`)**: Representación persistida de un commit Git con `hash`, autoría (`author_name`, `author_email`), fecha `authored_at` en UTC, asunto y cuerpo del mensaje, arreglo ordenado de padres (`parent_hashes_json`) e indicador booleano `is_merge`.
- **IndexedFile (`files`)**: Registro de cada ruta observada dentro del repositorio en `SPEC-002`, identificada por un `file_id` determinista provisional por `(repo_id, current_path)` y los commits extremos conocidos (`first_seen_commit`, `last_seen_commit`).
- **CommitFileEntry (`commit_files`)**: Relación atómica e idempotente por `(commit_hash, path_at_commit)` que captura el tipo de cambio (`add`, `mod`, `del`) introducido por un commit sobre una ruta normalizada.
- **IndexJob (`index_jobs`)**: Registro auditable y no bloqueante de cada ejecución de indexación (`job_id`, modo, estado, commits procesados/totales, progreso, error y marcas temporales UTC).
- **IndexStatus**: Instantánea de solo lectura del estado del índice (`index_state`, `last_indexed_commit`, conteo de commits indexados, diagnóstico `stale_reason` y trabajo activo o más reciente).

---

## Reglas de Negocio e Invariantes

1. **Idempotencia y Unicidad Estructural**:
   - Todo upsert en `commits` por `hash`, en `files` por `(repo_id, current_path)` y en `commit_files` por `(commit_hash, path_at_commit)` DEBE producir exactamente el mismo estado persistido si se re-ejecuta una o más veces sobre el mismo subconjunto de commits.
   - El orden de commits, rutas normalizadas (relativas a la raíz usando `/`, sin `./` ni `..`) y `parent_hashes_json` DEBE ser completamente determinista en cualquier sistema operativo (Windows/Linux/macOS).
2. **Garantía de Consistencia de `last_indexed_commit`**:
   - `repositories.last_indexed_commit` **SOLO** puede actualizarse al `HEAD` objetivo cuando el job completa exitosamente el procesamiento de todos los commits del rango y pasa a estado `completed`.
   - En modo `Full`, si la reconstrucción falla a mitad de camino, la base SQLite debe conservar su estado anterior intacto (mediante transacción atómica o aislamiento equivalente) o marcar `last_indexed_commit` consistente sin exponer un índice parcialmente truncado como `indexed`.
   - En modo `Incremental`, el rango de commits nuevo se persiste sin avanzar `last_indexed_commit` hasta confirmar la completitud del lote.
3. **Ejecución en Background Sin Bloqueo y Exclusión Mutua por Repositorio**:
   - En `gittracer-core`, `reindex()` nunca bloquea el hilo del consumidor esperando a recorrer todo el historial; el trabajo corre en segundo plano reportando progreso continuo en `index_jobs`.
   - Solo puede existir **un** trabajo en estado `running` simultáneamente por cada `repo_id`. Un segundo intento concurrente sobre el mismo repositorio DEBE rechazarse de inmediato con `CoreError::IndexJobInProgress` informando el `job_id` activo.
   - Si el proceso se cerró abruptamente dejando un registro `index_jobs` en `running` huérfano sin worker vivo en el proceso actual (p. ej. tras reinicio de CLI), la detección de lock/proceso debe evitar bloqueo permanente y marcar el job interrumpido como `failed` (por terminación inesperada) antes de aceptar un nuevo trabajo.
4. **Prohibición de `VACUUM` / `ANALYZE` en Apertura y Solo Lectura de `status`**:
   - Ni `open_repo`, ni `repo_status`, ni `index_status`, ni la apertura de conexiones SQLite pueden ejecutar `VACUUM` o `ANALYZE`.
   - `repo_status` e `index_status` mantienen la invariante estricta de solo lectura establecida en `SPEC-001`: si el repositorio no tiene directorio de datos o base SQLite todavía, **no** crean archivos ni carpetas en `app_data_dir` ni en `.git`.
5. **Versionado Forward-Only y Política de Limpieza**:
   - Toda evolución del esquema SQLite en el MVP debe ser *forward-only* y conservar trazabilidad explícita de `schema_version`.
   - Al ejecutar `remove_repo_index`, todos los artefactos locales asociados en `<app_data_dir>/repos/<repo_id>/` (DB, WAL/SHM, `repo-meta.json`) se eliminan por completo para respetar la privacidad local-first, sin tocar jamás `.git` ni el working tree.
6. **Idioma y Compatibilidad de Contratos**:
   - Nombres de tablas, columnas, tipos Rust, códigos de error (`code`) y claves JSON permanecen en inglés (`snake_case` en JSON y SQL); mensajes orientados al usuario, etiquetas CLI y descripciones de error (`message`) se entregan en **español**.
   - `CORE_API_VERSION` sigue SemVer (`0.2.0` o incremento compatible documentado si se agregan campos/operaciones; nunca emitir `panic` en límites públicos/IPC).

---

## Casos Borde y Comportamientos Límite

1. **Repositorio vacío sin commits (`unborn HEAD`)**:
   - Al ejecutar `gittracer index` o `reindex(Full)` sobre un repositorio `git init` con `0` commits, la operación tiene éxito: crea la base SQLite con esquema vigente, registra `repositories` con `last_indexed_commit = NULL`, registra `0` filas en `commits` y marca el job en `index_jobs` como `completed` (`progress = 1.0`).
   - Consultas posteriores a `index_status` reportan `index_state: "indexed"`, `indexed_commits_count: 0`, `last_indexed_commit: null`.
   - Cuando el usuario realiza posteriormente el primer commit en el repositorio, `index_status` pasa a `"behind"` y `gittracer index` (incremental) indexa el commit inicial sin exigir `--full`.
2. **Commits merge con múltiples padres y commits raíz**:
   - Commits con `0` padres (commit raíz o ramas `orphan` fusionadas): se comparan contra un tree vacío, registrando todos sus archivos como `add`.
   - Commits con `2` o más padres (incluyendo octopus merges con 3+ padres): se marcan con `is_merge = true`, persisten todos los hashes padre en orden dentro de `parent_hashes_json`, y para `commit_files` se calcula el diff del tree del commit merge respecto al tree de su primer padre (`parents[0]`). El recorrido del grafo DAG sigue todos los padres para no perder los commits propios de las ramas fusionadas.
3. **Historial reescrito (`amend`, `rebase`, `reset`), `fetch` y `gc` agresivo (`stale`)**:
   - Si `HEAD` avanzó y `last_indexed_commit` sigue existiendo en Git y es ancestro estricto de `HEAD` (incluyendo tras `git fetch` + fast-forward o merge): el estado es `"behind"` y permite actualización incremental.
   - Si `last_indexed_commit` dejó de existir en la base de objetos de Git (p. ej. tras `git gc --prune=now` sobre commits huérfanos) o dejó de ser ancestro de `HEAD` (p. ej. `git commit --amend`, `git rebase`, `git reset --hard HEAD~1` o cambio de rama hacia una historia divergente): el estado es `"stale"` con motivo explícito (`stale_reason`).
   - Ante estado `"stale"`, `gittracer index` sin `--full` falla limpiamente con `StaleIndexRequiresFull`; únicamente `gittracer index --full` (o `reindex(Full)`) reconstruye el índice eliminando los commits obsoletos que ya no pertenecen a la historia vigente.
4. **Fallo o cancelación a mitad de indexación**:
   - Si durante la indexación falla una operación de `git2`, se agota el espacio en disco, ocurre un error de E/S o se solicita/produce cancelación, el job se cierra en `index_jobs` con estado `failed` o `cancelled` (y mensaje en español en `error`), sin avanzar `repositories.last_indexed_commit`.
   - Ninguna condición de error puede dejar bloqueado indefinidamente el repositorio si el worker ya no está activo.
5. **Concurrencia de llamadas a `reindex` y `remove_repo_index`**:
   - Si existe un trabajo `running` vivo sobre el mismo `repo_id`, una nueva invocación de `reindex` o `remove_repo_index` falla con `IndexJobInProgress` (sin lanzar escritores paralelos que provoquen bloqueos `SQLITE_BUSY` destructivos).
   - Al ejecutar `remove_repo_index` sobre un repositorio ya limpio o nunca abierto, la operación responde de forma idempotente sin error (`removed: false`) y sin tocar el working tree ni `.git`.
6. **Linked worktrees, subdirectorios y rutas especiales**:
   - Al invocar `gittracer index` desde un subdirectorio anidado o un symlink válido, se resuelve la misma identidad `repo_id` que desde la raíz (heredado de `SPEC-001`).
   - Los linked worktrees mantienen su propio aislamiento por `repo_id` derivado de su ruta canónica.
   - Los archivos binarios, vacíos o con nombres no estrictamente UTF-8 se normalizan sin `panic` (sin decodificar contenido completo del blob en `SPEC-002`).

---

## Errores Esperados y Manejo de Fallos

| Error Core (`CoreError`) | Condición de disparo | Exit Code CLI | Canal | Comportamiento y recuperación |
|---|---|---|---|---|
| `InvalidPath` / *(Validación CLI)* | Ruta vacía, inexistente, symlink roto, archivo regular o flags inválidos | `1` | `stderr` | Aborta antes de abrir repo o base SQLite; `stdout` vacío. Mensaje en español. |
| `StaleIndexRequiresFull` | Se solicita indexación incremental (`gittracer index` sin `--full`) cuando el índice está `stale` | `1` | `stderr` | No altera la base SQLite ni `last_indexed_commit`; indica ejecutar `gittracer index --full`. |
| `IndexJobInProgress` | Se solicita `reindex` o `remove_repo_index` mientras hay otro job activo sobre el mismo repo | `1` | `stderr` | Incluye `job_id` activo en `details`; evita corrupción por escritores concurrentes. |
| `RepoNotFound` / `BareRepositoryUnsupported` | Ruta sin repositorio Git válido o repositorio `bare` | `2` | `stderr` | Heredado de `SPEC-001`; no crea archivos en `app_data_dir`. |
| `NotIndexed` | Se invoca operación que exige índice previo (p. ej. `reindex(Incremental)` sobre repo sin índice) | `2` | `stderr` | Indica en español que el repositorio aún no ha sido indexado y debe ejecutarse indexación inicial (`gittracer index`). |
| `IndexCorrupted` | Archivo SQLite dañado, ilegible o con esquema roto al abrir | `10` | `stderr` | Nunca sobrescribe ni borra el archivo automáticamente; sugiere `gittracer index --full` o limpieza explícita para reconstruir. |
| `UnsupportedSchemaVersion` | Base SQLite con versión de esquema superior a la soportada por el Core actual | `10` | `stderr` | Rechaza apertura sin degradar ni modificar la base de datos para proteger datos de una versión más nueva. |
| `PermissionDenied` / `IoError` / `GitError` | Fallo de permisos en `app_data_dir`, fallo de disco o error de `libgit2` (objeto corrupto, `HEAD` inválido) | `10` | `stderr` | Encapsula detalles sin `panic`, cierra el job como `failed` si había uno activo y mantiene `stdout` vacío. |

- **Regla de envoltura `--json` en errores**: Mantiene exactamente el contrato `ErrorEnvelope` de `SPEC-001` (`api_version`, `error.code`, `error.message`, `error.details` opcional) en `stderr`, dejando `stdout` con `0` bytes.

---

## Seguridad y Mutaciones

- **Sin mutaciones sobre el código ni `.git`**: `SPEC-002` es estrictamente de **solo lectura** respecto al código fuente del usuario, el working tree, el staging area y la carpeta `.git`. No modifica refs, objetos Git, configuración ni hooks.
- **Escrituras aisladas en `app_data_dir`**: Las únicas escrituras en disco ocurren dentro de `<app_data_dir>/repos/<repo_id>/` (metadatos y base SQLite local) para almacenar o limpiar el índice del repositorio.
- **Privacidad local-first**: Ningún dato de commits, rutas, correos de autores ni métricas se transmite fuera de la máquina local; no existen llamadas de red ni proveedores externos en `SPEC-002`.
- **Sin `preview`/`apply` todavía**: Las operaciones de mutación sobre el repositorio (`restore`, `revert-partial`, commit asistido) y el exit code `3` permanecen diferidos a `SPEC-006` y `SPEC-012`.

---

## Fuera de Alcance

Quedan explícitamente **excluidos** de `SPEC-002` y diferidos a especificaciones posteriores:

- **Detección de renames y linaje de archivos**: cálculo de similitud para renames, tabla `file_path_history`, `file_id` estable a través de cambios de ruta, APIs `file_history` / `commit_summary`, comando `gittracer history <path>` y fixture `with-renames` (`SPEC-003`).
- **Embeddings y VectorStore**: generación de `diff_summary` enriquecidos/truncados, trait `VectorStore` (`sqlite-vec` / `LanceDB`), tabla `embeddings` e integración con `EmbeddingProvider` (`SPEC-004`).
- **Consultas RAG y explicación causal**: `explain_query`, `related_commits`, recuperación híbrida y CLI `gittracer explain` (`SPEC-005`).
- **Mutaciones del repositorio**: regresión selectiva, `preview_*`, `apply_*`, `DiffPreview`, CLI `restore` / `revert-partial` y commits asistidos (`SPEC-006`, `SPEC-010`, `SPEC-012`).
- **Módulos, ownership y clustering**: tablas `modules`, `commit_modules`, `clusters`, `cluster_members`, CLI `gittracer module` y fixture `multi-module` (`SPEC-007`, `SPEC-013`).
- **UI Desktop y MCP Server**: interfaz Tauri 2 + Svelte 5 (`SPEC-008`, `SPEC-009`), capa agéntica TypeScript (`SPEC-010`) y servidor MCP (`SPEC-011`).
- **Capacidades Post-MVP**: side-channel multimedia (`media_attachments`), correlación CI y Modo Operador (`SPEC-016` a `SPEC-018`).

---

## Guardarrailes Aplicados y Decisiones Abiertas

### Guardarrailes aplicados (`constitution.md` y `guardrails.md`)
- **Principio I (Prioridad de Valor)**: Ejecuta secuencialmente la Etapa 1 (Parte 1) fortaleciendo la Knowledge Layer antes de mutaciones, UI o MCP, manteniendo apagadas por defecto las feature flags post-MVP.
- **Principio II (Arquitectura Unidireccional y Local-First)**: `gittracer-cli` consume únicamente `gittracer-core`; recorrido exclusivo con `libgit2` (`git2`) sin shell-out a `git` en hot paths; base SQLite aislada por repositorio fuera de `.git`; migraciones *forward-only*; upserts idempotentes; prohibición expresa de `VACUUM`/`ANALYZE` en apertura.
- **Principio III (Knowledge Layer)**: Indexación completa e incremental por `last_indexed_commit` en segundo plano reportando progreso vía `index_jobs` y detección de estado `stale` ante cambios externos no rastreados.
- **Principio V (Contratos Tipados y Consistentes)**: Cero `panic` a través de límites IPC/Core; rutas normalizadas con `/`; fechas UTC ISO-8601; CLI con `--json`, `NO_COLOR`, `stdout`/`stderr` separados y textos humanos en español.
- **Principio VI (Privacidad Local-First)**: Índice 100% local y limpieza completa de artefactos locales al remover un repositorio de gitTracer.
- **Principio VII (Testing Determinista)**: Integración real con `git2` y SQLite en disco temporal (sin mockear `libgit2`) contra `simple-linear` y el nuevo fixture determinista `merge-commit`, además de prueba obligatoria de migración desde versión previa de DB.

### Decisiones abiertas (diferidas a etapas futuras)
- **ADR-01 (`SPEC-004`)**: Elección definitiva entre `sqlite-vec` y `LanceDB` como `VectorStore`.
- **ADR-02 (`SPEC-004`)**: Modelo de embeddings por defecto y política de caché local.
- **ADR-03 (`SPEC-007`)**: Granularidad exacta de `Module`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Indexar en modo completo el repositorio fixture `simple-linear` y el fixture `merge-commit` persiste el 100% de los commits alcanzables desde `HEAD` y sus entradas en `commit_files` con coincidencia exacta frente a los manifiestos deterministas de ambos fixtures, completándose en menos de 1 segundo por fixture en entorno local.
- **SC-002**: Agregar un nuevo commit sobre `simple-linear` (o un clon temporal) y ejecutar indexación incremental procesa exclusivamente `1` commit nuevo (manteniendo `0` duplicados en `commits`, `files` y `commit_files`), y re-ejecutar `gittracer index` sin cambios mantiene exactamente el mismo conteo total de registros con `0` errores.
- **SC-003**: El 100% de las operaciones de indexación, actualización y limpieza (`index`, `status`, `remove_repo_index`) producen `0` archivos creados o modificados dentro de `.git` y dentro del working tree del repositorio inspeccionado.
- **SC-004**: Al invocar `reindex` desde el Core API sobre un repositorio de prueba, la llamada retorna el `JobId` en menos de 50 ms sin bloquear al hilo llamador, permitiendo observar el progreso en `index_jobs` / `index_status` hasta su finalización en estado `completed`.
- **SC-005**: Ante reescritura de historial (`amend` o `reset` en disco temporal) o pérdida del objeto `last_indexed_commit`, `index_status` y `gittracer status` detectan `index_state: "stale"` en el 100% de los casos, bloquean la indexación incremental sin `--full` (exit code `1`) y reconstruyen limpiamente el índice al invocar `--full`.
- **SC-006**: La prueba automatizada de migración *forward-only* abre una base SQLite generada con una versión de esquema anterior (`v0`/previa) y completa la actualización al esquema vigente conservando el 100% de los registros previos sin pérdida ni corrupción; y las pruebas ante DB corrupta o versión futura retornan `IndexCorrupted` / `UnsupportedSchemaVersion` (exit code `10`) preservando intacto el archivo en disco.
- **SC-007**: Invocar `remove_repo_index` sobre un repositorio indexado elimina el 100% de los archivos bajo su directorio `<app_data_dir>/repos/<repo_id>/` dejando el working tree y `.git` intactos, y la consulta posterior `repo_status` / `index_status` reporta `workspace_initialized: false` e `index_state: "not_indexed"`.
- **SC-008**: El generador del fixture `merge-commit` produce exactamente los mismos identificadores de commit (incluyendo padres múltiples) y marcas UTC en dos ejecuciones independientes offline, y la compuerta de CI local (`cargo test`, linter, verificación de formato y build de producción) finaliza con 100% de éxito y `0` advertencias críticas.

---

## Assumptions

- **Alcance del recorrido en `SPEC-002`**: El indexador recorre el grafo DAG alcanzable desde `HEAD` (incluyendo todas las ramas fusionadas en commits `merge`) y calcula `commit_files` en commits merge comparando contra el primer padre (`parents[0]`); el indexado multi-rama simultáneo independiente de `HEAD` queda fuera del alcance inicial de Etapa 1.
- **Resolución automática de modo en CLI**: `gittracer index` sin `--full` ejecuta `Full` cuando el estado es `not_indexed`, ejecuta `Incremental` cuando el estado es `indexed` o `behind`, y exige `--full` explícito (`StaleIndexRequiresFull`) cuando el estado es `stale`. En el Core API, invocar `reindex(..., IndexMode::Incremental)` sobre un repo `not_indexed` retorna `CoreError::NotIndexed`.
- **Semántica provisional de `files` antes de `SPEC-003`**: En `SPEC-002`, `files.file_id` se deriva de forma determinista por `(repo_id, current_path)` sin seguimiento de renames ni tabla `file_path_history`; `SPEC-003` extenderá el esquema mediante migración *forward-only* para mantener estabilidad de `file_id` a través de renames.
- **Exclusión de `remove` en CLI para SPEC-002**: Conforme a `plan/development-plan.md` y al skill `gittracer-cli`, `SPEC-002` expone la limpieza local al remover un repositorio como contrato público de `gittracer-core` (`remove_repo_index`) listo para consumidores (UI/futuras capas), limitando la superficie CLI de esta spec a `gittracer index [--full] [--no-wait]` y la actualización de `gittracer status`.
- **Prohibición de shell-out verificable**: Tanto la indexación como la detección de ancestría `behind`/`stale` utilizan exclusivamente `libgit2` (`git2`); únicamente los scripts generadores de fixtures offline bajo `fixtures/repos/` pueden emplear `git` conforme a la Constitución.
- **Idioma y localización**: Todos los mensajes humanos en CLI (`gittracer index`, `gittracer status`, errores de `CoreError`) se redactan en español, mientras que los códigos de error (`CoreError::code()`), claves JSON, símbolos Rust y DDL SQL permanecen en inglés.
