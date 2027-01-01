# Feature Specification: Desktop Shell & Evolution Timeline (`SPEC-008`)

**Feature Branch**: `feature/008-desktop-shell-evolution-timeline`
**Spec ID**: `SPEC-008`
**Slug**: `008-desktop-shell-evolution-timeline`
**Etapa del plan**: Etapa 5 — UI mínima Tauri + Svelte 5 (Semanas 9–12)
**Precondición**: `SPEC-007` (`007-module-evolution-ownership`) Done (mergeado en `develop` en `ed89f44`).
**Skills de referencia**: `gittracer`, `gittracer-frontend`, `gittracer-architecture`, `gittracer-api-core`, `gittracer-tests`.
**Created**: 2027-01-01
**Status**: Draft (indagación de casos borde, errores y reglas de negocio completada)

**Input**: Shell desktop en `crates/gittracer-tauri` (puro transporte IPC hacia `gittracer-core`, sin lógica Git ni acceso directo a SQLite) y aplicación `apps/desktop` en Svelte 5 + Tailwind CSS inspirada en la densidad y velocidad de Sublime Merge (sin clonar flujos propietarios), con localización en español sin textos hardcodeados, tema oscuro por defecto con alto contraste en diffs y cumplimiento WCAG AA (contraste mínimo 4.5:1 con clases explícitas de color de texto en botones, badges y chips), pantalla `Repo open` con `IndexProgress` no bloqueante y banner no modal para índice `stale`, navegación por evolución de archivo (siguiendo renames) y por módulo (`EvolutionTimeline`), visor `DiffPane` (`unified` / `side-by-side` resaltando renames) y atajos de teclado principales (`?`, `Esc`, navegación en timeline).

---

## Propósito y Valor Causal

gitTracer no es un cliente Git genérico con chat: es la capa de conocimiento causal del repositorio. `SPEC-008` materializa la primera interfaz visual de escritorio enfocada en **inspección de alta densidad del Pasado y el Presente**:

- Permite abrir un repositorio local y observar el estado de su índice causal sin bloquear la UI.
- Eleva la **evolución de archivos (siguiendo renames)** y la **evolución de módulos (con ownership)** a navegación de primera clase, con igual jerarquía a la que tendrá el panel de chat en `SPEC-009`.
- Ofrece lectura rápida de diffs (`unified` y `side-by-side`) con resaltado explícito de renames y ergonomía completa por teclado.

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Apertura de repositorio, estado del índice y repositorios recientes (Priority: P1)

Un desarrollador abre la aplicación de escritorio `gitTracer`, selecciona un repositorio Git local (o elige uno de la lista de recientes), inspecciona su estado (`HEAD`, estado del índice: sin indexar / parcial / indexado / `stale`), inicia o monitorea la indexación en segundo plano (`IndexProgress`) y puede remover el repositorio de la app limpiando su índice local tras confirmación explícita.

**Why this priority**: Sin apertura de repo y visibilidad no bloqueante del estado del índice no existe ningún flujo visual utilizable en desktop.

**Independent Test**: Abrir la app contra los fixtures `simple-linear`, `with-renames` y `multi-module` (sin indexar y ya indexados), verificar renderizado de `Repo open`, estado del índice, progreso no bloqueante al indexar, banner no modal si está `stale` y limpieza confirmada al remover un repositorio reciente.

**Acceptance Scenarios**:

1. **Given** un repositorio válido no indexado (`NotIndexed`), **When** el usuario lo abre en `Repo open`, **Then** la app muestra su ruta normalizada, rama/`HEAD` actual y un estado vacío explícito con el botón **"Indexar repositorio"** sin iniciar indexación automática al abrir.
2. **Given** un repositorio en proceso de indexación, **When** el usuario pulsa **"Indexar repositorio"** o **"Reindexar"**, **Then** el trabajo corre en segundo plano (`IndexProgress`), la interfaz permanece interactiva (sin bloquear scroll, navegación ni menús) y el progreso se actualiza hasta completar o fallar.
3. **Given** un repositorio con índice `stale` (detectado por `IndexState::Stale`), **When** el usuario lo abre o navega en él, **Then** aparece un **banner no modal** de alto contraste indicando el motivo (`StaleReason`) y una acción **"Reindexar"** (incremental o completa `--full` según el motivo reportado por el Core), permitiendo seguir inspeccionando el contenido existente.
4. **Given** un repositorio en la lista local de recientes, **When** el usuario elige **"Remover de gitTracer"**, **Then** la app solicita confirmación explícita y, al confirmar, invoca la limpieza del índice local (`remove_repo_index`) y elimina la entrada de recientes sin modificar `.git` ni el working tree.
5. **Given** una ruta seleccionada que no es un repositorio Git válido o es `bare`, **When** el usuario intenta abrirla, **Then** la app muestra un mensaje localizado en español claro (`RepoNotFound` / `BareRepositoryUnsupported`) sin `panic`, manteniendo el estado previo estable.

