# Plan Maestro de Desarrollo — gitTracer

Este documento descompone el desarrollo de **gitTracer** en fases secuenciales y especificaciones (*specs*) atómicas alineadas con [constitution.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/.specify/memory/constitution.md) y [stages.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/stages.md).

> **Principio rector**: gitTracer es la capa de conocimiento causal del repositorio (Pasado, Presente y Futuro) acompañada de mutaciones seguras informadas por ese conocimiento. No es un cliente Git genérico con chat ni un automatizador simple de commits.

---

## 1. Arquitectura Objetivo y Reglas de Dependencia

Las dependencias entre módulos fluyen en **una sola vía** hacia el motor central:

```text
UI (Tauri 2 + Svelte 5) ──┐
CLI (Rust / clap) ─────────┼──► Core API (gittracer-core: Rust + git2) ──► SQLite + VectorStore
MCP Server (local) ────────┤                                                  │
Agent Orchestrator (TS) ───┘                                                  └── EmbeddingProvider (abstracto)
```

### Estructura objetivo del monorepo

```text
GitTracer/
├── crates/
│   ├── gittracer-core/     # Dominio, git2, SQLite, VectorStore, RAG, preview/apply seguro
│   ├── gittracer-cli/      # Binario CLI de primera clase (clap)
│   └── gittracer-tauri/    # Transport IPC Tauri 2 (sin lógica de negocio)
├── apps/
│   └── desktop/            # UI Svelte 5 + Tailwind + i18n español
├── agent/
│   ├── orchestrator/       # Orquestación TypeScript strict + tool calling
│   └── mcp-server/         # Servidor MCP local (stdio/socket)
├── fixtures/
│   └── repos/              # Repositorios Git deterministas para pruebas de integración
├── plan/                   # Roadmap (stages.md), este plan y prompts /speckit-specify
├── specs/                  # Especificaciones generadas por Spec Kit (NNN-<slug>/)
├── .specify/               # Constitución y plantillas/scripts de Spec Kit
└── .agents/                # Skills y rules locales del agente (excluido en .gitignore)
```

---

## 2. Reglas de Ejecución y Compuertas (Quality Gates)

1. **Orden fijo de valor**:
   Knowledge Layer → Regresión selectiva/partial revert con preview → CLI/chat → UI mínima → MCP read-only + suggest → Commit asistido aprobado → Post-MVP (Multimedia → CI diagnóstico → Modo Operador).
2. **Bloqueo entre fases**: No se abre una Fase `N+1` sin que todos los specs de la Fase `N` cumplan su criterio **Done** con pruebas deterministas verdes, compilación limpia y verificación de guardarrailes.
3. **Specs pequeños (un objetivo)**: Cada `SPEC-XXX` representa un incremento vertical u horizontal acotado. Ninguna feature se implementa sin pasar por `/speckit-specify` → indagación obligatoria (casos borde, errores esperados, reglas de negocio) → `/speckit-plan` → `/speckit-tasks` → `/speckit-implement`.
4. **Cierre formal de ADRs pendientes**:
   - **ADR-01 y ADR-02** (en `SPEC-004`, Fase 2): selección de store vectorial (`sqlite-vec` vs `LanceDB`) y modelo de embeddings por defecto + política de caché local.
   - **ADR-03** (en `SPEC-007`, Fase 4): granularidad exacta de `Module` (heurística por prefijos de ruta vs configuración de equipo/tags).
5. **Feature flags Post-MVP**: Toda capacidad de Fases 8–10 (multimedia side-channel, diagnóstico CI, Modo Operador) permanece desactivada por defecto en el MVP.

---

## 3. Mapa General de Fases y Specs

### MVP (Fases 0 a 7)

