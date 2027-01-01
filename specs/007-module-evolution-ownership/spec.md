# Feature Specification: Evolución de Módulos, Ownership Básico y Clustering Base (`SPEC-007`)

**Feature Branch**: `007-module-evolution-ownership` (rama `feature/007-module-evolution-ownership` a crear al iniciar implementación)

**Created**: 2027-01-01

**Status**: Draft — Listo para planificación (`/speckit-plan`)

**Etapa del plan**: Etapa 4 — Módulos + ownership básico (Semanas 8–9) | **Precondición**: `SPEC-006` Done

**Skills de referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`

**Input**: User description: "SPEC-007 (Etapa 4 — Módulos + ownership básico): cierre de la decisión arquitectónica abierta sobre granularidad exacta de `Module` (heurística configurable por prefijos de carpetas y reglas explícitas); persistencia en tablas `modules`, `commit_modules` y estructura base `clusters` / `cluster_members`; operaciones Core `list_modules()`, `module_evolution(module, from?, to?)`, `ownership_stats(module | path)` y agrupación básica de commits relacionados por módulo/ventana temporal/paths solapados; comando CLI `gittracer module <name>` (evolución, autores y métricas); y fixture determinista `multi-module`."

---

## Cierre de Decisión Arquitectónica Abierta: ADR-03 (`Module` Granularity)

- **Estado**: Aprobada por indagación con el usuario (2027-01-01)
- **Problema**: Definir cómo se mapea una ruta normalizada del repositorio (`path`) a un identificador lógico de módulo (`Module`) de forma determinista, offline y adaptable a repositorios simples y monorepos.
- **Decisión**:
  1. **Precedencia de reglas explícitas**: Si existe una configuración local de módulos (archivo TOML/JSON opcional fuera del código fuente del core, sin acoplar a formatos propietarios), las reglas explícitas de prefijo de ruta (`path_prefix -> module_name`) tienen prioridad sobre la heurística automática. En caso de múltiples prefijos coincidentes, gana el **prefijo más largo (más específico)**.
  2. **Fallback heurístico por defecto**: Si ningún prefijo explícito aplica, se asigna el módulo según la estructura de directorios normalizada:
     - Archivos en la raíz del repositorio (sin separador `/`) se asignan al módulo reservado `root` (marcado con `is_root = true`).
     - Rutas bajo un **prefijo contenedor reconocido** por defecto (`crates/`, `packages/`, `apps/`) con al menos dos niveles de carpeta se agrupan por **segundo nivel** (ej. `crates/auth/src/lib.rs` → `crates/auth`).
     - Cualquier otra ruta con al menos un directorio se agrupa por **primer nivel** (ej. `docs/guide.md` → `docs`).
  3. **Idempotencia y huella de reglas (`rules_fingerprint`)**: El conjunto efectivo de reglas (explícitas + lista de prefijos contenedor + versión heurística) genera una huella determinista registrada en el índice. Si las reglas cambian respecto al último indexado, la indexación incremental **marca la necesidad de reindexación completa (`--full`)** o recomputación de módulos en lugar de mezclar mapeos inconsistentes silenciosamente.
- **Alternativas descartadas**:
  - Heurística fija únicamente de primer nivel (agrupa todo `crates/` o `packages/` en un solo módulo inútil en monorepos).
  - Archivo `.gittracer/modules.toml` obligatorio versionado en el repo (obliga a modificar repositorios ajenos antes de poder explorarlos).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Descubrir y listar módulos del repositorio (Priority: P1)

Un desarrollador abre un repositorio multi-módulo ya indexado y necesita ver de inmediato qué módulos existen (tanto detectados por heurística como declarados explícitamente), cuántos commits y archivos abarca cada uno y si alguno corresponde a archivos en raíz (`root`) o a una definición explícita sin actividad.

**Why this priority**: Es la puerta de entrada al eje de navegación por módulo (diferencial central de gitTracer frente a clientes Git tradicionales). Sin un inventario consistente de módulos no se puede consultar evolución ni ownership.

**Independent Test**: Indexar el fixture `multi-module` y ejecutar `list_modules()` desde Core API (y la vista de listado desde CLI). Verificar que aparecen exactamente los módulos esperados (incluyendo `root` si existen archivos en raíz), ordenados deterministamente, con conteos exactos de commits y archivos y bandera `is_root`.

**Acceptance Scenarios**:

1. **Given** el fixture `multi-module` indexado con reglas por defecto, **When** el usuario llama a `list_modules()`, **Then** el sistema devuelve todos los módulos detectados (incluyendo los de segundo nivel bajo `crates/`/`packages/`/`apps/` si existen y `root` para archivos en raíz) con `module_id`, `name`, `path_prefix`, `is_root`, `source` (`explicit` | `heuristic` | `root`), `commit_count` y `file_count`.
2. **Given** una configuración explícita de módulos que define un módulo sin archivos ni commits todavía (`empty-mod`), **When** el usuario lista los módulos, **Then** `empty-mod` aparece con `commit_count = 0`, `file_count = 0` y `source = explicit`.
3. **Given** un repositorio aún no indexado, **When** el usuario invoca `list_modules()`, **Then** el sistema retorna `NotIndexed` (CLI exit code `2`) sin crear módulos parciales ni inventar datos.

---

### User Story 2 - Inspeccionar evolución causal de un módulo en un rango temporal (Priority: P1)

Un desarrollador necesita entender cómo ha evolucionado un módulo específico (`crates/auth`, `api`, `docs`, etc.) a lo largo de todo su historial o dentro de una ventana temporal UTC (`from` / `to`), identificando qué commits fueron exclusivos del módulo, cuáles fueron transversales (`cross_module`) y qué métricas agregadas resumen su actividad.

**Why this priority**: Materializa el pilar **Pasado** del Knowledge Layer a nivel de módulo, permitiendo navegar cambios arquitectónicos sin reconstruir manualmente `git log` por directorio.

**Independent Test**: Sobre el fixture `multi-module` indexado, ejecutar `module_evolution("...", from?, to?)` y `gittracer module <name> [--from <utc>] [--to <utc>] [--json]`, verificando la lista cronológica de commits, la marca `cross_module` con `touched_modules`, los contadores de archivos afectados y el comportamiento ante rangos vacíos o inválidos.

**Acceptance Scenarios**:

1. **Given** el fixture `multi-module` indexado, **When** el usuario consulta `gittracer module <name>` (sin rango), **Then** la CLI imprime en `stdout` (con exit code `0`) la cabecera del módulo, métricas agregadas (total de commits, commits cross-module, archivos únicos, autores únicos), lista de commits con hash corto/largo, fecha UTC, autor, asunto y si toca otros módulos.
2. **Given** un commit que modifica archivos en dos módulos simultáneamente (Módulo A y Módulo B), **When** el usuario consulta la evolución de A o de B, **Then** el commit aparece en **ambos** historiales con `cross_module = true` y `touched_modules` conteniendo ambos nombres ordenados.
3. **Given** un archivo renombrado desde el Módulo A hacia el Módulo B en el commit `C`, **When** el usuario consulta evolución de A y B, **Then** el commit `C` se atribuye al **módulo destino (B)** para la operación de rename, preservando intacto el linaje completo por `file_id` en el historial de archivo y permitiendo rastrear el origen del archivo.
4. **Given** un rango temporal válido `from <= to` donde el módulo no tuvo commits, **When** el usuario ejecuta `module_evolution(module, from, to)`, **Then** el sistema retorna éxito (exit code `0`) con lista vacía de commits, `commit_count = 0` y el rango consultado explícito.
5. **Given** un módulo inexistente o un rango invertido (`from > to`), **When** el usuario consulta la evolución, **Then** retorna `ModuleNotFound` (exit code `2`) o `InvalidDateRange` (exit code `1`) respectivamente, con mensaje en español por `stderr`.

---

### User Story 3 - Consultar ownership objetivo por módulo o ruta (Priority: P1)

Un desarrollador o agente necesita saber quién conoce realmente un módulo o un archivo (`ownership_stats(module | path)`), basado únicamente en evidencia verificable del historial Git real, filtrable por ventana temporal opcional (`from` / `to`).

**Why this priority**: Refuerza el pilar **Presente** (ownership real) y sienta la base exacta que consumirán la UI de Etapa 5 y la tool MCP `get_module_ownership` de Etapa 6.

**Independent Test**: Sobre el fixture `multi-module`, invocar `ownership_stats` tanto por `module` como por `path` (con y sin rango UTC) y comprobar que la suma de porcentajes y contadores de commits únicos / archivos tocados por autor coincide exactamente con la historia determinista del fixture.

**Acceptance Scenarios**:

1. **Given** un módulo con commits de múltiples autores en `multi-module`, **When** se invoca `ownership_stats` por módulo, **Then** retorna la lista ordenada de contribuyentes agrupados por `author_email` normalizado en minúsculas, incluyendo `author_email`, `display_name`, `unique_commits`, `files_touched`, `commit_share_pct`, `file_touch_share_pct`, `ownership_score` (ponderación objetiva combinada de commits únicos y archivos tocados), `first_commit_at_utc` y `last_commit_at_utc`.
2. **Given** un autor que realizó commits con el mismo email en distintas capitalizaciones (ej. `Dev@Example.com` y `dev@example.com`), **When** se calcula ownership, **Then** ambos se consolidan en una única entrada `dev@example.com`.
3. **Given** dos commits con el mismo nombre de autor pero **emails distintos**, **When** se calcula ownership en el MVP, **Then** se mantienen como entradas separadas (no se fusionan heurísticamente ni vía `.mailmap` en esta etapa).
4. **Given** un `path` que cambió de nombre en el historial, **When** se consulta `ownership_stats` por `path`, **Then** el cálculo incluye todo el linaje del `file_id` correspondiente (siguiendo renames).
5. **Given** un módulo explícito vacío (`commit_count = 0`) o un rango temporal sin actividad, **When** se consulta `ownership_stats`, **Then** retorna éxito con lista vacía de contribuyentes y totales en `0` (sin división por cero ni `NaN`).

---

### User Story 4 - Agrupación básica de commits relacionados por módulo, ventana temporal y paths solapados (Priority: P2)

Un desarrollador quiere ver agrupaciones básicas de commits relacionados (estructura `clusters` y `cluster_members`) cuando revisa un módulo, para detectar ráfagas de trabajo coherentes que comparten módulo, proximidad temporal y archivos solapados.

**Why this priority**: Prepara la estructura de datos y el agrupamiento causal base (`clusters` / `cluster_members`) sin adelantar la visualización gráfica de Post-MVP (`SPEC-013`).

**Independent Test**: Indexar `multi-module` (que contiene ráfagas deterministas de commits relacionados dentro de un mismo módulo y commits aislados) y comprobar que se persisten grupos consistentes en `clusters`/`cluster_members` y se exponen en la salida de `module_evolution` / `gittracer module <name> --json`.

**Acceptance Scenarios**:

1. **Given** el fixture `multi-module` indexado con dos o más commits del mismo módulo dentro de la ventana temporal configurada que comparten al menos un `file_id`/`path` solapado (o alto acoplamiento estructural), **When** el pipeline de indexación o cálculo de clusters básicos se ejecuta, **Then** los agrupa en un `cluster` con `cluster_id`, `module_id`, `label` tentativo determinista (no LLM), `created_at` y miembros con `score` en `[0.0, 1.0]`.
2. **Given** una reindexación ejecutada dos veces sin nuevos commits, **When** se consultan `clusters` y `cluster_members`, **Then** no existen clusters ni membresías duplicadas (idempotencia estricta).

---

### Edge Cases

- **Archivos en raíz sin subdirectorio de módulo** (ej. `README.md`, `Cargo.toml`, `.gitignore`): Se asignan automáticamente al módulo reservado `root` (`is_root = true`), visible en `list_modules()` y consultable vía `gittracer module root`.
- **Commits que tocan múltiples módulos simultáneamente**: Se persisten con relación **N:M** en `commit_modules`; el commit aparece en la evolución y conteo de **cada** módulo afectado, marcado con `cross_module = true` y la lista `touched_modules`.
- **Módulos vacíos**: Solo se persisten y retornan si están definidos en configuración explícita (con `commit_count = 0`, `file_count = 0` y ownership vacío). Un directorio vacío sin archivos en Git ni regla explícita no genera módulo.
- **Archivos renombrados entre módulos distintos**: En el commit de rename, la asociación de módulo para ese cambio se atribuye al **módulo destino**, preservando el linaje completo por `file_id` en `file_path_history` y en `file_history`/`ownership_stats(path)`.
- **Autores con múltiples emails o identidades en Git**: Se agrupan estrictamente por `author_email` normalizado en minúsculas y sin espacios laterales. Emails distintos permanecen separados en el MVP (unificación vía `.mailmap`/alias queda fuera de alcance).
- **Rango temporal sin actividad (`from <= to`)**: Retorna éxito (exit code `0`) con listas vacías y contadores en `0`, sin generar errores ni warnings fatales.
- **Configuración explícita de módulos inválida o malformada**: Si el usuario provee/configura reglas explícitas inválidas (prefijo vacío, nombre duplicado o sintaxis inválida), se retorna `InvalidModuleConfig` (exit code `1`) con mensaje claro en español, sin corromper el índice existente.
- **Cambio de reglas de módulos tras indexación previa**: La indexación incremental compara el `rules_fingerprint` almacenado; si difiere, no mezcla silenciosamente asignaciones antiguas y nuevas, sino que advierte/falla exigiendo reindexación completa (`--full`) o marca el índice como `stale`.
- **Reindexación incremental sin cambios de reglas**: Solo calcula e inserta `commit_modules` (y actualiza conteos/clusters afectados) para los commits nuevos, de forma idempotente y sin duplicar filas en `modules`, `commit_modules`, `clusters` ni `cluster_members`.
- **Operación en `dirty-worktree`**: Las consultas de módulos, evolución y ownership son estrictamente de lectura sobre el índice SQLite y nunca modifican ni se bloquean por cambios sin commitear en el working tree.
- **Rutas con separadores Windows (`\`) o prefijos `./`**: Toda ruta y `path_prefix` se normaliza a separadores `/` relativos a la raíz del repositorio antes de evaluar la regla `path → module`.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: El sistema **DEBE** implementar la resolución determinista `path → module` conforme a **ADR-03**: reglas explícitas locales (gana el prefijo más largo) con fallback heurístico a módulo `root` para archivos en raíz, segundo nivel para prefijos contenedor por defecto (`crates/`, `packages/`, `apps/`) y primer nivel para cualquier otro directorio.
- **FR-002**: El sistema **DEBE** añadir una migración SQLite forward-only versionada (v6 sobre el esquema v5 de `SPEC-006`) que cree las tablas `modules`, `commit_modules`, `clusters` y `cluster_members`, más el registro del `rules_fingerprint` de módulos, con claves foráneas, índices de consulta y prueba automatizada de migración desde v5 hacia v6 sin pérdida de datos.
- **FR-003**: El sistema **DEBE** poblar `modules` y `commit_modules` de manera idempotente durante la indexación completa e incremental en `gittracer-core`, sin shell-out al binario `git`.
- **FR-004**: El sistema **DEBE** exponer la operación Core `list_modules()` retornando la lista ordenada de módulos con identificador estable (`module_id`), `name`, `path_prefix`, `is_root`, `source` (`explicit` | `heuristic` | `root`), `commit_count` y `file_count`.
- **FR-005**: El sistema **DEBE** exponer la operación Core `module_evolution(module, from?, to?)` retornando metadatos del módulo, rango UTC aplicado, métricas agregadas (`commit_count`, `cross_module_commit_count`, `unique_file_count`, `unique_author_count`), commits ordenados cronológicamente (con `cross_module` y `touched_modules`) y clusters relacionados del módulo.
- **FR-006**: El sistema **DEBE** exponer la operación Core `ownership_stats(target: Module | Path, from?, to?)` calculando métricas objetivas por `author_email` normalizado en minúsculas: `unique_commits`, `files_touched`, `commit_share_pct`, `file_touch_share_pct`, `ownership_score`, `first_commit_at_utc` y `last_commit_at_utc`.
- **FR-007**: La fórmula por defecto de `ownership_score` **DEBE** ser objetiva, determinista y explicable: promedio ponderado igualitario (`0.5 * commit_share_pct + 0.5 * file_touch_share_pct`) sobre el total de commits únicos y toques de archivo dentro de la ventana consultada (respetando `0.0` cuando no hay actividad, sin `NaN`).
- **FR-008**: El sistema **DEBE** implementar agrupación básica determinista de commits relacionados por módulo usando tres señales estructurales: mismo módulo (`commit_modules`), proximidad dentro de una ventana temporal configurable (default: 7 días UTC entre commits adyacentes del grupo) y solapamiento de `file_id`/rutas; persistiendo los grupos en `clusters` y `cluster_members` sin depender de LLMs ni red externa.
- **FR-009**: El sistema **DEBE** exponer el comando CLI `gittracer module <name>` con soporte para `--from <UTC>`, `--to <UTC>`, `--list` (para listar módulos disponibles), `--repo <path>`, `--json` y respeto a `NO_COLOR`, enviando datos a `stdout` y errores a `stderr` con exit codes estables (`0`, `1`, `2`, `10`).
- **FR-010**: El repositorio **DEBE** incluir un script generador determinista y su manifest para el fixture `fixtures/repos/multi-module`, cubriendo múltiples módulos (incluyendo al menos un prefijo contenedor de segundo nivel como `crates/<mod>` y un módulo de primer nivel como `docs/`), archivos en raíz (`root`), commits cross-module, un rename entre módulos, múltiples autores (incluida diferencia de mayúsculas en email) y ráfagas de commits relacionados para clustering básico.
- **FR-011**: Todos los identificadores, nombres de APIs, tablas, errores tipados y comentarios técnicos **DEBEN** estar en inglés; todos los mensajes de error orientados al usuario y salida humana de CLI **DEBEN** estar en español.

### Reglas de Negocio e Invariantes

1. **Invariante de unicidad en `commit_modules`**: Cada par `(commit_hash, module_id)` aparece a lo sumo una vez en `commit_modules`, incluso si el commit modifica múltiples archivos del mismo módulo.
2. **Invariante de conteo cross-module**: Si un commit toca `k >= 2` módulos distintos, contribuye en `+1` al `commit_count` de cada uno de esos `k` módulos y tiene `cross_module = true` con `touched_modules` de longitud `k`.
3. **Invariante de suma de ownership**: Cuando `total_commits > 0` y `total_file_touches > 0`, la suma de `ownership_score` de todos los autores del conjunto resulta en `100.0` (± tolerancia de redondeo de punto flotante `<= 0.01`). Si no hay actividad, todos los totales y listas retornan `0` / vacío.
4. **Invariante de normalización de identidad**: La clave de agrupación de autores en `ownership_stats` es `author_email.trim().to_ascii_lowercase()`. El `display_name` mostrado corresponde al nombre más reciente registrado en ese email dentro del conjunto consultado.
5. **Invariante de atribución en renames inter-módulo**: Un `change_type = 'rename'` de `old_path` (módulo A) a `new_path` (módulo B) atribuye ese cambio de archivo al módulo destino B en `commit_modules`, sin borrar el historial previo del mismo `file_id` cuando residía en A.
6. **Invariante de consistencia en reindex incremental**:
   - Si `rules_fingerprint` no cambió: el indexador incremental procesa únicamente commits nuevos desde `last_indexed_commit`, hace upsert idempotente en `modules`/`commit_modules` y actualiza los clusters afectados sin duplicar filas.
   - Si `rules_fingerprint` cambió: el indexador incremental no corrompe el índice con reglas mixtas; señala `StaleIndexRequiresFull` / recomienda reindexación completa (`gittracer index --full`).
7. **Invariante de lectura pura**: Ninguna operación de `SPEC-007` (`list_modules`, `module_evolution`, `ownership_stats`, `gittracer module`) modifica el working tree, `.git` ni crea commits.
8. **Invariante de evidencia real**: Todas las métricas, autores y commits provienen del índice SQLite alimentado por `git2`. Queda prohibido inferir o inventar autores/commits ausentes del índice.

### Errores Esperados y Manejo de Fallos

| Error tipado (`CoreError`) | Condición | Exit code CLI | Mensaje / Recuperación esperada (español) |
|---|---|---|---|
| `NotIndexed` | El repositorio no ha sido indexado localmente todavía. | `2` | Indicar al usuario que ejecute `gittracer index` primero. |
| `ModuleNotFound` *(nuevo)* | El módulo solicitado en `module_evolution` u `ownership_stats` no existe en `modules` (ni en reglas explícitas ni en heurística). | `2` | Informar que no se encontró el módulo `<name>` y sugerir `gittracer module --list`. |
| `PathNotFound` *(existente)* | La ruta indicada en `ownership_stats(path)` no existe en el historial indexado. | `2` | Informar que la ruta no fue encontrada en el historial indexado. |
| `InvalidDateRange` *(existente)* | `from` o `to` tienen formato UTC inválido, o `from > to`. | `1` | Detallar el bound inválido y el formato UTC esperado (`YYYY-MM-DD` o RFC 3339). |
| `InvalidModuleConfig` *(nuevo)* | El archivo de configuración explícita de módulos contiene sintaxis inválida, prefijo vacío o nombres duplicados. | `1` | Detallar la regla inválida sin sobrescribir el índice previo. |
| `StaleIndexRequiresFull` *(existente)* | Se intenta reindexación incremental tras un cambio en las reglas de módulos (`rules_fingerprint`). | `1` | Indicar que las reglas de módulos cambiaron y recomendar `gittracer index --full` (alineado al contrato existente de `SPEC-002`). |
| `GitError` / `IoError` *(existentes)* | Fallo interno de lectura en SQLite o `libgit2`. | `10` | Emitir error estructurado JSON/stderr sin `panic`. |

### Contratos de Interfaz (Core API y CLI)

- **Core API (`crates/gittracer-core`)**:
  - `list_modules(repo) -> Result<Vec<ModuleSummary>, CoreError>`
  - `module_evolution(repo, module: &str, from: Option<&str>, to: Option<&str>) -> Result<ModuleEvolution, CoreError>`
  - `ownership_stats(repo, target: OwnershipTarget, from: Option<&str>, to: Option<&str>) -> Result<OwnershipSummary, CoreError>` donde `OwnershipTarget` es `Module(String) | Path(String)`.
  - Todos los tipos de retorno derivan `Serialize`/`Deserialize`, incluyen `api_version` (`CORE_API_VERSION`), fechas en UTC y rutas normalizadas respecto a la raíz del repositorio.
- **CLI (`crates/gittracer-cli`)**:
  - `gittracer module --list [--repo <path>] [--json]`
  - `gittracer module <name> [--from <utc>] [--to <utc>] [--repo <path>] [--json]`
  - Salida humana clara en español (respetando `NO_COLOR`) mostrando: cabecera del módulo, métricas de evolución, tabla/resumen de autores/ownership, commits recientes/en rango (marcando `[cross-module]`) y clusters básicos detectados.
  - Salida `--json` determinista y serializable sin mezclar mensajes de diagnóstico en `stdout`.

### Key Entities

- **`Module`**: Representación lógica de un área del repositorio (`module_id`, `repo_id`, `name`, `path_prefix`, `is_root`, `source`: `explicit|heuristic|root`).
- **`CommitModule`**: Relación N:M entre un `Commit` y un `Module` (`commit_hash`, `module_id`).
- **`Cluster`**: Agrupación básica determinista de commits relacionados de un módulo (`cluster_id`, `repo_id`, `module_id`, `label`, `window_days`, `created_at`).
- **`ClusterMember`**: Pertenencia ponderada de un commit a un cluster (`cluster_id`, `commit_hash`, `score`).
- **`OwnershipEntry`**: Estadísticas objetivas por identidad de autor (`author_email`, `display_name`, `unique_commits`, `files_touched`, `commit_share_pct`, `file_touch_share_pct`, `ownership_score`, `first_commit_at_utc`, `last_commit_at_utc`).

### Fuera de Alcance *(Explicit Non-Goals)*

- **Visualización gráfica de clusters y grafo de acoplamientos** (pertenece a `SPEC-013`, Post-MVP).
- **UI desktop Tauri + Svelte 5** para navegar módulos/timeline/ownership (pertenece a `SPEC-008`, Etapa 5).
- **Reglas de permisos o ejecución autónoma en Modo Operador** (pertenece a `SPEC-018`, Post-MVP).
- **Unificación avanzada de identidades de autor** (`.mailmap`, heurística fuzzy por nombre o tabla de alias manuales): queda para Post-MVP; en el MVP solo se normaliza `author_email` en minúsculas.
- **Métricas de ownership basadas en líneas vivas (`git blame` semántico)** (pertenece a `SPEC-014`, Post-MVP).
- **Mutaciones del working tree o creación de commits** (no aplica en Etapa 4; el flujo `preview → apply` de Etapa 3 no se modifica).
- **Etiquetado semántico de clusters mediante LLM externo** (se mantiene determinista y offline en el Core).

---

## Guardarrailes Aplicados y Verificación Constitucional

- **Pilar causal (Principio I)**: Refuerza **Pasado** (evolución por módulo y clusters base) y **Presente** (ownership real y commits cross-module). No replica un cliente Git genérico ni adelanta features Post-MVP.
- **Arquitectura unidireccional y local-first (Principio II)**: Toda la lógica vive en `gittracer-core` sobre `git2` + SQLite; `gittracer-cli` únicamente consume los contratos del Core.
- **Knowledge Layer basado en evidencia (Principio III)**: Respuestas trazables a commits y rutas reales indexados, sin alucinaciones ni llamadas obligatorias a LLM.
- **Contratos e idioma (Principio V)**: APIs/errores/tablas en inglés, salida humana/documentación en español, JSON determinista sin `panic` y exit codes estables (`0/1/2/10`).
- **Testing determinista (Principio VII)**: Fixture `multi-module` reproducible con `git2` y SQLite reales en disco temporal; cero dependencia de red externa.
- **Instalador NSIS (Guardrail §11)**: `N/A — shell Tauri aún no implementado` (aplica a partir de Etapa 5 / `SPEC-008`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Al indexar el fixture `multi-module`, el 100% de las rutas normalizadas quedan asociadas de forma determinista a un módulo válido (incluyendo `root` para archivos en raíz y agrupación de segundo nivel bajo `crates/`, `packages/` o `apps/`).
- **SC-002**: El 100% de los commits cross-module del fixture `multi-module` aparecen en todos los módulos afectados con `cross_module = true` y sin duplicar filas en `commit_modules`.
- **SC-003**: Las métricas de `ownership_stats` sobre `multi-module` suman `100.0` (± `0.01`) en `ownership_score` para todo módulo/path con actividad, consolidando correctamente variaciones de mayúsculas en `author_email` y retornando `0`/vacío en rangos sin actividad.
- **SC-004**: El comando `gittracer module <name>` (humano y `--json`) y `gittracer module --list` completan en menos de 1 segundo sobre `multi-module` y devuelven exactamente los exit codes `0` (éxito / rango vacío), `1` (rango o config inválida) y `2` (no indexado / módulo o path inexistente).
- **SC-005**: La migración SQLite v5 → v6 se ejecuta sin pérdida de datos sobre bases preexistentes con commits, linaje de renames y embeddings, y una doble reindexación incremental sobre `multi-module` produce exactamente los mismos conteos en `modules`, `commit_modules`, `clusters` y `cluster_members`.
- **SC-006**: Las ráfagas de commits relacionados del fixture `multi-module` quedan agrupadas de forma reproducible en `clusters` / `cluster_members` sin depender de red ni modelos LLM externos.

---

## Assumptions

- `SPEC-006` se encuentra completada y la versión actual de esquema SQLite es `v5`.
- Los prefijos contenedor por defecto de la heurística ADR-03 son `crates/`, `packages/` y `apps/`, extensibles/sobreescribibles mediante configuración explícita local.
- La ventana temporal por defecto para agrupación básica de commits relacionados dentro de un mismo módulo es de **7 días UTC** entre commits consecutivos que comparten al menos un `file_id`/path.
- La ruta de configuración explícita de módulos es opcional (cuando no existe, el sistema opera íntegramente con la heurística por defecto).
- Las fechas aceptadas en `--from` / `--to` siguen el mismo contrato UTC ya utilizado en `SPEC-005` y `SPEC-006` (`YYYY-MM-DD` o timestamp RFC 3339 con timezone explícita).