---

### User Story 2 - Navegación de evolución por archivo (siguiendo renames) y por módulo (Priority: P1)

Un desarrollador explora el historial causal de un archivo específico (`file_history` con `follow_renames: true` por defecto) o de un módulo (`list_modules` + `module_evolution` + `ownership_stats`) en el componente `EvolutionTimeline`, visualizando commits ordenados cronológicamente con alta densidad informacional, hashes cortos, autores, fechas UTC formateadas, badges de rename y distribución de ownership del módulo.

**Why this priority**: La evolución de archivos y módulos es el eje diferenciador central de gitTracer (Constitución I y III).

**Independent Test**: Abrir `with-renames` indexado y consultar la evolución del archivo renombrado comprobando que el timeline sigue la cadena completa `old_path → new_path` con badges de rename visibles; abrir `multi-module` indexado y alternar entre módulos comprobando evolución y resumen de ownership.

**Acceptance Scenarios**:

1. **Given** el fixture `with-renames` indexado, **When** el usuario selecciona la ruta actual del archivo renombrado en el selector de archivos, **Then** `EvolutionTimeline` muestra el linaje completo (`follow_renames: true` por defecto) e incluye un badge explícito `old_path → new_path` con contraste WCAG AA en cada commit de rename.
2. **Given** el fixture `multi-module` indexado, **When** el usuario cambia al modo de navegación **Por módulo** y selecciona un módulo de `list_modules`, **Then** `EvolutionTimeline` muestra los commits asociados a ese módulo y el resumen de `ownership_stats` (autores y participación) coherente con `gittracer module` en CLI.
3. **Given** un archivo con toggle manual **"Seguir renames"** desactivado, **When** el usuario desactiva dicho toggle, **Then** el timeline se recarga solicitando `follow_renames: false` al Core y muestra únicamente los commits bajo la ruta exacta.
4. **Given** un archivo o módulo con historial extenso (>200 entradas), **When** el usuario hace scroll o navega con teclado, **Then** `EvolutionTimeline` usa renderizado virtualizado/paginado para mantener fluidez sin bloquear el hilo principal.

---

### User Story 3 - Inspección de diffs en `DiffPane` (unified / side-by-side y renames) (Priority: P2)

Al seleccionar un commit en `EvolutionTimeline`, el desarrollador inspecciona el detalle del commit (`commit_summary`) y sus cambios en `DiffPane`, pudiendo alternar entre modo **`unified`** (por defecto) y **`side-by-side`** (preferencia persistida en estado de UI), con alto contraste visual en adiciones/eliminaciones y resaltado claro de archivos renombrados.

**Why this priority**: Comprender *qué* y *por qué* cambió en cada punto del linaje requiere un visor de diffs rápido, legible y accesible.

**Independent Test**: Seleccionar un commit de modificación y un commit de rename en `with-renames`, alternar entre `unified` y `side-by-side`, confirmar resaltado de rename y probar un diff que supere el umbral de truncamiento (verificando aviso + botón **"Mostrar diff completo"**).

**Acceptance Scenarios**:

1. **Given** un commit seleccionado en `EvolutionTimeline`, **When** se carga `DiffPane`, **Then** muestra encabezado compacto del commit (hash corto, mensaje, autor, fecha UTC, estadísticas) y renderiza el diff en modo `unified` por defecto.
2. **Given** un usuario en `DiffPane`, **When** alterna el modo de vista a `side-by-side`, **Then** el diff se reorganiza en dos columnas alineadas con alto contraste y la preferencia queda persistida en el estado local de la UI.
3. **Given** un commit que contiene un archivo renombrado, **When** se visualiza en `DiffPane`, **Then** el encabezado y badge del archivo resaltan explícitamente la transición `old_path → new_path` (con clase de texto explícita WCAG AA ≥ 4.5:1).
4. **Given** un commit cuyo diff supera el umbral de seguridad de renderizado (500 líneas o 100 KB), **When** se abre en `DiffPane`, **Then** la UI muestra una vista truncada con aviso explícito y un botón **"Mostrar diff completo"** para expandirlo bajo demanda sin congelar la app.

---

### User Story 4 - Ergonomía de teclado, accesibilidad WCAG AA y localización en español (Priority: P2)

Un desarrollador opera los flujos principales únicamente con teclado (`?` para abrir ayuda de atajos, `Esc` para cerrar overlays/modales/búsquedas activas, `j`/`k` y flechas ↑/↓ para moverse por `EvolutionTimeline`, `Tab`/`Shift+Tab` para cambiar foco entre paneles) en una interfaz 100% localizada en español (sin textos hardcodeados) con tema oscuro por defecto y contraste WCAG AA verificado.

**Why this priority**: La velocidad tipo Sublime Merge, la accesibilidad WCAG AA y la localización española sin hardcoding son invariantes constitucionales y de reglas globales.

**Independent Test**: Recorrer `Repo open` → `EvolutionTimeline` → `DiffPane` → modal de ayuda `?` → `Esc` usando solo teclado; validar ausencia de literales UI hardcodeados fuera del diccionario i18n; comprobar ratios de contraste ≥ 4.5:1 en botones, badges, chips y diffs.

**Acceptance Scenarios**:

1. **Given** la ventana principal con foco fuera de un campo de texto, **When** el usuario presiona `?`, **Then** se abre un overlay compacto con la lista localizada de atajos de teclado disponibles.
2. **Given** un overlay, diálogo de confirmación o panel de ayuda abierto, **When** el usuario presiona `Esc`, **Then** se cierra el elemento superpuesto más reciente y el foco regresa al control disparador.
3. **Given** el foco en `EvolutionTimeline`, **When** el usuario presiona `j` / `↓` o `k` / `↑`, **Then** avanza o retrocede la selección de commit actualizando `DiffPane` de forma inmediata.
4. **Given** cualquier botón, badge de rename, chip de estado (`stale`, `indexado`, `sin indexar`) o botón de acción en la UI, **When** se auditan sus estilos en estado default, hover y active, **Then** posee clases de color de texto explícitas y garantiza contraste ≥ 4.5:1 (WCAG AA) sobre su fondo sólido en tema oscuro.

---

## Casos Borde y Comportamientos Límite

1. **Apertura de repo sin indexar (`NotIndexed`) vs parcialmente indexado vs `stale`**:
   - **`NotIndexed`**: mostrar estado vacío con ruta normalizada, `HEAD`/rama y botón explícito **"Indexar repositorio"** (no auto-indexar al abrir).
   - **Parcialmente indexado / job en curso**: mostrar `IndexProgress` no bloqueante con progreso actualizado y permitir explorar los commits/módulos ya disponibles cuando existan.
   - **`Stale`**: mostrar banner no modal persistente con motivo (`StaleReason`) y botón **"Reindexar"** (eligiendo modo incremental o `--full` según indique el Core, por ejemplo ante `StaleIndexRequiresFull`).
2. **Cambio de repositorio en caliente con job de indexación en curso**:
   - Cambiar a otro repositorio **NO** bloquea la UI ni espera a que termine el job previo.
   - La UI limpia/cancela la suscripción visual del job del repositorio anterior (conservando el job registrado en SQLite/background) y carga el nuevo repositorio seleccionado.
   - Al volver al repositorio anterior, la UI consulta `index_status` / `get_index_job` para reflejar el estado real más reciente (activo, completado o fallido).