| Fase | Etapa (`stages.md`) | Spec ID | Slug (`specs/NNN-slug/`) | Objetivo principal |
|---|---|---|---|---|
| **Fase 0** *(Sem. 1–2)* | Etapa 0 — Cimientos | `SPEC-001` | `001-monorepo-core-cli-foundation` | Workspace Rust, contratos base del Core, `open_repo`, CLI `open`/`status` y fixture `simple-linear`. |
| **Fase 1** *(Sem. 2–4)* | Etapa 1 — Indexación básica | `SPEC-002` | `002-sqlite-history-indexer` | Persistencia SQLite local-first, migraciones forward-only, walk `git2` full/incremental (`index_jobs`, `stale`), CLI `index`, fixture `merge-commit`. |
| **Fase 1** *(Sem. 2–4)* | Etapa 1 — Indexación básica | `SPEC-003` | `003-file-lineage-rename-tracking` | Detección de renames con `git2`, `file_id` estable (`file_path_history`), `file_history`, `commit_summary`, CLI `history`, fixture `with-renames`. |
| **Fase 2** *(Sem. 4–6)* | Etapa 2 — Knowledge + RAG v1 | `SPEC-004` | `004-vector-store-embeddings-pipeline` | Cierre de ADR-01 y ADR-02, trait `VectorStore`, `diff_summary` truncado, proveedor abstracto de embeddings (mock offline) e indexación vectorial. |
| **Fase 2** *(Sem. 4–6)* | Etapa 2 — Knowledge + RAG v1 | `SPEC-005` | `005-hybrid-rag-causal-explain` | Retriever híbrido multi-granular, filtros (`path`, `author`, fechas UTC), anti-alucinación, `explain_query`, `related_commits`, CLI `explain`. |
| **Fase 3** *(Sem. 6–8)* | Etapa 3 — Regresión selectiva | `SPEC-006` | `006-selective-restore-partial-revert` | Resolución `path@date\|commit`, contrato `preview` → `apply` no destructivo, `DiffPreview` + `warnings`, revalidación `git2`, CLI `restore`/`revert-partial`, fixture `dirty-worktree`. |
| **Fase 4** *(Sem. 8–9)* | Etapa 4 — Módulos + ownership | `SPEC-007` | `007-module-evolution-ownership` | Cierre de ADR-03, `modules` y `commit_modules` (+ base de `clusters`), `list_modules`, `module_evolution`, `ownership_stats`, CLI `module`, fixture `multi-module`. |
| **Fase 5** *(Sem. 9–12)* | Etapa 5 — UI mínima | `SPEC-008` | `008-desktop-shell-evolution-timeline` | Shell Tauri 2 + Svelte 5 (tema oscuro WCAG AA, i18n español), `Repo open`, `IndexProgress`, banner `stale`, `EvolutionTimeline`, `DiffPane` y atajos de teclado. |
| **Fase 5** *(Sem. 9–12)* | Etapa 5 — UI mínima | `SPEC-009` | `009-desktop-chat-safe-restore-ui` | `ChatPanel` con citas clicables a commits + flujo visual `preview` → `ConfirmApplyDialog` → `apply` (cero mutaciones en 1 clic). |
| **Fase 6** *(Sem. 12–14)* | Etapa 6 — MCP read-only | `SPEC-010` | `010-agent-orchestrator-commit-suggestion` | Capa agéntica TS `strict` (`Observador`/`Asistente`), `suggest_commit_grouping` + `generate_commit_with_context`, CLI `commit-suggest`, secretos fuera del repo. |
| **Fase 6** *(Sem. 12–14)* | Etapa 6 — MCP read-only | `SPEC-011` | `011-mcp-server-readonly-suggest` | Servidor MCP local versionado (`stdio`/socket) con 6 tools read/suggest/preview (sin apply), logs sin secretos y guía Cursor/Codex. |
| **Fase 7** *(Sem. 14–16)* | Etapa 7 — Apply aprobado | `SPEC-012` | `012-approved-commit-apply-loop` | `apply_approved_commit` con `approval_id` vigente y revalidación `git2`, unificando el loop Chat / UI / MCP con aprobación humana obligatoria. |

### Post-MVP (Fases 8 a 10 — Bloqueado hasta cerrar Fase 7)

