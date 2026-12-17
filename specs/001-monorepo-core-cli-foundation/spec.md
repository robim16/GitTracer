# Feature Specification: SPEC-001 — Cimientos del Monorepo, Core API Base y CLI Inicial

**Spec ID**: `SPEC-001`  
**Feature Branch**: `001-monorepo-core-cli-foundation`  
**Etapa del plan**: Etapa 0 — Cimientos (Semanas 1–2)  
**Precondición**: Ninguna (primer spec del proyecto)  
**Created**: 2026-12-13  
**Status**: Completed  
**Input**: User description: "SPEC-001 — 001-monorepo-core-cli-foundation: cimientos del monorepo Rust (gittracer-core y gittracer-cli), contratos fundacionales del Core (versionado semver CORE_API_VERSION, errores tipados sin panic en límites IPC, rutas normalizadas relativas al repositorio, marcas temporales UTC, feature flags internas apagadas por defecto para capacidades post-MVP), apertura y detección de repositorios Git locales (open_repo vía libgit2 sin shell-out), aislamiento local-first de datos por repositorio bajo el directorio de datos de la aplicación, comandos CLI iniciales `gittracer open [path]` y `gittracer status` (con flags `--repo`, `--json`, `--verbose`, soporte `NO_COLOR`, separación stdout/stderr y códigos de salida 0/1/2/10), más el fixture determinista `simple-linear` y validación de CI local."

---

## Resumen y Valor Causal

`SPEC-001` establece la base arquitectónica unidireccional y local-first de **gitTracer**: un núcleo compartido en Rust (`gittracer-core`) y una interfaz de línea de comandos de primera clase (`gittracer-cli`) que detectan, abren e inspeccionan repositorios Git locales directamente mediante `libgit2` (sin invocar al binario externo `git`), aíslan los metadatos locales de cada repositorio fuera de `.git` y exponen contratos estables versionados, rutas normalizadas y errores tipados sin `panic`. Aunque en Etapa 0 aún no se indexan commits ni se realizan mutaciones, estos cimientos garantizan que todas las capas futuras (Knowledge Layer, regresión selectiva, UI Desktop y servidor MCP) compartan desde el primer día una única fuente de verdad determinista, segura y no destructiva sobre el repositorio.

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Abrir y registrar un repositorio Git local con aislamiento local-first (Priority: P1)

Como usuario o consumidor técnico (CLI, futura UI o futuro agente), necesito abrir un repositorio Git local desde cualquier ruta válida (raíz, subdirectorio anidado o worktree vinculado) para verificar que es un repositorio soportado y preparar su espacio de trabajo aislado bajo el directorio de datos local de la aplicación sin modificar el directorio `.git` ni el working tree.

**Why this priority**: Es la puerta de entrada obligatoria de todo el producto. Sin detección determinista de repositorios, contratos estables en el Core ni aislamiento seguro fuera de `.git`, ninguna etapa posterior (indexación SQLite, RAG, restore ni MCP) puede operar de forma local-first.

**Independent Test**: Puede verificarse de forma independiente ejecutando `gittracer open <ruta>` (y llamando a `open_repo` del Core) sobre el repositorio fixture `simple-linear` con `GITTRACER_DATA_DIR` apuntando a un directorio temporal; debe completarse con éxito, devolver el descriptor del repositorio con `CORE_API_VERSION`, crear únicamente el subdirectorio aislado del repositorio en `GITTRACER_DATA_DIR` y dejar `.git` y el working tree intactos.

**Acceptance Scenarios**:

1. **Given** el repositorio fixture `simple-linear` en disco y un directorio de datos de aplicación vacío, **When** el usuario ejecuta `gittracer open fixtures/repos/simple-linear`, **Then** el comando finaliza con código `0`, imprime en `stdout` la confirmación en español con el identificador del repositorio y su raíz normalizada, crea el espacio aislado bajo el directorio de datos de la aplicación y no crea ni modifica ningún archivo dentro de `.git` ni del working tree.
2. **Given** un repositorio Git local válido y una ruta que apunta a un subdirectorio anidado dentro de ese repositorio, **When** el consumidor invoca `open_repo` o `gittracer open <subdirectorio>`, **Then** el sistema descubre automáticamente la raíz real del repositorio, resuelve la misma identidad aislada que al abrirlo desde la raíz y retorna código `0`.
3. **Given** una invocación al comando sin argumento posicional dentro de un repositorio válido, **When** el usuario ejecuta `gittracer open`, **Then** utiliza el directorio de trabajo actual (`.`) como objetivo, registra el espacio aislado del repositorio y retorna código `0`.
4. **Given** una llamada repetida de apertura sobre el mismo repositorio (ya sea por ruta directa o por un enlace simbólico equivalente), **When** el consumidor vuelve a ejecutar `gittracer open`, **Then** la operación resulta idempotente, reutiliza exactamente el mismo subdirectorio aislado derivado de la ruta canónica y actualiza su marca de apertura en formato UTC sin duplicar datos.