3. **Repositorios removidos de la app o movidos en disco**:
   - Se persiste únicamente la lista local de repositorios recientes (ruta absoluta, nombre de carpeta, último acceso; sin credenciales ni datos internos de `.git`).
   - Al intentar abrir una entrada reciente cuyo directorio ya no existe o dejó de ser un repo válido, se muestra error localizado (`RepoNotFound` / `InvalidPath`) con opción de **"Remover de recientes"**.
   - La acción explícita **"Remover de gitTracer"** sobre un repositorio registrado exige confirmación visible y ejecuta `remove_repo_index` para limpiar su índice SQLite/vectorial local (Constitución VI), sin tocar jamás el directorio `.git` ni el working tree del usuario.
4. **Archivo con historial muy largo o commit con diff extenso**:
   - `EvolutionTimeline` emplea virtualización de lista / paginación progresiva para manejar historiales largos sin degradar el frame rate ni congelar el scroll.
   - `DiffPane` aplica un umbral configurable (default: **500 líneas** o **100 KB**) sobre el cual muestra una vista truncada con aviso explícito localizado y botón **"Mostrar diff completo"**.
5. **Navegación con renames**:
   - `follow_renames: true` es el comportamiento por defecto en `EvolutionTimeline`.
   - En cada entrada con rename se renderiza un badge explícito `old_path → new_path` tanto en `EvolutionTimeline` como en la cabecera de archivo de `DiffPane`.
   - Si un archivo fue renombrado múltiples veces (ej. `a.rs → b.rs → c.rs`), la UI refleja la cadena del linaje tal como la entrega `gittracer-core` sin reconstruir renames en el frontend.
6. **Repositorio vacío o archivo/módulo sin commits indexados**:
   - Mostrar estados vacíos claros y localizados en español (diferenciando "sin commits indexados" de "error de lectura").
7. **Múltiples clics rápidos en timeline**:
   - Cancelar o descartar respuestas IPC obsoletas (mediante identificador de solicitud / token de secuencia) para evitar que un commit anterior sobrescriba en `DiffPane` al commit más reciente seleccionado.
8. **Atajos de teclado cuando el usuario escribe en un input**:
   - Los atajos de una sola tecla (`?`, `j`, `k`) se ignoran automáticamente cuando el foco está en `<input>`, `<textarea>` o `<select>`. `Esc` sí permite cerrar popovers o quitar foco.

---

## Errores Esperados y Manejo de Fallos

- **Contrato IPC sin `panic`**: Todo comando Tauri en `crates/gittracer-tauri` devuelve `Result<T, ErrorEnvelope>` (serializado JSON con `api_version`, `error.code`, `error.message` y `error.details` opcional) capturando todo error de `gittracer-core` sin usar `unwrap()`, `expect()` ni `panic!()`.
- **Localización por `error.code` en frontend**: `apps/desktop` mapea cada `error.code` al diccionario i18n en español:
  - `RepoNotFound`: aviso claro indicando que la ruta no contiene un repositorio Git válido + acción para elegir otra carpeta o quitar de recientes.
  - `BareRepositoryUnsupported`: aviso de que los repositorios `bare` sin working tree no están soportados.
  - `InvalidPath` / `PermissionDenied`: mensaje claro indicando problema de ruta o permisos.
  - `NotIndexed`: transición a vista vacía con botón **"Indexar repositorio"**.
  - `StaleIndexRequiresFull`: mensaje claro dentro del banner no modal ofreciendo **"Reindexación completa"**.
  - `IndexJobInProgress`: notificación informativa no destructiva enlazando a `IndexProgress` activo.
  - `IndexCorrupted` / `UnsupportedSchemaVersion`: alerta clara con instrucción de reconstruir índice (`--full`) o actualizar la aplicación.
  - `PathNotFound` / `CommitNotFound` / `ModuleNotFound`: estado vacío contextual sin romper la sesión actual.
  - `GitError`: mensaje localizado de error interno de Git mostrando el código técnico (`git_code`/`klass`) solo como referencia discreta, **sin stacktraces ni secretos**.
  - `IoError` / códigos desconocidos: fallback seguro localizado usando `error.message` saneado cuando corresponda.
- **Sin bloques `catch` vacíos**: Ninguna llamada IPC en frontend puede silenciar errores; toda falla se presenta mediante banner, toast o estado de error contextual accesible.
- **Recuperación sin pérdida de sesión**: Un error al cargar un commit, diff o módulo individual no cierra el repositorio abierto ni borra la lista de recientes.