| Fase | Orden `stages.md` | Spec ID | Slug tentativo | Objetivo principal |
|---|---|---|---|---|
| **Fase 8** | Post-MVP #1 | `SPEC-013` | `013-visual-commit-clustering` | Clustering visual de commits relacionados en timeline y grafo de módulos. |
| **Fase 8** | Post-MVP #3 | `SPEC-014` | `014-semantic-blame-insights` | Blame semántico enriquecido con contexto causal y linaje de renames. |
| **Fase 8** | Post-MVP #5 | `SPEC-015` | `015-merge-impact-conflict-prediction` | Predicción de conflictos e impacto de merges mediante historial causal y acoplamientos. |
| **Fase 9** | Post-MVP #2 | `SPEC-016` | `016-multimedia-side-channel` | Side-channel local (`media_attachments`) por `commit_hash` (voz corta + transcript, imágenes/diagramas). |
| **Fase 9** | Post-MVP #4 | `SPEC-017` | `017-ci-diagnostic-correlation` | Correlación diagnóstica de logs/status de CI con commits y módulos (solo lectura). |
| **Fase 10** | Post-MVP #6 | `SPEC-018` | `018-bounded-operator-mode` | Modo Operador acotado por políticas explícitas, presupuestos y auditoría de mutaciones. |
| **Fase 10** | Post-MVP #7 | `SPEC-019` | `019-large-monorepo-optimization` | Escalado de indexación, particionado de vectores y memoria en monorepos masivos. |

---

## 4. Detalle por Fase, Dependencias y Criterios Done

### Fase 0 — Cimientos del Monorepo y Línea Base (`Etapa 0`, Semanas 1–2)

- **SPEC-001 (`001-monorepo-core-cli-foundation`)**:
  - **Precondiciones**: Ninguna (inicio del proyecto).
  - **Alcance**: Workspace Cargo (`crates/gittracer-core`, `crates/gittracer-cli`), contratos fundacionales (`CORE_API_VERSION` semver, catálogo base de errores tipados sin `panic`, normalización de rutas relativas al repo, marcas temporales UTC, feature flags post-MVP desactivadas), operación `open_repo(path)` vía `git2`, resolución determinista de ruta de datos local por repositorio, CLI `gittracer open [path]` y `gittracer status` (`--repo`, `--json`, `--verbose`, `NO_COLOR`, stdout/stderr, exit codes `0/1/2/10`), generador determinista del fixture `fixtures/repos/simple-linear` y configuración de CI local (`cargo test`, `cargo clippy`, `cargo fmt --check`).
  - **Fuera de alcance**: Indexación de commits en SQLite, vectores/RAG, UI desktop, servidor MCP, mutaciones del working tree.
  - **Criterio Done**: Abrir `simple-linear` desde Core API y `gittracer status` (humano y `--json`) reportando ruta normalizada, estado básico del repo y suite de pruebas + lint en verde.

### Fase 1 — Indexación Causal y Linaje de Archivos (`Etapa 1`, Semanas 2–4)

- **SPEC-002 (`002-sqlite-history-indexer`)**:
  - **Precondiciones**: `SPEC-001` Done.
  - **Alcance**: Esquema SQLite inicial (`repositories`, `commits`, `files`, `commit_files`, `index_jobs`) en el directorio de datos de la app (nunca dentro de `.git`), motor de migraciones forward-only versionadas con prueba de upgrade desde versión previa, walk de commits vía `git2` (prohibido shell-out a `git`), indexación completa e incremental por `last_indexed_commit` con upserts idempotentes por `(commit_hash, path)`, registro de progreso en `index_jobs` sin bloqueo, detección de índice `stale` ante cambios externos, operación de limpieza de índice al remover un repositorio, CLI `gittracer index [--full]`, y fixture `merge-commit`.
  - **Fuera de alcance**: Detección avanzada de renames/`file_path_history` (`SPEC-003`), embeddings/vectores (`SPEC-004`), módulos.
  - **Criterio Done**: Indexar `simple-linear` y `merge-commit` en modo full e incremental sin duplicar commits ni requerir reindexación total si `HEAD` avanza linealmente.