---

### User Story 2 - Consultar estado básico del repositorio en formato humano y JSON determinista (Priority: P1)

Como usuario de terminal o herramienta de automatización, necesito consultar el estado resumido de un repositorio Git (`gittracer status`) tanto en formato legible en español como en formato `--json` estructurado y determinista, para conocer su rama actual, último commit en UTC, estado del working tree y si ya cuenta con espacio inicializado o índice en gitTracer.

**Why this priority**: `gittracer status` valida de extremo a extremo la paridad entre el Core API y la CLI en Etapa 0, demostrando lectura real de Git sin shell-out y un contrato máquina determinista listo para scripts y capas superiores.

**Independent Test**: Puede probarse de manera independiente ejecutando `gittracer status` y `gittracer status --json` contra `simple-linear` (antes y después de `gittracer open`), verificando salida legible en español por defecto, JSON válido en `stdout` con esquema estable y marcas temporales UTC, y código de salida `0`.

**Acceptance Scenarios**:

1. **Given** el fixture `simple-linear` con historial lineal conocido y working tree limpio, **When** el usuario ejecuta `gittracer status --repo fixtures/repos/simple-linear --json`, **Then** el comando termina con código `0`, deja `stderr` vacío y emite por `stdout` un objeto JSON válido con `api_version` semver, rama actual, hash y fecha UTC (`...Z`) del commit `HEAD`, resumen limpio del working tree (`is_clean: true`), estado de índice `"not_indexed"`, marca `checked_at_utc` y `feature_flags` post-MVP todas en `false`.
2. **Given** un repositorio Git válido que todavía no fue abierto explícitamente con `gittracer open`, **When** el usuario ejecuta `gittracer status` dentro de ese repositorio, **Then** el comando funciona en modo solo lectura sin fallar ni crear carpetas en el directorio de datos, responde con código `0` e indica explícitamente que el espacio local aún no fue inicializado y que el repositorio está sin indexar (Etapa 0).
3. **Given** un repositorio recién inicializado (`git init`) con `0` commits (`unborn HEAD`), **When** el usuario ejecuta `gittracer status --json`, **Then** el comando finaliza con código `0`, reporta `is_unborn: true`, `head_commit: null` y la rama inicial configurada sin lanzar errores ni `panic`.
4. **Given** un repositorio con cambios modificados, staged o archivos sin rastrear en subcarpetas, **When** el usuario ejecuta `gittracer status --json` en cualquier sistema operativo (incluido Windows), **Then** el sistema reporta los conteos del working tree y todas las rutas internas relativas normalizadas respecto a la raíz del repositorio usando separadores `/` en orden lexicográfico determinista, sin alterar ningún archivo del repositorio.

---

### User Story 3 - Recibir diagnóstico técnico, errores tipados sin panic y control de salida en terminal (Priority: P2)

Como desarrollador o integrador de scripts, necesito que la CLI separe estrictamente los datos (`stdout`) de los errores (`stderr`), respete `NO_COLOR`, ofrezca detalle técnico opcional con `--verbose` y traduzca todo fallo esperado a errores tipados con códigos de salida estables (`0`, `1`, `2`, `10`), para integrar gitTracer de forma confiable en flujos automatizados y terminales diversas.

**Why this priority**: Garantiza confiabilidad operativa y contratos IPC/CLI limpios desde el inicio, evitando que fallos esperados (rutas inválidas, ausencia de repo, permisos, repos `bare`) provoquen `panic` o corrompan tuberías JSON.

**Independent Test**: Puede verificarse de forma independiente ejecutando comandos con flags inválidos, rutas inexistentes, directorios sin `.git`, repositorios `bare`, `NO_COLOR=1` y `--verbose` junto con `--json`, comprobando códigos de salida exactos, ausencia de secuencias ANSI y separación estricta entre `stdout` y `stderr`.

**Acceptance Scenarios**:

1. **Given** una ruta existente que no pertenece a ningún repositorio Git, **When** el usuario ejecuta `gittracer open <ruta>` o `gittracer status --repo <ruta> --json`, **Then** el proceso termina con código `2`, deja `stdout` completamente vacío y escribe en `stderr` el error tipado `RepoNotFound` (en JSON estructurado si se pasó `--json`, con mensaje en español).
2. **Given** una invocación con flags desconocidos, argumentos conflictivos o una ruta inexistente/archivo regular, **When** el usuario ejecuta la CLI, **Then** termina con código `1`, deja `stdout` vacío y reporta el error de uso o validación en español por `stderr` sin crear directorios locales.
3. **Given** la variable de entorno `NO_COLOR=1` (o salida redirigida fuera de una TTY), **When** el usuario ejecuta `gittracer open` o `gittracer status`, **Then** la salida por `stdout` y `stderr` no contiene códigos de escape ANSI de color.
4. **Given** un repositorio abierto con `--verbose`, **When** el usuario ejecuta `gittracer status --verbose`, **Then** la salida humana amplía el resumen incorporando el bloque de diagnóstico técnico (ruta canónica de la raíz, ruta `.git` resuelta, directorio de datos aislado asignado, `CORE_API_VERSION`, estado desactivado `false` de las feature flags post-MVP y detalle completo ordenado de rutas modificadas o sin rastrear si las hay).