---

## Reglas de Negocio e Invariantes

1. **Arquitectura unidireccional estricta (Constitución II)**:
   - `crates/gittracer-tauri` es **exclusivamente transporte IPC** (comandos serializables JSON hacia `gittracer-core` + gestión de ciclo de vida/subscripción de eventos de progreso).
   - **PROHIBIDO** ejecutar `git` por shell-out, abrir `.git`, acceder a SQLite, calcular renames, parsear `git log` o reimplementar lógica de módulos/RAG dentro de `crates/gittracer-tauri` o `apps/desktop`.
2. **Paridad semántica con Core/CLI (Constitución V)**:
   - La evolución de archivo (`file_history`), resumen de commit (`commit_summary`), lista y evolución de módulos (`list_modules`, `module_evolution`), ownership (`ownership_stats`) e indexación (`index_status`, `reindex`, `get_index_job`, `remove_repo_index`) consumen las mismas funciones públicas de `gittracer-core` que usa `gittracer-cli`.
   - Toda ruta mostrada o enviada se mantiene normalizada respecto a la raíz del repositorio; toda fecha proveniente del Core se trata como UTC explícito.
3. **No bloqueo durante indexación**:
   - Ninguna operación de indexación o reindexación puede congelar el hilo principal de la UI ni impedir cambiar de repositorio, navegar por la interfaz o consultar datos ya indexados.
4. **Localización en español sin hardcoding**:
   - Todas las etiquetas, botones, tooltips, placeholders, estados vacíos, banners, atajos de ayuda y mensajes de error viven en el sistema de localización en español (`apps/desktop/src/lib/i18n/`).
   - El código fuente, identificadores, comandos IPC, tipos y comentarios técnicos permanecen en **inglés**.
5. **Tema oscuro y accesibilidad WCAG AA**:
   - Tema oscuro activado por defecto con alto contraste en diffs (adiciones, eliminaciones, contexto y encabezados de rename).
   - Todo botón, badge, chip o elemento con fondo sólido declara clases de color de texto explícitas y garantiza contraste ≥ **4.5:1** (WCAG AA) en estados default, hover y active.
6. **Cero mutaciones de repositorio en `SPEC-008`**:
   - Esta spec es estrictamente de lectura e inspección (más indexación local y limpieza explícita de índice en `remove_repo_index`). No ejecuta commits, `restore`, `partial_revert` ni escrituras sobre `.git` o working tree.
7. **Defaults obligatorios de inspección**:
   - `follow_renames: true` por defecto en `EvolutionTimeline`.
   - Modo `unified` por defecto en `DiffPane`, con toggle persistido a `side-by-side`.
   - `IndexProgress` y banner `stale` son siempre **no modales**.
8. **Separación de responsabilidades (anti-componente monolítico)**:
   - La lógica de estado, llamadas IPC, polling/eventos de indexación y manejo de atajos de teclado se aísla en stores/módulos de servicio tipados en TypeScript (`strict`), manteniendo los componentes Svelte 5 enfocados en presentación y eventos de usuario.
