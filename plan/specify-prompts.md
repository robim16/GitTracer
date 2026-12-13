# Catálogo de Prompts para `/speckit-specify` — gitTracer

Este archivo contiene un prompt listo para invocar `/speckit-specify` por cada especificación definida en [development-plan.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/development-plan.md), respetando [constitution.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/.specify/memory/constitution.md) y [stages.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/stages.md).

---

## Flujo recomendado para cada spec

1. **Verificar compuerta previa**: Confirmar que el spec/fase anterior cumple su criterio **Done** con tests y build verdes.
2. **Invocar `/speckit-specify`**: Copiar el bloque de texto del spec correspondiente y enviarlo precedido por `/speckit-specify `.
3. **Responder la indagación previa obligatoria**: Antes de cerrar `spec.md`, responder las preguntas del agente sobre **casos borde**, **errores esperados** y **reglas de negocio e invariantes**.
4. **Validar contra guardarrailes** *(opcional)*: Auditar el `spec.md` resultante usando Prompt E de `.agents/skills/gittracer/references/prompts-for-specs.md` o ejecutar `/speckit-clarify`.
5. **Planificar e implementar**: Continuar con `/speckit-plan` → `/speckit-tasks` → `/speckit-implement`.

---

## MVP — Fase 0: Cimientos (Etapa 0)

### SPEC-001 — `001-monorepo-core-cli-foundation`
- **Etapa**: Etapa 0 — Cimientos (Semanas 1–2)
- **Precondición**: Ninguna (primer spec del proyecto).
- **Skills de referencia**: `gittracer`, `gittracer-architecture`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`, `.agents/rules/guardrails.md`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-architecture, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-001 (Etapa 0 — Cimientos): cimientos del monorepo Rust (gittracer-core y gittracer-cli), contratos fundacionales del Core (versionado semver CORE_API_VERSION, errores tipados sin panic en límites IPC, rutas normalizadas relativas al repositorio, marcas temporales UTC, feature flags internas apagadas por defecto para capacidades post-MVP), apertura y detección de repositorios Git locales (open_repo vía libgit2 sin shell-out), aislamiento local-first de datos por repositorio bajo el directorio de datos de la aplicación, comandos CLI iniciales `gittracer open [path]` y `gittracer status` (con flags `--repo`, `--json`, `--verbose`, soporte `NO_COLOR`, separación stdout/stderr y códigos de salida 0/1/2/10), más el fixture determinista `simple-linear` y validación de CI local.

Enfócate en QUÉ necesitan los usuarios/consumidores, flujos de usuario, contratos observables, criterios de aceptación medibles con el fixture `simple-linear` y una sección explícita de "Fuera de alcance" (excluyendo indexación de commits en SQLite, vectores/RAG, UI desktop, MCP y mutaciones del working tree).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (repositorios bare, subdirectorios anidados, worktrees, falta de permisos, rutas con symlink o inexistentes), errores esperados (`RepoNotFound`, uso inválido) y reglas de negocio e invariantes (resolución del directorio de datos local, comportamiento determinista de salida humana vs `--json`), e inclúyelos en secciones dedicadas dentro del spec.
```

---

## MVP — Fase 1: Indexación y Linaje (Etapa 1)

### SPEC-002 — `002-sqlite-history-indexer`
- **Etapa**: Etapa 1 — Indexación básica (Semanas 2–4)
- **Precondición**: `SPEC-001` Done.
- **Skills de referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-database, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-002 (Etapa 1 — Indexación básica, parte 1): persistencia local-first en SQLite por repositorio (nunca dentro de `.git`), esquema inicial (`repositories`, `commits`, `files`, `commit_files`, `index_jobs`), migraciones versionadas forward-only con prueba de actualización desde versión previa, recorrido de historial mediante `git2` (prohibido shell-out a `git` en el hot path), indexación completa e incremental desde `last_indexed_commit` con upserts idempotentes por `(commit_hash, path)`, seguimiento de progreso no bloqueante mediante `index_jobs` e `index_status`, detección de estado `stale` ante cambios externos no rastreados (fetch/reset/gc), limpieza del índice local al remover un repositorio de gitTracer, comando CLI `gittracer index [--full]` y fixture determinista `merge-commit`.