- **SPEC-003 (`003-file-lineage-rename-tracking`)**:
  - **Precondiciones**: `SPEC-002` Done.
  - **Alcance**: Detección de renames mediante similitud de `git2` durante el walk, tabla `file_path_history` y asignación de `file_id` estable a través de múltiples cambios de ruta, consultas Core `file_history(path, follow_renames: true)` y `commit_summary(hash)`, CLI `gittracer history <path>` (salida humana + `--json`), y fixture determinista `with-renames`.
  - **Fuera de alcance**: Resúmenes vectoriales/RAG, clustering de commits, mutaciones restore.
  - **Criterio Done**: `gittracer history <ruta-actual>` sobre `with-renames` reconstruye el linaje completo desde el nombre original hasta el actual y pasa tests de integración con `git2` y SQLite reales.

### Fase 2 — Knowledge Layer: Vectores y RAG Híbrido (`Etapa 2`, Semanas 4–6)

- **SPEC-004 (`004-vector-store-embeddings-pipeline`)**:
  - **Precondiciones**: `SPEC-003` Done.
  - **Alcance**: Cierre documentado de **ADR-01 (`sqlite-vec` vs `LanceDB`)** y **ADR-02 (modelo de embeddings por defecto y caché local)**; trait `VectorStore` en `gittracer-core`; generación acotada de `diff_summary` truncado (nunca indexar diffs completos masivos); abstracción `EmbeddingProvider` desacoplada de vendors (con implementación mock determinista offline para tests y transmisión mínima indispensable de fragmentos); persistencia en `embeddings` e integración al pipeline incremental de indexación.
  - **Fuera de alcance**: Orquestación de prompts LLM, UI de chat, herramientas MCP.
  - **Criterio Done**: Indexación vectorial determinista offline en pruebas de integración sin regresiones `O(n^2)` evidentes sobre un fixture mediano.

- **SPEC-005 (`005-hybrid-rag-causal-explain`)**:
  - **Precondiciones**: `SPEC-004` Done.
  - **Alcance**: Motor de recuperación híbrida y multi-granular combinando similitud vectorial + filtros estructurales (`path`, `author`, rango temporal UTC) + linaje (`file_id`) + señal temporal; retorno tipado `RetrievalResult` con `Evidence`, scores parciales y `confidence` (`low|medium|high`); política estricta anti-alucinación (`no encontrado` / `índice incompleto` cuando falte evidencia); APIs Core `explain_query` y `related_commits`; CLI `gittracer explain <query>` con filtros por path y fechas.
  - **Fuera de alcance**: Llamadas generativas obligatorias a LLM externo para responder la CLI básica si no está configurado (devolver evidencia estructurada limpia), mutaciones del repositorio.
  - **Criterio Done**: Consultas en lenguaje natural sobre fixtures devuelven commits reales con evidencia verificable; consultas filtradas por `path` no contaminan resultados con otros paths.

### Fase 3 — Regresión Selectiva y Partial Revert Seguros (`Etapa 3`, Semanas 6–8)