9. **Empaquetado NSIS (Guardrails §11)**:
   - Al ser `SPEC-008` el inicio de la Etapa 5 (creación de `crates/gittracer-tauri` y `apps/desktop`), la generación y verificación del instalador **NSIS** para Windows (`target/release/bundle/nsis/*.exe`) pasa a ser criterio obligatorio de cierre de la implementación (sin commitear binarios generados en Git).

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: El workspace Cargo DEBE incorporar `crates/gittracer-tauri` como shell Tauri 2 puro de transporte IPC hacia `gittracer-core`, sin lógica Git directa ni acceso a SQLite.
- **FR-002**: Todos los comandos IPC de `crates/gittracer-tauri` DEBEN devolver payloads JSON tipados (`Result<T, ErrorEnvelope>`) sin `panic!()`, `unwrap()` ni `expect()` en código de producción.
- **FR-003**: `crates/gittracer-tauri` DEBE exponer como mínimo los comandos IPC equivalentes a las operaciones de Core requeridas por esta spec: `open_repo`, `repo_status`, `index_status`, `start_reindex`, `get_index_job`, `remove_repo_index`, `file_history`, `commit_summary`, `list_modules`, `module_evolution`, `ownership_stats`, y obtención estructurada de diffs de commit (`commit_diff` si el Core necesita exponer hunks por archivo sin romper `CORE_API_VERSION`).
- **FR-004**: `apps/desktop` DEBE implementarse en **Svelte 5 + Tailwind CSS + TypeScript (`strict`)** con sistema de localización en español centralizado (`i18n`) sin textos de interfaz hardcodeados.
- **FR-005**: La interfaz DEBE iniciar en tema oscuro por defecto, con alto contraste en diffs y clases de color explícitas en botones, badges y chips cumpliendo WCAG AA (contraste ≥ 4.5:1).
- **FR-006**: La pantalla `Repo open` DEBE permitir seleccionar una carpeta local o elegir un repositorio de la lista local de recientes (persistida sin credenciales ni datos de `.git`), mostrar estado de índice (`NotIndexed`, `Indexed`, `Indexing`, `Stale`), y ofrecer acción confirmada **"Remover de gitTracer"** que llama a `remove_repo_index`.
- **FR-007**: Al abrir un repositorio `NotIndexed`, la UI NO DEBE auto-indexar; DEBE mostrar estado vacío con botón explícito **"Indexar repositorio"**.
- **FR-008**: El componente `IndexProgress` DEBE ejecutarse y reportarse en segundo plano de forma no bloqueante, actualizando estado/progreso sin impedir navegar ni cambiar de repositorio.
- **FR-009**: Cuando el índice del repositorio esté `stale`, la UI DEBE mostrar un banner **no modal** con el motivo localizado y acción **"Reindexar"** (incremental o `--full` según `StaleReason`).
- **FR-010**: Al cambiar de repositorio en caliente con un job de indexación en curso, la UI DEBE cancelar su suscripción visual al job anterior (sin bloquear el cambio) y mantener el job persistido en SQLite/background.
- **FR-011**: El componente `EvolutionTimeline` DEBE soportar dos modos de navegación de igual rango: **por archivo** (`file_history` con `follow_renames: true` por defecto y toggle manual) y **por módulo** (`list_modules`, `module_evolution`, `ownership_stats`).
- **FR-012**: `EvolutionTimeline` DEBE mostrar badges explícitos `old_path → new_path` en commits de rename y utilizar virtualización o paginación progresiva para historiales largos.
- **FR-013**: El componente `DiffPane` DEBE mostrar los cambios del commit seleccionado en modo `unified` por defecto, permitir alternar a `side-by-side` (persistiendo la preferencia en UI), resaltar explícitamente renames (`old_path → new_path`) y truncar diffs que superen el umbral configurado (default: 500 líneas o 100 KB) con aviso y botón **"Mostrar diff completo"**.
- **FR-014**: La app DEBE implementar atajos de teclado principales (`?` para abrir ayuda localizada, `Esc` para cerrar overlays/modales, `j`/`k` y `↑`/`↓` para navegar `EvolutionTimeline`, `Tab`/`Shift+Tab` para cambiar foco entre paneles), desactivando atajos de una tecla mientras el foco esté en controles de entrada de texto.
- **FR-015**: Toda respuesta de error IPC (`ErrorEnvelope`) DEBE traducirse en el frontend por `error.code` usando el diccionario i18n en español, sin exponer stacktraces ni secretos y sin bloques `catch` vacíos.
- **FR-016**: El empaquetado de producción de `apps/desktop` + `crates/gittracer-tauri` DEBE generar y verificar el instalador **NSIS** (`.exe`) en `target/release/bundle/nsis/` sin rastrear binarios en Git (según `guardrails.md` §11).

### Key Entities *(include if feature involves data)*