Enfócate en comportamientos observables, flujos de usuario, garantías de integridad e idempotencia, criterios medibles sobre `simple-linear` y `merge-commit`, y una sección explícita de "Fuera de alcance" (excluyendo seguimiento de renames/`file_path_history`, embeddings/vectores, consultas RAG, módulos y mutaciones).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (repositorios vacíos sin commits, commits merge con múltiples padres, historial reescrito/amend/rebase que vuelve `stale` al índice, cancelación o fallo a mitad de indexación, limpieza al desvincular repo), errores esperados (`NotIndexed`, corrupción o versión futura de esquema, errores de `git2`) y reglas de negocio e invariantes (idempotencia, ejecución en background sin bloqueo, no ejecutar VACUUM/ANALYZE en apertura).
```

### SPEC-003 — `003-file-lineage-rename-tracking`
- **Etapa**: Etapa 1 — Indexación básica (Semanas 2–4)
- **Precondición**: `SPEC-002` Done.
- **Skills de referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-database, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-003 (Etapa 1 — Indexación básica, parte 2): detección de renames y movimientos durante la indexación con `git2`, mantenimiento de `file_id` estable y registro de intervalos en `file_path_history` para preservar el linaje completo de cada archivo, operaciones de consulta del Core `file_history(path, follow_renames)` y `commit_summary(hash)`, comando CLI `gittracer history <path>` (salida humana cronológica destacando renames + `--json`), y fixture determinista `with-renames`.

Enfócate en cómo el usuario inspecciona la evolución real de un archivo a través de múltiples renames o rutas históricas, criterios de aceptación verificables sobre `with-renames` y una sección explícita de "Fuera de alcance" (excluyendo embeddings/RAG, clustering, evolución por módulos y operaciones restore/revert).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (cadenas de múltiples renames A→B→C, archivo eliminado y luego recreado en la misma ruta, copia vs rename, consulta sobre una ruta antigua que ya fue renombrada o eliminada, threshold de similitud), errores esperados (`PathNotFound`, `NotIndexed`, índice `stale`) y reglas de negocio e invariantes (identidad de `file_id`, comportamiento cuando `follow_renames` es `false` vs `true`, orden temporal de eventos).
```

---

## MVP — Fase 2: Knowledge Layer y RAG Híbrido (Etapa 2)

### SPEC-004 — `004-vector-store-embeddings-pipeline`
- **Etapa**: Etapa 2 — Knowledge queries + RAG v1 (Semanas 4–6)
- **Precondición**: `SPEC-003` Done.
- **Skills de referencia**: `gittracer`, `gittracer-architecture`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-architecture, gittracer-knowledge-layer, gittracer-database y gittracer-tests antes de comenzar.

Genera el spec para SPEC-004 (Etapa 2 — Knowledge queries + RAG v1, parte 1): cierre de las decisiones arquitectónicas abiertas de store vectorial principal (`sqlite-vec` vs `LanceDB`) y estrategia de modelo de embeddings por defecto + caché local; definición del contrato `VectorStore`, tabla/almacenamiento `embeddings` por repositorio, extracción acotada de `diff_summary` truncado (evitando indexar diffs completos masivos en monorepos y regresiones `O(n^2)`), abstracción de proveedor de embeddings desacoplada de vendors (permitiendo mock determinista offline en tests sin red y enviando únicamente fragmentos mínimos por privacidad), e integración al pipeline de indexación full e incremental.