- **SPEC-006 (`006-selective-restore-partial-revert`)**:
  - **Precondiciones**: `SPEC-003` y `SPEC-005` Done.
  - **Alcance**: Resolución de `path @ date | commit` siguiendo renames (errores tipados `AmbiguousDate`, `PathNotFound`, `NotIndexed`), contrato estricto en dos fases `preview` → `apply`: `preview_restore_file` y `preview_partial_revert` (garantía de no modificar el working tree), emisión de `DiffPreview` con `preview_id` con TTL y `warnings` (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`), `apply_restore` y `apply_partial_revert` con revalidación del estado real vía `git2`, creación no destructiva de commit nuevo o rama nueva (prohibido `reset --hard` o reescribir historia publicada por defecto), mensajes de commit atribuidos a gitTracer con motivo explícito, CLI `gittracer restore` y `gittracer revert-partial` (`--preview` por defecto, `--apply`, exit code `3`), y fixture `dirty-worktree`.
  - **Fuera de alcance**: UI de confirmación visual (`SPEC-009`), aprobación desde MCP (`SPEC-012`), stash automático silencioso sin consentimiento.
  - **Criterio Done**: Tests obligatorios en verde sobre `with-renames` y `dirty-worktree`: `preview_*` no toca disco, `apply_*` crea commit nuevo limitado exclusivamente a los paths pedidos, y `preview_id` expirado retorna `PreviewExpired`.

### Fase 4 — Módulos, Ownership y Clustering Base (`Etapa 4`, Semanas 8–9)

- **SPEC-007 (`007-module-evolution-ownership`)**:
  - **Precondiciones**: `SPEC-006` Done.
  - **Alcance**: Cierre documentado de **ADR-03 (granularidad exacta de `Module`)**; heurística configurable por prefijos de carpeta; tablas `modules`, `commit_modules` y estructura base `clusters`/`cluster_members`; consultas Core `list_modules`, `module_evolution(module, from?, to?)`, `ownership_stats(module | path)` y agrupación básica de commits relacionados; CLI `gittracer module <name>`; fixture `multi-module`.
  - **Fuera de alcance**: Visualización gráfica de clusters (`SPEC-013`, Post-MVP), UI desktop (`SPEC-008`).
  - **Criterio Done**: Listar evolución, distribución de autores/ownership y commits relacionados por módulo en `multi-module` desde Core y CLI con tests deterministas en verde.

### Fase 5 — Desktop UI Mínima (`Etapa 5`, Semanas 9–12)

- **SPEC-008 (`008-desktop-shell-evolution-timeline`)**:
  - **Precondiciones**: `SPEC-007` Done.
  - **Alcance**: Crate `crates/gittracer-tauri` como capa pura de transporte IPC hacia `gittracer-core` y frontend `apps/desktop` (Svelte 5 + Tailwind CSS + sistema de localización en español sin textos hardcodeados, tema oscuro por defecto, contraste WCAG AA ≥ 4.5:1 con clases explícitas en elementos interactivos); pantallas `Repo open` + `IndexProgress` en background no bloqueante + banner no modal de índice `stale`; `EvolutionTimeline` (navegable por archivo siguiendo renames o por módulo); `DiffPane` (side-by-side / unified resaltando renames); atajos de teclado principales (`?`, `Esc`, navegación en timeline).
  - **Fuera de alcance**: Gestión genérica de branches/remotes/stash estilo cliente Git completo, chat panel y modal de mutaciones (`SPEC-009`), multimedia.
  - **Criterio Done**: Compilación completa Tauri + Vite/Svelte y smoke test de interfaz abriendo un repo fixture, mostrando progreso de índice y recorriendo timeline + diffs vía teclado sin bloquear el hilo UI.

- **SPEC-009 (`009-desktop-chat-safe-restore-ui`)**:
  - **Precondiciones**: `SPEC-008` Done.
  - **Alcance**: `ChatPanel` conectado a `explain_query` con *evidence chips* clicables que navegan al commit correspondiente en `EvolutionTimeline` y `DiffPane` (indicando explícitamente confianza baja o ausencia de evidencia); flujo completo en interfaz para regresión selectiva/partial revert mediante `preview_*` → `ConfirmApplyDialog` (mostrando `DiffPreview.stats`, diff por archivo y `warnings` de alto contraste) → `apply_*`, prohibiendo mutaciones en un solo clic.
  - **Fuera de alcance**: Generación de commits asistidos desde chat/MCP (`SPEC-010`/`SPEC-012`), grabación de voz o adjuntos multimedia.
  - **Criterio Done**: Flujo E2E verificado en app desktop: abrir repo → consultar en chat o timeline → previsualizar restore → confirmar explícitamente → verificar commit nuevo sin mutar otros archivos.

### Fase 6 — Agent Layer & MCP Read-Only + Commit Suggest (`Etapa 6`, Semanas 12–14)

- **SPEC-010 (`010-agent-orchestrator-commit-suggestion`)**:
  - **Precondiciones**: `SPEC-009` Done.
  - **Alcance**: Paquete `agent/orchestrator` en TypeScript (`strict`) comunicándose con `gittracer-core` vía contrato JSON/IPC estable (prohibido acceder directamente a `.git` o SQLite); modelos de autonomía `Observador` y `Asistente` (`Operador` desactivado detrás de flag); capacidades `suggest_commit_grouping` y `generate_commit_with_context` apoyadas en el Knowledge Layer causal (con citación de hashes/evidencia y prohibición estricta de alucinar); integración en CLI `gittracer commit-suggest` (solo propuesta, sin escritura); abstracción de proveedor LLM con secretos en `.env` / secret store.
  - **Fuera de alcance**: Ejecución automática de `git commit`, servidor MCP (`SPEC-011`), aplicación de commits aprobados (`SPEC-012`).
  - **Criterio Done**: Tests de contrato y orquestación en TypeScript verificando grouping y mensajes contextualizados con evidencia real sobre working tree sucio sin modificar el repositorio.

- **SPEC-011 (`011-mcp-server-readonly-suggest`)**:
  - **Precondiciones**: `SPEC-010` Done.
  - **Alcance**: Paquete `agent/mcp-server` exponiendo servidor MCP local (`stdio` o socket documentado) con versionado explícito de schemas y registro local de llamadas sin filtrar secretos; tools MVP de lectura y propuesta sin escritura: `explain_file_evolution`, `get_module_ownership`, `search_causal_history`, `suggest_commit_grouping`, `generate_commit_with_context`, `preview_restore_or_partial_revert`; documentación de configuración local para Cursor y Codex; suite de tests de contrato MCP.
  - **Fuera de alcance**: Tool `apply_approved_commit` (`SPEC-012`), tools multimedia (`attach_*`).
  - **Criterio Done**: Un cliente MCP (o harness automatizado) invoca las 6 tools contra un repo fixture indexado, obteniendo explicaciones causales, previews y sugerencias de commit sin poder escribir ni mutar el repositorio.

### Fase 7 — Cierre del Loop MVP: Apply Aprobado (`Etapa 7`, Semanas 14–16)

- **SPEC-012 (`012-approved-commit-apply-loop`)**:
  - **Precondiciones**: `SPEC-011` Done.
  - **Alcance**: Operación Core `apply_approved_commit` exigiendo `approval_id` vigente de un preview previo y revalidando el working tree y diff reales mediante `git2` (prohibido confiar ciegamente en diffs enviados por agentes externos o ejecutar `git commit -am`); exposición controlada como tool MCP `apply_approved_commit` (con confirmación explícita) e integración unificada en UI (`ConfirmApplyDialog` para commit asistido) y Chat/CLI; atribución de commit asistido por gitTracer.
  - **Fuera de alcance**: Modo Operador autónomo (`SPEC-018`), multimedia (`SPEC-016`), diagnóstico profundo CI (`SPEC-017`).
  - **Criterio Done**: Loop completo validado de extremo a extremo: sugerencia de commit o regresión vía MCP/chat/UI → preview con `approval_id` → aprobación humana → commit aplicado únicamente tras revalidación en Core; fallo limpio ante `PreviewExpired` o cambios posteriores no previstos.

### Fases 8 a 10 — Post-MVP *(No iniciar hasta completar Fase 7)*

- **Fase 8 — Comprensión Avanzada (`SPEC-013` a `SPEC-015`)**: Clustering visual de commits, blame semántico mejorado y predicción de conflictos/impacto de merges.
- **Fase 9 — Side-Channel & CI (`SPEC-016` a `SPEC-017`)**: Adjuntos multimedia locales en `media_attachments` vinculados por `commit_hash` (`attach_voice_summary`, `attach_image_or_diagram`) y correlación diagnóstica de logs/status de CI.
- **Fase 10 — Escala y Autonomía (`SPEC-018` a `SPEC-019`)**: Modo Operador acotado por políticas de aprobación y auditoría, más optimización de indexación y caché para monorepos de gran tamaño.