- **RecentRepositoryEntry**: Entrada de la lista local persistida de repositorios recientes (`repo_id?`, `root_path`, `display_name`, `last_opened_utc`). No contiene credenciales ni copias de `.git`.
- **ActiveRepoSession**: Estado global mínimo en UI para el repositorio abierto (`repo_handle`, `repo_status`, `index_status`, `active_job`, `selection_mode: file | module`, `selected_path`, `selected_module`, `selected_commit_hash`, `follow_renames`, `diff_view_mode: unified | side_by_side`).
- **IndexJobProgressView**: Representación tipada en UI del estado de un `index_jobs` en background (`job_id`, `repo_id`, `mode`, `status`, `processed_commits`, `total_commits?`, `error?`).
- **TimelineEntryView**: Entrada renderizada en `EvolutionTimeline` derivada de `FileHistoryEntry` o `ModuleCommitEntry` (`commit_hash`, `short_hash`, `author`, `timestamp_utc`, `subject`, `change_type`, `rename_from?`, `rename_to?`).
- **CommitDiffView**: Estructura JSON tipada devuelta por el Core/IPC para `DiffPane` (`commit_hash`, `files`: lista de archivos con `old_path`, `new_path`, `change_type`, hunks/líneas, métricas `additions`/`deletions`, bandera `is_truncated`).
- **UiErrorState**: Estado de error localizado en español derivado de `ErrorEnvelope` (`code`, `localized_message`, `technical_hint?`, `recoverable_action?`).

---

## Fuera de Alcance *(Explícito)*

Quedan expresamente **fuera** de `SPEC-008`:

1. **`ChatPanel` y modal de confirmación de mutaciones** (`ConfirmApplyDialog`, flujo `preview_*` → `apply_*` de restore y partial revert): corresponden a **`SPEC-009`**.
2. **Gestión completa de branches, remotes, stash, rebase, merge, cherry-pick o staging estilo cliente Git genérico**: viola la identidad causal de gitTracer (`guardrails.md` §1 y §6).
3. **Orquestación de LLM, prompts o servidor MCP**: corresponden a Etapa 6 (`SPEC-010`, `SPEC-011`) y Etapa 7 (`SPEC-012`).
4. **Grabación de voz, adjuntos multimedia (`media_attachments`), diagnóstico profundo de CI o Modo Operador**: capacidades post-MVP desactivadas por defecto (Constitución I).
5. **Migración a Electron o acceso directo a `.git`/SQLite desde frontend**: prohibido por Constitución II y VII.
6. **Clustering visual gráfico / grafos interactivos de módulos**: corresponde a `SPEC-013` (post-MVP).

---

## Contratos de Datos y Seguridad

- **Versión de contrato**: `crates/gittracer-tauri` expone `CORE_API_VERSION` de `gittracer-core` en el estado inicial/handshake hacia `apps/desktop`.
- **Seguridad `preview`/`apply`**: No existen operaciones `apply_*` ni mutaciones de working tree en `SPEC-008`.
- **Privacidad**: El índice SQLite/vectorial permanece local bajo el directorio de datos de la app; `apps/desktop` no realiza llamadas de red externas ni almacena API keys.
- **Datos e índice**: No se requieren nuevas tablas en SQLite para esta spec; la lista de repositorios recientes se almacena localmente en el almacenamiento de preferencias de la app desktop. Cualquier extensión aditiva en `gittracer-core` para devolver hunks de diff de un commit (`commit_diff`) será estrictamente de solo lectura y compatible con `CORE_API_VERSION`.

---

## Tests de Aceptación y Guardarrailes Aplicados

### Estrategia de pruebas prevista