---

### User Story 4 - Validar determinismo con el fixture `simple-linear` y compuerta de CI local (Priority: P2)

Como mantenedor del proyecto, necesito contar con el repositorio fixture determinista `simple-linear` y una rutina verificable de pruebas y análisis estático local, para confirmar que el Core y la CLI cumplen los contratos de Etapa 0 antes de abrir Etapa 1.

**Why this priority**: La Constitución exige pruebas deterministas con repositorios reales en disco (prohibiendo mockear `libgit2` en integración) y compuertas de compilación/lint verdes antes de avanzar de etapa.

**Independent Test**: Puede verificarse regenerando o inspeccionando el fixture `simple-linear` y ejecutando la suite completa de validación local (`cargo test`, `cargo clippy`, `cargo fmt --check`) en entorno offline, comprobando reproducibilidad exacta de commits y paso total sin advertencias críticas.

**Acceptance Scenarios**:

1. **Given** el generador determinista del fixture `fixtures/repos/simple-linear`, **When** se ejecuta en dos corridas limpias independientes, **Then** produce exactamente la misma secuencia lineal de commits, mismos autores, mismas marcas temporales UTC y mismos identificadores de commit sin requerir conexión de red.
2. **Given** el workspace completo del proyecto con núcleo y CLI, **When** se ejecuta la validación de CI local (compilación completa, tests unitarios y de integración contra `simple-linear`, análisis estático de linter y verificación de formato), **Then** el 100% de las pruebas pasan en entorno offline y la compilación y el linter finalizan sin errores ni advertencias críticas.

---

### Edge Cases

Los casos borde críticos (repositorios `bare`, subdirectorios anidados, linked `worktrees`, submódulos, enlaces simbólicos, rutas inexistentes o de archivo, falta de permisos de lectura/escritura y repositorios con `unborn HEAD`) quedan especificados en detalle en la sección dedicada [Casos Borde y Comportamientos Límite](#casos-borde-y-comportamientos-límite).

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Estructura del Monorepo y Fronteras de Dependencia)**: El repositorio DEBE establecer la base del workspace Cargo con al menos los crates `gittracer-core` (motor de dominio y Git) y `gittracer-cli` (consumidor CLI). `gittracer-core` NO DEBE depender de `gittracer-cli`, capas UI, MCP, LLM ni transporte HTTP; todas las dependencias DEBEN fluir unidireccionalmente hacia `gittracer-core`.
- **FR-002 (Versionado Semántico y Contrato Core)**: `gittracer-core` DEBE exponer la constante pública `CORE_API_VERSION` en formato SemVer (`MAJOR.MINOR.PATCH`) e incluirla en los contratos de salida estructurados y respuestas de error IPC/JSON.
- **FR-003 (Errores Tipados sin Panic)**: Toda operación pública de `gittracer-core` DEBE retornar resultados tipados serializables a JSON y NO DEBE emitir `panic` a través de los límites hacia consumidores o fronteras IPC ante entradas inválidas, ausencia de repositorio, errores de permisos o fallos de `libgit2`.
- **FR-004 (Detección y Apertura vía `libgit2` sin Shell-Out)**: La operación `open_repo(path)` y la lectura de estado del repositorio DEBEN ejecutarse íntegramente mediante `libgit2` (`git2`). Queda PROHIBIDO invocar el binario externo `git` mediante shell-out en el flujo de apertura o consulta de estado.
- **FR-005 (Normalización de Rutas y Fechas UTC)**: Toda ruta interna de archivos dentro del repositorio expuesta por `gittracer-core` y `gittracer-cli` DEBE normalizarse de forma relativa a la raíz del repositorio usando separadores POSIX (`/`) independientemente del sistema operativo. Toda marca temporal expuesta por contratos Core y CLI DEBE expresarse en UTC en formato ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
- **FR-006 (Feature Flags Post-MVP Apagadas por Defecto)**: El núcleo DEBE definir una estructura explícita de feature flags internas para las capacidades post-MVP (`multimedia`, `ci_diagnostics`, `operator_mode`), todas inicializadas en `false` por defecto y sin activar flujos operativos en Etapa 0.
- **FR-007 (Aislamiento Local-First Fuera de `.git`)**: Cada repositorio abierto DEBE recibir un directorio aislado bajo el directorio local de datos de la aplicación. Queda PROHIBIDO escribir metadatos, bases de datos o archivos temporales de gitTracer dentro del directorio `.git` o del working tree del repositorio inspeccionado.
- **FR-008 (Comandos CLI Iniciales y Banderas Globales)**: `gittracer-cli` DEBE proveer los comandos `gittracer open [path]` y `gittracer status`, soportando las banderas globales `--repo <path>`, `--json` y `--verbose` con semántica equivalente al Core.
- **FR-009 (Experiencia de Terminal, Idioma y Canales de Salida)**: La CLI DEBE emitir salida humana en español por defecto, respetar la variable de entorno `NO_COLOR` (deshabilitando color ANSI cuando está definida y no vacía, o cuando la salida no sea TTY), enviar datos exclusivamente a `stdout` y enviar errores exclusivamente a `stderr`.
- **FR-010 (Códigos de Salida Estables)**: La CLI DEBE mapear los resultados de ejecución a códigos de salida deterministas: `0` (éxito), `1` (error de uso o validación de entrada), `2` (repositorio no encontrado o tipo de repositorio no soportado) y `10` (error interno de Git, Core o permisos/E/S del sistema), reservando el código `3` para futuras operaciones con preview/apply.
- **FR-011 (Fixture Determinista `simple-linear`)**: El proyecto DEBE incluir un generador determinista y el repositorio fixture `fixtures/repos/simple-linear` (con commits lineales, archivo único rastreado, autoría y marcas UTC reproducibles) apto para ejecutar pruebas de integración reales contra `libgit2` sin acceso a red.
- **FR-012 (Compuerta de CI Local)**: El proyecto DEBE documentar y soportar la validación local reproducible mediante compilación completa, ejecución de pruebas unitarias, de contrato e integración sobre `simple-linear`, verificación de linter y comprobación de formato sin errores ni advertencias críticas.