Enfócate en requisitos de almacenamiento, privacidad, rendimiento, reindexación incremental de vectores, cierre de decisiones abiertas y una sección explícita de "Fuera de alcance" (excluyendo motor de consultas en lenguaje natural `explain_query`, prompts de LLM, UI y MCP).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (archivos binarios o diffs gigantes truncados, cambio de proveedor/modelo o dimensiones de embedding que invalida vectores previos, fallos de red/cuota o ausencia de API key en entorno offline, reindex parcial interrumpido), errores esperados (proveedor no configurado, mismatch de dimensiones, fallos de vector store) y reglas de negocio e invariantes (privacidad de fragmentos enviados, determinismo en tests offline, política de caché e invalidación).
```

### SPEC-005 — `005-hybrid-rag-causal-explain`
- **Etapa**: Etapa 2 — Knowledge queries + RAG v1 (Semanas 4–6)
- **Precondición**: `SPEC-004` Done.
- **Skills de referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-005 (Etapa 2 — Knowledge queries + RAG v1, parte 2): motor de recuperación híbrida y multi-granular del Knowledge Layer combinando similitud vectorial con filtros estructurales (`path`, `author`, rango temporal UTC), linaje (`file_id` incluyendo renames) y señal temporal; operación Core `explain_query(natural_language, filters?) -> RetrievalResult` (con `Evidence`, scores parciales por señal y `confidence: low|medium|high`) y `related_commits`; política estricta anti-alucinación ("no encontrado" / "índice incompleto" o `low` sin inventar commits ni rutas); y comando CLI `gittracer explain <query>` con filtros por ruta, autor y fechas.

Enfócate en la experiencia de consulta causal basada en evidencia verificable, criterios medibles de precisión y aislamiento por filtro de ruta, y una sección explícita de "Fuera de alcance" (excluyendo generación narrativa con LLM externo acoplado al Core, UI de chat, evolución de módulos y mutaciones restore).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (índice vacío o `stale` al consultar, filtros contradictorios o sin coincidencias, queries sobre archivos renombrados donde el filtro usa la ruta nueva o vieja, empates de score entre evidencia vectorial y estructural), errores esperados (`NotIndexed`, rango de fechas inválido, `PathNotFound`) y reglas de negocio e invariantes (umbrales de `confidence`, ponderación híbrida, prohibición absoluta de fabricar evidencia).
```

---

## MVP — Fase 3: Regresión Selectiva y Partial Revert (Etapa 3)