1. **Rust / IPC (`crates/gittracer-tauri`)**:
   - Tests de serialización JSON de comandos IPC y `ErrorEnvelope` (`RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `GitError`) verificando ausencia de `panic`.
   - Tests de contrato de `commit_diff` (si se añade en `gittracer-core`) contra fixtures reales `simple-linear`, `with-renames` y `multi-module` (sin mockear `git2`).
2. **Frontend (`apps/desktop`)**:
   - Tests unitarios de: mapeo `error.code` → i18n español (sin fallos ni claves faltantes), formato de badges de rename, lógica de truncamiento de `DiffPane` (umbral líneas/bytes), store de `ActiveRepoSession` (incluyendo cambio de repo en caliente con job activo y descarte de respuestas obsoletas), y manejador de atajos de teclado (respetando foco en inputs).
   - Verificación de cobertura de localización (todas las claves usadas existen en el diccionario `es`).
3. **Verificación de build y empaquetado**:
   - `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`.
   - `pnpm`/`npm` typecheck (`svelte-check`), tests frontend y build de producción (`vite build`).
   - Build Tauri con bundle **NSIS** (`target/release/bundle/nsis/*.exe`) y verificación del artefacto (nombre, ruta, versión, tamaño) según `guardrails.md` §11.
   - *Smoke test* de arranque de la aplicación desktop abriendo un repo fixture, mostrando progreso de índice y recorriendo timeline + diffs vía teclado.

### Guardarrailes aplicados (Constitution Check)

- [x] **I. Identidad Causal**: Refuerza comprensión visual del pasado (linaje de archivos con renames) y presente (evolución y ownership de módulos), excluyendo features de cliente Git genérico.
- [x] **II. Arquitectura Unidireccional y Local-First**: `crates/gittracer-tauri` es puro transporte IPC hacia `gittracer-core`; cero lógica Git o SQLite en Tauri/frontend; cero Electron.
- [x] **III. Knowledge Layer Causal**: Consume `file_history(follow_renames: true)` y `module_evolution`/`ownership_stats` del Core sin inventar historia ni ocultar estado `stale`.
- [x] **IV. Mutaciones Seguras**: `SPEC-008` es solo lectura e inspección (cero mutaciones en 1 clic).
- [x] **V. Interfaces Consistentes y UX de Alta Densidad**: Paridad con CLI/Core, `ErrorEnvelope` sin `panic`, español sin hardcoding, tema oscuro WCAG AA ≥ 4.5:1, atajos `?`/`Esc`/timeline, banner `stale` no modal e indexación no bloqueante.
- [x] **VI. Privacidad y Secretos**: Sin red externa ni secretos en código; `remove_repo_index` limpia índice local al remover repo.
- [x] **VII. Testing Determinista**: Pruebas sobre fixtures reales (`simple-linear`, `with-renames`, `multi-module`) y smoke test desktop + instalador NSIS.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Un usuario puede abrir un repositorio fixture (`with-renames` o `multi-module`), iniciar su indexación y comenzar a inspeccionar la interfaz sin experimentar ningún bloqueo del hilo UI durante el 100% del progreso.
- **SC-002**: El 100% de las cadenas visibles de la interfaz provienen del sistema de localización en español (0 textos UI hardcodeados fuera de `i18n`).
- **SC-003**: El 100% de los botones, badges de estado/rename y chips con fondo sólido cumplen contraste WCAG AA (≥ 4.5:1) con clases de color explícitas en tema oscuro.
- **SC-004**: El usuario puede navegar entre entradas de `EvolutionTimeline`, alternar `DiffPane` (`unified` ↔ `side-by-side`), abrir ayuda (`?`) y cerrar overlays (`Esc`) usando únicamente el teclado en menos de 200 ms de latencia percibida.
- **SC-005**: Sobre el fixture `with-renames`, el 100% de los commits del linaje de un archivo renombrado aparecen en `EvolutionTimeline` con su transición `old_path → new_path` visible tanto en timeline como en `DiffPane`.
- **SC-006**: El 100% de los errores IPC simulados (`RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `StaleIndexRequiresFull`, `GitError`) se serializan como `ErrorEnvelope` sin `panic` y muestran mensajes accionables en español.
- **SC-007**: El empaquetado de producción en Windows genera exitosamente el instalador NSIS en `target/release/bundle/nsis/` y supera el smoke test de arranque.

---

## Assumptions

- El gestor de paquetes frontend en `apps/desktop` será `npm` (o `pnpm` si está disponible en el entorno), a confirmar en `/speckit-plan` según el tooling instalado en Windows.
- Los detalles de `commit_diff` (si `gittracer-core` necesita añadir una función aditiva de solo lectura que devuelva hunks estructurados por archivo para `DiffPane`) se diseñarán en `/speckit-plan` respetando `CORE_API_VERSION` semver y la prohibición de shell-out a `git`.
- El umbral de truncamiento de `DiffPane` (500 líneas o 100 KB) se define como constante de configuración en frontend, fácilmente ajustable sin cambiar el contrato IPC.
- No se incluye autenticación ni sincronización remota de recientes: la lista de repositorios recientes es estrictamente local del usuario.