---

### Contratos Observables (Core API, CLI y Espacio Local)

1. **Core API (`gittracer-core`)**:
   - `CORE_API_VERSION` (cadena en formato SemVer, valor inicial `"0.1.0"`).
   - `FeatureFlags`: `{ multimedia: false, ci_diagnostics: false, operator_mode: false }` (todas desactivadas por defecto).
   - `open_repo(path)`: descubre y valida el repositorio Git vía `libgit2`, resuelve la raíz canónica y la identidad aislada local, inicializa/actualiza su descriptor local mínimo fuera de `.git` y retorna un descriptor tipado (`RepoHandle`) con `api_version`, `repo_id`, `name`, `canonical_root`, `git_dir`, `is_worktree`, `data_dir`, `opened_at_utc` y `feature_flags`.
   - `repo_status(target)`: inspecciona el estado de solo lectura del repositorio (por ruta o handle) sin crear directorios locales si aún no existen, retornando `RepoStatus` con `api_version`, `repo_id`, `canonical_root`, `git_dir`, `is_worktree`, `data_dir`, `workspace_initialized`, `index_state` (`"not_indexed"` en Etapa 0), `head_branch`, `is_unborn`, `is_detached`, `head_commit` (hash + `commit_time_utc` o `null`), `worktree` (`is_clean`, conteos `staged`, `modified`, `untracked` y rutas relativas internas normalizadas ordenadas lexicográficamente), `feature_flags` y `checked_at_utc`.
   - `CoreError`: enumeración tipada serializable a JSON (`code` en inglés estable + `message` en español + `details` opcional sin datos sensibles).

2. **CLI (`gittracer-cli`)**:
   - `gittracer open [path]` (donde `[path]` por defecto es `.`; acepta `--repo <path>` si no contradice `[path]`): abre/registra el repositorio y muestra confirmación legible en español o JSON en `stdout`.
   - `gittracer status` (usa `--repo <path>` o `.` por defecto): inspecciona e informa estado del repositorio, workspace local y working tree en español o JSON en `stdout`.
   - Banderas globales: `--repo <path>`, `--json`, `--verbose`.
   - Variables de entorno soportadas en Etapa 0: `NO_COLOR` (control de color en terminal) y `GITTRACER_DATA_DIR` (override determinista del directorio base de datos de la aplicación).

---

### Key Entities *(include if feature involves data)*