### SPEC-006 — `006-selective-restore-partial-revert`
- **Etapa**: Etapa 3 — Regresión selectiva y partial revert (Semanas 6–8)
- **Precondición**: `SPEC-003` y `SPEC-005` Done.
- **Skills de referencia**: `gittracer`, `gittracer-api-core`, `gittracer-knowledge-layer`, `gittracer-cli`, `gittracer-tests`, `.agents/rules/guardrails.md`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-api-core, gittracer-knowledge-layer, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-006 (Etapa 3 — Regresión selectiva y partial revert): resolución temporal/causal de `path @ date | commit` siguiendo renames (`file_id`), contrato obligatorio separado en dos fases `preview` → `apply` para `preview_restore_file` / `apply_restore` y `preview_partial_revert` / `apply_partial_revert`. Las operaciones `preview_*` no deben modificar el working tree y deben retornar un `DiffPreview` con `preview_id` con expiración, estadísticas, diffs por archivo y advertencias (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`). Las operaciones `apply_*` deben exigir un `preview_id` válido y vigente, revalidar el estado real del repositorio con `git2`, operar de forma no destructiva por defecto (creando commit nuevo o rama nueva, nunca `reset --hard` ni reescribir historia publicada), incluir atribución "asistido por gitTracer" y motivo en el mensaje de commit, y restringirse estrictamente a los paths solicitados. Incluye los comandos CLI `gittracer restore <path> --to <date|commit> [--preview] [--apply]` y `gittracer revert-partial <commit> --paths <p1,p2> [--preview] [--apply]` (`--preview` como default, exit code `3`) y el fixture determinista `dirty-worktree`.

Enfócate en seguridad, invariantes de no destrucción, contratos y tests de aceptación sobre `with-renames` y `dirty-worktree`, y una sección explícita de "Fuera de alcance" (excluyendo UI visual de confirmación, herramientas MCP y auto-stash silencioso).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (archivo que no existía en la fecha solicitada o fecha ambigua entre dos commits, archivo renombrado entre el commit objetivo y `HEAD`, working tree sucio en el mismo path vs en otros paths no relacionados, conflictos al aplicar partial revert, expiración o cambio del repo entre `preview` y `apply`), errores esperados (`AmbiguousDate`, `DirtyWorktree`, `PreviewExpired`, `ApplyRejected`, `PathNotFound`) y reglas de negocio e invariantes (TTL de `preview_id`, formato del mensaje de commit generado, comportamiento ante `--yes` vs `--apply`).
```

---

## MVP — Fase 4: Módulos y Ownership (Etapa 4)

### SPEC-007 — `007-module-evolution-ownership`
- **Etapa**: Etapa 4 — Módulos + ownership básico (Semanas 8–9)
- **Precondición**: `SPEC-006` Done.
- **Skills de referencia**: `gittracer`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-database, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-007 (Etapa 4 — Módulos + ownership básico): cierre de la decisión arquitectónica abierta sobre granularidad exacta de `Module` (heurística configurable por prefijos de carpetas y reglas explícitas); persistencia en tablas `modules`, `commit_modules` y estructura base `clusters` / `cluster_members`; operaciones Core `list_modules()`, `module_evolution(module, from?, to?)`, `ownership_stats(module | path)` y agrupación básica de commits relacionados por módulo/ventana temporal/paths solapados; comando CLI `gittracer module <name>` (evolución, autores y métricas); y fixture determinista `multi-module`.

Enfócate en el eje de navegación por módulo, cálculo objetivo de ownership basado en historial real y criterios medibles sobre `multi-module`, con una sección explícita de "Fuera de alcance" (excluyendo visualización gráfica de clusters Post-MVP, UI desktop y reglas de permisos en Modo Operador).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (archivos en raíz sin subdirectorio de módulo, commits que tocan múltiples módulos simultáneamente, módulos vacíos o renombrados entre directorios, autores con múltiples emails/identidades en Git, rango temporal sin actividad), errores esperados (`NotIndexed`, módulo inexistente, rango inválido) y reglas de negocio e invariantes (regla de mapeo path → módulo, fórmula de ownership y ventana temporal, consistencia tras reindex incremental).
```

---

## MVP — Fase 5: UI Desktop Mínima (Etapa 5)

### SPEC-008 — `008-desktop-shell-evolution-timeline`
- **Etapa**: Etapa 5 — UI mínima Tauri + Svelte 5 (Semanas 9–12)
- **Precondición**: `SPEC-007` Done.
- **Skills de referencia**: `gittracer`, `gittracer-frontend`, `gittracer-architecture`, `gittracer-api-core`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-frontend, gittracer-architecture, gittracer-api-core y gittracer-tests antes de comenzar.

Genera el spec para SPEC-008 (Etapa 5 — UI mínima Tauri + Svelte 5, parte 1): shell desktop en `crates/gittracer-tauri` (puro transporte IPC hacia `gittracer-core`, sin lógica Git ni acceso directo a SQLite) y aplicación `apps/desktop` en Svelte 5 + Tailwind CSS inspirada en la densidad y velocidad de Sublime Merge (sin clonar flujos propietarios). Debe incluir: sistema de localización en español sin textos hardcodeados, tema oscuro por defecto con alto contraste en diffs y cumplimiento WCAG AA (contraste mínimo 4.5:1 con clases de color explícitas en botones/badges/chips), pantalla `Repo open` con estado y progreso de indexación no bloqueante (`IndexProgress`) más banner no modal cuando el índice esté `stale`, navegación por evolución de archivo (siguiendo renames) y por módulo (`EvolutionTimeline`), visor `DiffPane` (side-by-side / unified resaltando renames) y atajos de teclado principales (`?` ayuda, `Esc`, navegación por timeline).

Enfócate en flujos visuales de lectura e inspección de alta densidad, ergonomía de teclado, accesibilidad y una sección explícita de "Fuera de alcance" (excluyendo panel de chat y modal de restore/apply de `SPEC-009`, gestión completa de branches/stash/remotes estilo cliente Git genérico, y grabación/adjuntos multimedia).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (apertura de repo sin indexar vs parcialmente indexado vs `stale`, archivo con historial largo o diff extenso, cambio de repo en caliente con job de indexación en curso, repositorios removidos de la app, navegación cuando hay renames), errores esperados (errores IPC serializados sin `panic`, mensajes localizados claros ante `RepoNotFound` o `GitError`) y reglas de negocio e invariantes (paridad semántica con CLI/Core, prohibición de bloquear la UI durante indexación, contraste WCAG AA).
```

### SPEC-009 — `009-desktop-chat-safe-restore-ui`
- **Etapa**: Etapa 5 — UI mínima Tauri + Svelte 5 (Semanas 9–12)
- **Precondición**: `SPEC-008` Done.
- **Skills de referencia**: `gittracer`, `gittracer-frontend`, `gittracer-api-core`, `gittracer-tests`, `.agents/rules/guardrails.md`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-frontend, gittracer-api-core y gittracer-tests antes de comenzar.

Genera el spec para SPEC-009 (Etapa 5 — UI mínima Tauri + Svelte 5, parte 2): incorporación de `ChatPanel` al mismo nivel jerárquico que la navegación visual (consumiendo `explain_query` del Core con chips de evidencia clicables que saltan directamente al commit en `EvolutionTimeline` y `DiffPane`, comunicando honestamente cuando la confianza es baja o el índice no tiene evidencia) y flujo visual completo de mutación segura para restore de archivo y partial revert mediante `preview_*` → modal `ConfirmApplyDialog` (mostrando `DiffPreview.stats`, diff detallado, warnings como `DirtyWorktree`/`RenameDetected`/`RelatedTestsLikely`, opción de rama/mensaje) → `apply_*`, garantizando que ninguna mutación ocurra con un solo clic.

Enfócate en la experiencia combinada de investigación causal y acción segura confirmada en UI, estados de error/expiración y una sección explícita de "Fuera de alcance" (excluyendo generación de commits asistidos desde chat/MCP de Etapas 6–7, multimedia y Modo Operador).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (expiración del `preview_id` mientras el modal `ConfirmApplyDialog` está abierto, modificación externa del working tree antes de confirmar, cita de commit en el chat perteneciente a un módulo/archivo distinto al actualmente seleccionado, consultas sin evidencia o con índice `stale`), errores esperados (`PreviewExpired`, `DirtyWorktree`, `ApplyRejected`, fallo de conexión Core/IPC) y reglas de negocio e invariantes (confirmación obligatoria en dos pasos, cierre con `Esc` sin efectos colaterales, localización en español de alertas y botones).
```

---

## MVP — Fase 6: Agent Layer & MCP Read-Only (Etapa 6)

### SPEC-010 — `010-agent-orchestrator-commit-suggestion`
- **Etapa**: Etapa 6 — MCP read-only + suggest commit (Semanas 12–14)
- **Precondición**: `SPEC-009` Done.
- **Skills de referencia**: `gittracer`, `gittracer-agent-mcp`, `gittracer-architecture`, `gittracer-api-core`, `gittracer-cli`, `gittracer-tests`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-agent-mcp, gittracer-architecture, gittracer-api-core, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-010 (Etapa 6 — MCP read-only + suggest commit, parte 1): capa de orquestación agéntica en `agent/orchestrator/` (TypeScript con tipado estricto, consumiendo `gittracer-core` mediante contrato estable sin acceder directamente a `.git` ni SQLite), niveles de autonomía `Observador` (solo lectura) y `Asistente` (propone con preview; `Operador` deshabilitado detrás de flag), capacidades `suggest_commit_grouping` (agrupar cambios del working tree en commits lógicos informados por módulos y acoplamientos históricos) y `generate_commit_with_context` (mensaje enriquecido, resumen causal y citas reales a commits/archivos sin escribir en el repositorio), exposición en CLI `gittracer commit-suggest` (solo sugerencia), prompts de sistema estrictos anti-alucinación y manejo seguro de credenciales LLM mediante `.env` / secret store.

Enfócate en contratos tipados de la capa agéntica, calidad causal de las propuestas, privacidad (no enviar el repo completo al LLM) y una sección explícita de "Fuera de alcance" (excluyendo el servidor MCP de `SPEC-011`, aplicación automática de commits de `SPEC-012` y adjuntos multimedia).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (working tree limpio sin cambios pendientes, cambios mezclados de múltiples módulos o archivos sin rastrear, índice `stale` o repo sin indexar al sugerir commit, proveedor LLM offline o sin API key configurada, cambios parciales en un mismo archivo), errores esperados (fallo de transporte Core/Agent, timeout/rate-limit de LLM sin exponer secretos, `NotIndexed`) y reglas de negocio e invariantes (restricción de modo `Observador` vs `Asistente`, inclusión obligatoria de atribución gitTracer en mensajes sugeridos, límite de fragmentos enviados al LLM).
```

### SPEC-011 — `011-mcp-server-readonly-suggest`
- **Etapa**: Etapa 6 — MCP read-only + suggest commit (Semanas 12–14)
- **Precondición**: `SPEC-010` Done.
- **Skills de referencia**: `gittracer`, `gittracer-agent-mcp`, `gittracer-api-core`, `gittracer-tests`, `.agents/rules/guardrails.md`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-agent-mcp, gittracer-api-core y gittracer-tests antes de comenzar.

Genera el spec para SPEC-011 (Etapa 6 — MCP read-only + suggest commit, parte 2): servidor MCP local en `agent/mcp-server/` (`stdio` o socket local documentado) con versionado explícito de schemas de tools, logging local de invocaciones sin exponer secretos ni payloads sensibles, y exposición exclusiva de las 6 tools MVP sin escritura directa: `explain_file_evolution`, `get_module_ownership`, `search_causal_history`, `suggest_commit_grouping`, `generate_commit_with_context` y `preview_restore_or_partial_revert`. Incluye parámetros, salidas, errores tipados, ejemplos de uso, guía de conexión local para clientes AI-first (Cursor/Codex) y pruebas de contrato MCP.

Enfócate en interoperabilidad segura para agentes externos, validación de entradas contra el Core sin confiar ciegamente en el cliente MCP, y una sección explícita de "Fuera de alcance" (excluyendo `apply_approved_commit` de `SPEC-012`, `attach_voice_summary`, `attach_image_or_diagram` y ejecución de comandos shell Git).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (cliente MCP apunta a un repositorio no abierto o no indexado, parámetros con rutas relativas inválidas o escape `..`, cambio de versión breaking en schema MCP, múltiples sesiones concurrentes consultando el mismo repo), errores esperados (mapeo de errores Core a errores MCP estructurados sin stacktraces ni secretos) y reglas de negocio e invariantes (política de versionado MCP, formato de logs locales de auditoría, bloqueo estricto de mutaciones reales en esta etapa).
```

---

## MVP — Fase 7: Cierre del Loop MVP (Etapa 7)

### SPEC-012 — `012-approved-commit-apply-loop`
- **Etapa**: Etapa 7 — Apply aprobado vía MCP/chat (Semanas 14–16)
- **Precondición**: `SPEC-011` Done.
- **Skills de referencia**: `gittracer`, `gittracer-agent-mcp`, `gittracer-api-core`, `gittracer-frontend`, `gittracer-cli`, `gittracer-tests`, `.agents/rules/guardrails.md`.

```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-agent-mcp, gittracer-api-core, gittracer-frontend, gittracer-cli y gittracer-tests antes de comenzar.

Genera el spec para SPEC-012 (Etapa 7 — Apply aprobado vía MCP/chat): cierre del flujo unificado Observador/Asistente entre Chat, UI Desktop y MCP Server incorporando `apply_approved_commit` (para commits asistidos y agrupaciones previamente previsualizadas) con exigencia obligatoria de `approval_id` vigente generado tras un preview explícito. Antes de crear el commit, `gittracer-core` debe revalidar íntegramente el estado real del working tree y el diff mediante `git2` (prohibido confiar ciegamente en diffs enviados por agentes externos o ejecutar `git commit -am`), garantizar idempotencia ante reintentos de aplicación, atribuir el origen en el mensaje de commit y actualizar `ConfirmApplyDialog` en UI/Chat para aprobar o rechazar commits sugeridos.

Enfócate en el cierre seguro del ciclo completo del MVP, trazabilidad de aprobaciones, idempotencia en escritura y una sección explícita de "Fuera de alcance" (excluyendo Modo Operador autónomo, multimedia side-channel y diagnóstico de CI).

Antes de redactar el `spec.md` definitivo, indaga conmigo sobre casos borde (reintento de llamada con el mismo `approval_id` ya consumido, modificación del working tree o de archivos staged entre la sugerencia/preview y la aprobación, `approval_id` expirado o perteneciente a otro repo, intento de aplicar en modo `Observador`), errores esperados (`PreviewExpired`, `ApplyRejected`, `DirtyWorktree` / drift detectado por `git2`) y reglas de negocio e invariantes (consumo de un solo uso de `approval_id`, revalidación obligatoria de staging/paths, registro de auditoría local de aprobaciones).
```

---

## Post-MVP — Fases 8 a 10 *(Ejecutar únicamente tras completar y verificar Fase 7)*

> **Recordatorio**: Todas las capacidades Post-MVP deben permanecer detrás de feature flags internas desactivadas por defecto hasta que su etapa correspondiente sea abierta formalmente.

### SPEC-013 — `013-visual-commit-clustering` *(Fase 8 / Post-MVP #1)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-frontend y gittracer-tests.

Genera el spec para SPEC-013 (Post-MVP #1 — Clustering visual de commits relacionados): cálculo persistente y refinado de clusters en tablas `clusters`/`cluster_members` (paths solapados, similitud vectorial, ventana temporal y etiquetado opcional vía Agent Layer fuera del Core), más su representación visual de alta densidad integrada al timeline de evolución en `apps/desktop` detrás de su feature flag interna. Excluye multimedia, CI y Modo Operador. Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-014 — `014-semantic-blame-insights` *(Fase 8 / Post-MVP #3)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-api-core, gittracer-frontend y gittracer-tests.

Genera el spec para SPEC-014 (Post-MVP #3 — Blame semántico mejorado): anotación línea/bloque que vincula autoría actual con el linaje de renames, motivo causal recuperado del Knowledge Layer y cluster de origen, accesible desde Core API, CLI y `DiffPane`. Excluye mutaciones automáticas, multimedia y CI. Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-015 — `015-merge-impact-conflict-prediction` *(Fase 8 / Post-MVP #5)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-api-core y gittracer-tests.

Genera el spec para SPEC-015 (Post-MVP #5 — Predicción de conflictos e impacto de merge): análisis predictivo read-only previo a un merge basado en acoplamientos históricos, ownership por módulo y divergencia de branches vía `git2`, con reporte de riesgo y evidencia causal. Prohibido ejecutar merges destructivos automáticamente. Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-016 — `016-multimedia-side-channel` *(Fase 9 / Post-MVP #2)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-database, gittracer-agent-mcp, gittracer-frontend y gittracer-tests.

Genera el spec para SPEC-016 (Post-MVP #2 — Multimedia side-channel): almacenamiento local en side-channel vinculado por `commit_hash` (`media_attachments`, estrictamente prohibido incrustar binarios dentro de objetos Git) para notas de voz cortas con transcripción e imágenes/diagramas asociados a commits, habilitando tools MCP `attach_voice_summary` y `attach_image_or_diagram` detrás de feature flag interna. Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-017 — `017-ci-diagnostic-correlation` *(Fase 9 / Post-MVP #4)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-api-core y gittracer-tests.

Genera el spec para SPEC-017 (Post-MVP #4 — CI diagnóstico): ingestión read-only de logs y estados de CI locales/externos para correlacionar fallos de pipelines con commits recientes, módulos afectados y regresiones probables mediante el Knowledge Layer (sin orquestar runners ni ejecutar mutaciones). Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-018 — `018-bounded-operator-mode` *(Fase 10 / Post-MVP #6)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-agent-mcp, gittracer-api-core y gittracer-tests.

Genera el spec para SPEC-018 (Post-MVP #6 — Modo Operador acotado por políticas): activación opcional y explícita del nivel `Operador` sujeto a políticas granulares (paths permitidos, ramas dedicadas no publicadas, límites de impacto, bitácora de auditoría reversible y kill-switch inmediato), manteniendo `Asistente` como default del producto. Indaga primero casos borde, errores esperados y reglas de negocio.
```

### SPEC-019 — `019-large-monorepo-optimization` *(Fase 10 / Post-MVP #7)*
```text
Lee .specify/memory/constitution.md, .agents/rules/guardrails.md, plan/development-plan.md y los skills gittracer, gittracer-knowledge-layer, gittracer-database y gittracer-tests.

Genera el spec para SPEC-019 (Post-MVP #7 — Optimización para monorepos grandes): indexación selectiva por módulos/subárboles, throttling y presupuestos de memoria/disco en `VectorStore` y walks `git2`, plus benchmarks reproducibles sobre historiales grandes sin degradar la experiencia local-first. Indaga primero casos borde, errores esperados y reglas de negocio.
```