- **RepoHandle**: Representación tipada de un repositorio Git local válido abierto por el Core. Incluye identidad determinista (`repo_id`), nombre lógico, ruta canónica de trabajo, ubicación de `.git`, indicador de worktree vinculado, ruta de su directorio aislado en `app_data_dir`, versión del contrato (`CORE_API_VERSION`), fecha UTC de apertura y estado de feature flags.
- **RepoStatus**: Instantánea de solo lectura del estado presente de un repositorio en Etapa 0. Agrupa identidad, bandera de inicialización de workspace local (`workspace_initialized`), estado de índice (`not_indexed`), estado de `HEAD` (`head_branch`, `is_unborn`, `is_detached`, `head_commit` con timestamp UTC), resumen del working tree (`WorktreeSummary`) y marca temporal `checked_at_utc`.
- **WorktreeSummary**: Resumen del estado del working tree calculado sin mutaciones, compuesto por `is_clean`, conteos (`staged`, `modified`, `untracked`) y rutas afectadas normalizadas respecto a la raíz con separadores `/` en orden determinista.
- **LocalRepoWorkspace**: Carpeta aislada bajo `<app_data_dir>/repos/<repo_id>/` que contiene únicamente metadatos mínimos de registro en Etapa 0 (`repo-meta.json` con `repo_id`, `canonical_root`, `opened_at_utc` y `core_api_version`), sin almacenar aún bases SQLite de commits.
- **FeatureFlags**: Configuración interna inmutable por defecto en el MVP que expone el estado desactivado (`false`) de capacidades post-MVP (`multimedia`, `ci_diagnostics`, `operator_mode`).
- **CoreError**: Error tipado y serializable del Core (`InvalidPath`, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied`, `IoError`, `GitError`) que nunca produce `panic` en fronteras IPC.

---

## Reglas de Negocio e Invariantes

1. **Resolución determinista del directorio de datos local**:
   - El directorio base `app_data_dir` se resuelve en el siguiente orden de prioridad:
     1. Variable de entorno explícita `GITTRACER_DATA_DIR` (si está definida y no vacía), permitiendo ejecución aislada y determinista en pruebas y entornos portables.
     2. Directorio estándar de datos locales del sistema operativo para la aplicación `gittracer` (p. ej. `%LOCALAPPDATA%\gittracer` en Windows, `$XDG_DATA_HOME/gittracer` o `~/.local/share/gittracer` en Linux, `~/Library/Application Support/gittracer` en macOS).
   - Dentro de `app_data_dir`, cada repositorio se aísla bajo `repos/<repo_id>/`, donde `<repo_id>` se deriva de forma determinista como `<slug_sanitizado>-<sha256_12>` a partir de la ruta canónica del working tree del repositorio.
   - **Invariante de aislamiento**: Ninguna operación de Etapa 0 (`open_repo`, `repo_status`, `gittracer open`, `gittracer status`) puede crear, modificar o eliminar archivos dentro de `.git` ni del working tree del repositorio inspeccionado.

2. **Alcance y diferenciación entre `gittracer open [path]` y `gittracer status`**:
   - Si se omite `[path]` en `open` o `--repo` en `status`, el objetivo por defecto es el directorio de trabajo actual (`.`).
   - `gittracer open [path]` valida el repositorio e **inicializa o actualiza** su `LocalRepoWorkspace` (`repo-meta.json`) en `app_data_dir`.
   - `gittracer status` es estrictamente de **solo lectura**: puede ejecutarse directamente sobre cualquier repositorio Git válido sin haber ejecutado `open` previamente; en ese caso informa `workspace_initialized: false` y `index_state: "not_indexed"` sin crear directorios ni archivos en disco.

3. **Invariantes de normalización de rutas, fechas y versionado**:
   - Toda ruta **interna** de archivos dentro del repositorio devuelta por el Core o la CLI DEBE normalizarse respecto a la raíz del repositorio usando `/` como separador (normalizando `\` en Windows), sin prefijos `./` redundantes ni componentes `..`. Las rutas de **frontera del sistema anfitrión** (`canonical_root`, `git_dir`, `data_dir`) se expresan como rutas absolutas canónicas del sistema operativo.
   - Toda marca temporal (`opened_at_utc`, `checked_at_utc`, `commit_time_utc`) DEBE serializarse en UTC con precisión de segundos en formato ISO-8601 terminado en `Z` (p. ej. `2026-12-13T20:00:00Z`).
   - Todo contrato público de respuesta y error estructurado DEBE declarar `api_version` igual a `CORE_API_VERSION` y mantener las feature flags post-MVP en `false`.

4. **Comportamiento determinista de salida humana vs `--json`**:
   - **Salida `--json`**:
     - Usa exclusivamente claves en inglés en `snake_case`, esquema estable (incluyendo `api_version`, `feature_flags` y metadatos completos de `RepoHandle` / `RepoStatus`) y ausencia total de secuencias de escape ANSI de color.
     - Las colecciones de rutas o cambios se ordenan de forma lexicográfica determinista por ruta normalizada.
     - En caso de éxito emite un único documento JSON válido por `stdout` y nada en `stderr`.
     - Combinar `--json --verbose` preserva el esquema JSON válido único en `stdout` sin emitir líneas de depuración no estructuradas.
     - En caso de error emite un único objeto JSON de error por `stderr` (`{ "api_version": "...", "error": { "code": "...", "message": "..." } }`) y deja `stdout` completamente vacío.
   - **Salida humana por defecto**:
     - Todos los textos, etiquetas, encabezados y mensajes de error orientados al usuario final están en **español**.
     - Por defecto muestra un resumen conciso de alta densidad (nombre del repo, rama/`HEAD`, estado del working tree, estado de inicialización local e índice); al pasar `--verbose` despliega el bloque técnico completo (`canonical_root`, `git_dir`, `data_dir`, `CORE_API_VERSION`, `feature_flags` y listado ordenado de rutas afectadas).
     - El color se habilita únicamente cuando la salida correspondiente es una TTY interactiva y `NO_COLOR` no está definido (o está vacío); si `NO_COLOR` está definido con cualquier valor no vacío, se suprime todo código de color tanto en `stdout` como en `stderr`.

---

## Casos Borde y Comportamientos Límite

1. **Repositorios `bare` (sin working tree)**:
   - Un repositorio `bare` carece de working tree y raíz de archivos relativos necesarios para el modelo de gitTracer.
   - Tanto `open_repo` como `gittracer open` y `gittracer status` DEBEN rechazarlo con el error tipado `BareRepositoryUnsupported` (código de salida `2` en CLI), sin crear directorio de datos local en `app_data_dir`.

2. **Subdirectorios anidados dentro de un repositorio**:
   - Si `[path]` o `--repo` apunta a una carpeta interna (p. ej. `mi-repo/crates/core/src`), `libgit2` descubre automáticamente hacia arriba la raíz real del repositorio.
   - La identidad `repo_id`, la `canonical_root` y el `data_dir` resueltos coinciden exactamente con los obtenidos al invocar el comando desde la raíz del repositorio.

3. **Git `worktrees` vinculados y submódulos**:
   - **Linked worktrees**: Si `.git` es un archivo que apunta al `gitdir` de un worktree vinculado, `open_repo` y `status` lo aceptan (`is_worktree: true`), utilizan la raíz del worktree como `canonical_root` y aíslan su espacio en `app_data_dir` por la ruta canónica de ese worktree.
   - **Submódulos**: En Etapa 0, si se abre un repositorio padre que contiene submódulos, no se desciende recursivamente a indexar ni reportar el historial interno de los submódulos; si el usuario abre directamente la ruta dentro de un submódulo con `.git` válido, se trata conforme al descubrimiento estándar de `libgit2`.

4. **Rutas con enlaces simbólicos (*symlinks*)**:
   - Las rutas de entrada válidas que atraviesen symlinks se canonicalizan antes de calcular `repo_id` y `canonical_root`, garantizando que distintos alias hacia el mismo repositorio físico compartan exactamente un único espacio aislado en `app_data_dir`.
   - Si un symlink apunta a un destino roto o inexistente, se trata como ruta inválida (`InvalidPath`, código `1`).

5. **Rutas inexistentes, vacías o que apuntan a un archivo regular**:
   - Si la ruta proporcionada en `[path]` o `--repo` está vacía, no existe en el sistema de archivos o apunta a un archivo regular en lugar de un directorio, el sistema DEBE fallar de inmediato con `InvalidPath` (código `1` en CLI), sin intentar crear directorios en `app_data_dir`.

6. **Conflictos de argumentos en `gittracer open`**:
   - Si el usuario especifica simultáneamente argumento posicional `[path]` y `--repo <path>` con valores distintos en `gittracer open`, la CLI DEBE rechazar la invocación como uso inválido con código de salida `1`.

7. **Falta de permisos de lectura o escritura**:
   - Si el proceso carece de permisos para leer la carpeta del repositorio o `.git`, o si durante `gittracer open` / `open_repo` falla la creación/escritura del espacio aislado en `app_data_dir` por `PermissionDenied` o sistema de archivos de solo lectura, el sistema DEBE abortar con `PermissionDenied` / `IoError` (código `10` en CLI) y garantizar limpieza atómica (no dejar carpetas parciales o `repo-meta.json` corrupto en `app_data_dir`).
   - En `gittracer status` (solo lectura), la ausencia de la carpeta del repositorio dentro de `app_data_dir` NO es un error: simplemente reporta `workspace_initialized: false`. Únicamente falla con código `10` si existen permisos bloqueados explícitamente al inspeccionar el estado.

8. **Repositorio recién inicializado sin commits (`unborn HEAD`)**:
   - Un repositorio creado con `git init` que aún no tiene commits (`HEAD` apuntando a una rama sin crear) es un repositorio válido.
   - `open_repo` y `gittracer status` DEBEN tener éxito (código `0`), reportando `is_unborn: true`, `head_commit: null` y el nombre de la rama inicial configurada (junto con archivos sin rastrear o staged si existen).

---

## Errores Esperados y Manejo de Fallos

| Error Core (`CoreError`) | Condición de disparo | Exit Code CLI | Canal | Comportamiento y recuperación |
|---|---|---|---|---|
| `InvalidPath` | Ruta vacía, inexistente, symlink roto o apunta a archivo regular | `1` | `stderr` | Aborta antes de abrir repo o tocar `app_data_dir`; `stdout` permanece vacío. Mensaje claro en español solicitando una ruta de directorio válida. |
| *(Validación CLI)* | Flag desconocido, falta de valor en `--repo`, argumentos conflictivos (`[path]` vs `--repo`) | `1` | `stderr` | Los errores de parseo de argumentos se normalizan estrictamente al código `1` (evitando el `2` por defecto del parser); `stdout` permanece vacío. |
| `RepoNotFound` | El directorio existe y es accesible, pero ni él ni sus ancestros contienen un repositorio Git válido | `2` | `stderr` | No crea directorios en `app_data_dir`; `stdout` vacío. Mensaje en español indicando la ruta evaluada donde no se detectó repositorio Git. |
| `BareRepositoryUnsupported` | El repositorio descubierto es `bare` (sin working tree) | `2` | `stderr` | Rechaza explícitamente el repositorio `bare` en español sin crear espacio en `app_data_dir`; `stdout` vacío. |
| `PermissionDenied` | Permisos insuficientes para leer el repositorio/worktree o escribir en `app_data_dir` durante `open` | `10` | `stderr` | Falla sin dejar archivos parciales ni directorios huérfanos en `app_data_dir`; `stdout` vacío. |
| `IoError` / `GitError` | Objeto `.git` corrupto, `HEAD` dañado o fallo inesperado de E/S / `libgit2` | `10` | `stderr` | Encapsula el código/detalle técnico de `libgit2` o E/S sin `panic` y sin filtrar secretos; `stdout` vacío. |

- **Regla de envoltura `--json` en errores**: Cuando se pasa `--json` y la ejecución falla con cualquier código distinto de `0`, `stdout` DEBE permanecer vacío (0 bytes) y `stderr` DEBE emitir una línea JSON válida:
  ```json
  {
    "api_version": "0.1.0",
    "error": {
      "code": "RepoNotFound",
      "message": "No se encontró un repositorio Git válido en la ruta especificada."
    }
  }
  ```
- **Regla anti-panic en límites IPC**: Ninguna condición de error (ni rutas no UTF-8, `.git` corrupto, `unborn HEAD` o fallo de permisos) puede generar un `panic` que atraviese la frontera pública de `gittracer-core`.

---

## Seguridad y Mutaciones

- **Modo operativo en Etapa 0**: Estrictamente **solo lectura** respecto al código fuente, working tree, índice Git (`.git/index`) e historial del repositorio.
- **Sin mutaciones Git**: `SPEC-001` no implementa ni ejecuta comandos de escritura sobre Git (`restore`, `revert-partial`, `commit`, `reset`, `checkout`, `stash`). Por ello no aplican aún flujos `preview`/`apply` ni el código de salida `3`, el cual queda reservado para `SPEC-006`.
- **Escrituras permitidas**: Únicamente `gittracer open` / `open_repo` escribe `repo-meta.json` dentro del subdirectorio aislado de la aplicación en `app_data_dir`, de forma atómica y nunca dentro de `.git`.

---

## Fuera de Alcance

Quedan explícitamente **excluidos** de `SPEC-001` y diferidos a sus especificaciones correspondientes:

- Persistencia en base de datos SQLite, migraciones y recorrido/indexación de historial de commits (`SPEC-002`).
- Detección de renames, asignación de `file_id` y consultas de historial de archivos (`SPEC-003`).
- Generación de embeddings, integración con `VectorStore` (`sqlite-vec` / `LanceDB`) y consultas RAG / `explain_query` (`SPEC-004`, `SPEC-005`).
- Operaciones de mutación del working tree o commits: `restore`, `revert-partial`, `preview_*` y `apply_*` (`SPEC-006`, `SPEC-012`).
- Clasificación por módulos, cálculo de ownership y clustering (`SPEC-007`, `SPEC-013`).
- Interfaz gráfica Desktop en Tauri 2 + Svelte 5 (`SPEC-008`, `SPEC-009`).
- Capa de orquestación agéntica en TypeScript y servidor MCP (`SPEC-010`, `SPEC-011`).
- Capacidades Post-MVP: side-channel multimedia (`SPEC-016`), correlación diagnóstica de CI (`SPEC-017`) y Modo Operador (`SPEC-018`), cuyas feature flags internas permanecen apagadas (`false`) en `SPEC-001`.

---

## Guardarrailes Aplicados y Decisiones Abiertas

### Guardarrailes aplicados (`constitution.md` y `guardrails.md`)
- **Principio I (Identidad Causal y Prioridad de Valor)**: Respeta el orden de Etapa 0 sin adelantar features genéricas ni capacidades post-MVP (flags internas desactivadas por defecto).
- **Principio II (Arquitectura Unidireccional y Local-First)**: `gittracer-cli` consume únicamente los contratos públicos de `gittracer-core`; prohibición estricta de shell-out a `git` en apertura/status; aislamiento de datos en `app_data_dir` fuera de `.git`.
- **Principio V (Interfaces Consistentes y Contratos Tipados)**: `CORE_API_VERSION` semver, cero `panic` en fronteras, rutas normalizadas con `/`, marcas UTC, CLI ciudadana de primera clase (`--json`, `--verbose`, `NO_COLOR`, `stdout`/`stderr`, códigos de salida estables) y mensajes de usuario en español frente a contratos/código en inglés.
- **Principio VII (Testing Determinista)**: Pruebas de integración reales contra el fixture determinista `fixtures/repos/simple-linear` en disco temporal sin mockear `libgit2` y sin dependencia de red externa.

### Decisiones abiertas (diferidas a etapas futuras)
- **ADR-01 (`SPEC-004`)**: Elección definitiva entre `sqlite-vec` y `LanceDB` como `VectorStore`.
- **ADR-02 (`SPEC-004`)**: Modelo de embeddings por defecto y política de caché local.
- **ADR-03 (`SPEC-007`)**: Granularidad exacta de `Module`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Un usuario o consumidor puede abrir el repositorio fixture `simple-linear` y consultar su estado tanto en modo humano (español) como estructurado (`--json`) obteniendo el 100% de coincidencia determinista en identidad de repositorio, estado del working tree (con rutas internas relativas normalizadas con `/` cuando haya cambios), commit `HEAD`, marca temporal UTC y estado `"not_indexed"` en menos de 200 ms por invocación local tras compilación.
- **SC-002**: El 100% de los comandos `open` y `status` ejecutados sobre `simple-linear` y repositorios de prueba producen `0` archivos nuevos o modificados dentro de `.git` y dentro del working tree del repositorio inspeccionado.
- **SC-003**: El 100% de los casos de error cubiertos (`InvalidPath`, argumentos CLI inválidos, `RepoNotFound`, `BareRepositoryUnsupported`, `PermissionDenied`, `GitError`) retornan su código de salida exacto (`1`, `2` o `10`), dejan `stdout` con `0` bytes, emiten diagnóstico claro en `stderr` y producen `0` procesos terminados por `panic`.
- **SC-004**: El generador del fixture `simple-linear` produce exactamente los mismos identificadores de commit y marcas temporales UTC en dos ejecuciones independientes en entorno offline sin acceso a red.
- **SC-005**: La ejecución secuencial de `gittracer open` desde la raíz, un subdirectorio anidado o un enlace simbólico al mismo repositorio resuelve el 100% de las veces el mismo `repo_id` y reutiliza el mismo directorio aislado en `app_data_dir`.
- **SC-006**: La compuerta de CI local (compilación completa de producción, pruebas unitarias/contrato/integración sobre `simple-linear`, análisis de linter y verificación de formato) finaliza con el 100% de pruebas aprobadas y `0` errores o advertencias críticas.

---

## Assumptions

- Los errores de rutas sintácticamente inválidas, vacías, inexistentes o que apuntan a archivos regulares se clasifican como `InvalidPath` (código de salida `1` de validación de entrada), reservando `RepoNotFound` (código `2`) para directorios existentes donde no se encuentra un repositorio Git válido y `BareRepositoryUnsupported` (código `2`) para repositorios `bare`.
- Los worktrees vinculados se consideran repositorios válidos con su propia identidad aislada derivada de la ruta canónica del working tree del worktree (no compartida con el checkout principal), y los submódulos no se recorren recursivamente en Etapa 0.
- Un repositorio recién inicializado con `0` commits (`unborn HEAD`) es válido en Etapa 0 y se reporta con `is_unborn: true` y `head_commit: null`.
- `gittracer open` persiste en Etapa 0 únicamente un archivo ligero de metadatos de workspace (`repo-meta.json`) dentro de `<app_data_dir>/repos/<repo_id>/`, posponiendo la creación de la base SQLite a `SPEC-002`.
- La variable `NO_COLOR` sigue la convención estándar: cualquier valor no vacío desactiva el color en salida humana (`stdout` y `stderr`), mientras que ausencia o cadena vacía permite color solo en terminales interactivas (TTY).
- La variable `GITTRACER_DATA_DIR` permite sobreescribir el directorio base de datos locales de la aplicación en cualquier sistema operativo para garantizar aislamiento total en pruebas automatizadas y entornos portables.
- Todas las decisiones sobre casos borde, errores esperados y reglas de negocio e invariantes acordadas en la indagación previa quedaron incorporadas en sus secciones dedicadas sin ambigüedades pendientes para Etapa 0 (quedando únicamente diferidos los ADR-01, ADR-02 y ADR-03 a sus etapas correspondientes).
