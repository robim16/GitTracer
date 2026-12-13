<!--
Sync Impact Report
==================
Version change: 1.0.0 -> 1.0.1 (PATCH: alignment of relocated paths to .agents/ and plan/, and completed git/gitignore initialization)
Modified principles:
- None (non-semantic path reference alignment)
Templates & source docs aligned:
- README.md, plan/stages.md, plan/development-plan.md, plan/specify-prompts.md
- .agents/rules/guardrails.md, .agents/skills/gittracer/SKILL.md
- .agents/skills/gittracer-{architecture,knowledge-layer,api-core,database,frontend,agent-mcp,cli,tests}/SKILL.md
- .agents/skills/gittracer/references/{legacy-spec-template,prompts-for-specs}.md
- .specify/templates/{constitution,spec,plan,tasks}-template.md
Follow-up TODOs:
- Resolver y documentar en specs/ADR de Etapas 2 y 4: sqlite-vec vs LanceDB (SPEC-004), modelo de embeddings por defecto/caché (SPEC-004) y granularidad exacta de Module (SPEC-007).
- Nota: .gitignore raíz (incluyendo .agents/ y .env) y `git init` ya fueron ejecutados en la preparación inicial del repositorio.
-->

# gitTracer Constitution

## Core Principles

### I. Identidad Causal y Prioridad de Valor (NON-NEGOTIABLE)

gitTracer **NO** es un cliente Git genérico con chat ni un automatizador simple de commits; **ES**
una capa de conocimiento causal sobre repositorios Git (Pasado, Presente y Futuro) acompañada de
acciones seguras informadas por ese conocimiento. Toda funcionalidad propuesta **DEBE** demostrar
explícitamente cómo refuerza al menos uno de estos pilares: comprensión semántica y causal del
pasado (RAG especializado, evolución de archivos/módulos), visibilidad del presente (ownership real,
acoplamientos, salud de branches) o asistencia segura al futuro (regresión selectiva, partial revert,
commits enriquecidos con aprobación). Si una feature no responde a esta pregunta o solo replica
operaciones genéricas de un cliente Git tradicional, **DEBE** rechazarse o quedar fuera del MVP.

El desarrollo **DEBE** respetar el orden fijo de prioridad de valor definido para el producto:
1. Knowledge Layer (indexación + RAG híbrido + evolución de archivos/módulos)
2. Regresión selectiva y partial revert con preview obligatorio
3. CLI y chat básico que consumen el Knowledge Layer
4. UI visual mínima (timeline de evolución de archivo/módulo + visor de diff)
5. Servidor MCP con tools de consulta (`read-only` primero)
6. Generación asistida de commits contextualizados (con aprobación humana)
7. Multimedia en side-channel (voz/imagen) — fase post-MVP
8. Diagnóstico profundo de CI (lectura de logs/status) — fase post-MVP
9. Modo Operador acotado por políticas — fase post-MVP

Queda **PROHIBIDO** invertir este orden o adelantar capacidades post-MVP (puntos 7 a 9) antes de
cerrar el MVP salvo decisión explícita documentada; las capacidades post-MVP **DEBEN** permanecer
detrás de feature flags internas desactivadas por defecto.

### II. Arquitectura Unidireccional y Local-First

Las dependencias entre capas **DEBEN** fluir estrictamente en una sola vía hacia el núcleo:
`UI (Tauri 2 + Svelte 5)`, `CLI (Rust/clap)`, `MCP Server` y `Agent Layer (TypeScript)` consumen
`gittracer-core` (Rust + `git2`) a través de contratos estables (librería, IPC JSON o socket local
documentado). `gittracer-core` **NO DEBE** depender de UI, CLI, MCP ni Agent Layer, y **NO DEBE**
contener prompts de LLM, lógica de transporte HTTP ni código de interfaz visual.

Las capas cliente **NO DEBEN** acceder directamente a `.git` ni a la base SQLite saltándose el Core,
ni reimplementar recorridos de historial (`git log` parsing) ni lógica de RAG/embeddings. El motor
**DEBE** utilizar `git2` (`libgit2`) para operar sobre Git; queda **PROHIBIDO** hacer shell-out al
binario `git` en el hot path de indexación o revalidación (permitido únicamente en prototipos
desechables o scripts de fixtures).

La arquitectura **DEBE** ser **local-first** y operar offline sobre el repositorio local. Cada
repositorio indexado **DEBE** contar con su base SQLite (y store vectorial detrás de un trait
`VectorStore`) ubicada bajo el directorio de datos de la aplicación (nunca dentro de `.git` salvo
diseño explícito documentado), con migraciones versionadas forward-only en el MVP, upserts
idempotentes por `(commit_hash, path)` y sin requerir PostgreSQL ni servicios en la nube. Las tareas
pesadas de mantenimiento (`VACUUM`, `ANALYZE`) **NO DEBEN** ejecutarse en el hot path de apertura del
repositorio.

### III. Knowledge Layer Causal, Híbrido y Basado en Evidencia

La indexación **DEBE** detectar renames y asignar un `file_id` estable (`file_path_history`) para
preservar el linaje completo de cada archivo a lo largo del historial, así como asociar commits a un
`Module` mediante heurística configurable de prefijos de ruta. El indexador **DEBE** soportar modo
completo e incremental por `last_indexed_commit` en segundo plano sin bloquear la UI (reportando
progreso mediante `index_jobs`), y **DEBE** marcar el índice como `stale` ante cambios externos no
rastreados (como `fetch` o `gc` agresivo).

La recuperación RAG **DEBE** ser híbrida y multi-granular: fusionar similitud vectorial (sobre
mensajes de commit y `diff_summary` truncados, nunca indexando diffs completos masivos sin acotar en
monorepos) con filtros estructurales (`path`, `module`, `author`, rango temporal) y linaje
(`file_id`/`module_id`), permitiendo escalar desde fragmentos/hunks hacia archivo, módulo o cluster.
El proveedor de embeddings **DEBE** abstraerse tras una interfaz desacoplada; queda **PROHIBIDO**
acoplar `gittracer-core` a un único vendor de LLM o embeddings.

Toda explicación o respuesta agéntica **DEBE** basarse en evidencia real recuperada del índice
(`commit` hashes, rutas, fragmentos y nivel de confianza). Si el índice carece de datos suficientes,
el sistema **DEBE** responder `"no encontrado"` / `"índice incompleto"` o confianza baja (`low`);
queda **ESTRICTAMENTE PROHIBIDO** que el LLM alucine commits, rutas o autorías inexistentes.

### IV. Mutaciones Seguras, No Destructivas y con Preview + Aprobación (NON-NEGOTIABLE)

Toda operación que modifique el working tree o cree commits (regresión selectiva, `partial_revert`,
commit asistido) **DEBE** operar en modo **no destructivo por defecto**: generar un nuevo commit o
una nueva rama. Queda **PROHIBIDO** ejecutar `reset --hard`, `git commit -am` directo o reescribir
historia publicada sin confirmación explícita y repetida del usuario.

Toda mutación **DEBE** implementar el contrato separado en dos fases **`preview` → `apply`**:
- Las operaciones `preview_*` **NO DEBEN** modificar el working tree y **DEBEN** producir un
  `DiffPreview` con identificador único (`preview_id` / `approval_id`), estadísticas, diffs por
  archivo y advertencias (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`, entre otras).
- Antes de operaciones complejas o mutaciones, el Core **DEBE** verificar el estado del working tree
  y emitir alertas o exigir stash controlado.
- Las operaciones `apply_*` **DEBEN** exigir un `preview_id` / `approval_id` válido y no expirado
  (retornando `PreviewExpired` en caso contrario) y **DEBEN** revalidar el estado real del
  repositorio vía `git2` antes de aplicar cambios, sin confiar ciegamente en diffs enviados por
  agentes externos.

El alcance de toda regresión o `partial_revert` **DEBE** ser explícito por rutas o módulo; queda
**PROHIBIDO** revertir un commit completo por defecto cuando el usuario solicitó archivos concretos.
El nivel de autonomía por defecto del producto es **Asistente** (propone mutaciones con preview y
espera aprobación humana), coexistiendo con **Observador** (solo lectura); **Operador** queda
bloqueado en el MVP. Todo commit generado o asistido **DEBE** mencionar su origen (asistido por
gitTracer) y, en regresiones o `partial_revert`, detallar el motivo.

### V. Interfaces Consistentes, Contratos Tipados y UX de Alta Densidad

CLI, UI Desktop y MCP Server son consumidores paritarios del mismo Core API y **DEBEN** mantener
semántica equivalente para las mismas operaciones. La Core API (`CORE_API_VERSION` semver) y los
schemas de tools MCP **DEBEN** estar fuertemente tipados, ser serializables en JSON sin emitir
`panic` a través de límites IPC, normalizar toda ruta respecto a la raíz del repositorio y expresar
fechas en UTC o con zona horaria explícita. Todo cambio breaking en contratos Core o MCP **DEBE**
incrementar versión major y documentarse.

- **MCP Server**: En el MVP expone tools locales (`stdio` o socket) de lectura y sugerencia sin
  escritura automática (`explain_file_evolution`, `get_module_ownership`, `search_causal_history`,
  `suggest_commit_grouping`, `generate_commit_with_context`, `preview_restore_or_partial_revert`),
  registrando llamadas para depuración local sin filtrar secretos. Las tools de escritura (como
  `apply_approved_commit` en su etapa) **DEBEN** requerir un `approval_id` explícito de preview.
- **CLI**: Es ciudadana de primera clase. **DEBE** ofrecer salida humana por defecto (respetando
  `NO_COLOR`), flag `--json` para automatización, datos por `stdout`, errores por `stderr`,
  `--preview` como comportamiento por defecto en `restore` y `revert-partial`, y códigos de salida
  estables (`0` OK, `1` uso/validación, `2` repo no indexado/path no encontrado, `3` preview
  requerido/apply rechazado, `10` error interno Git/Core).
- **UI Desktop**: Inspirada en la velocidad y densidad informacional de Sublime Merge (sin clonar
  flujos propietarios), **DEBE** dar igual jerarquía a la navegación visual de evolución de
  archivos/módulos y al chat con citas clicables a commits. **DEBE** incluir atajos de teclado en
  flujos principales (`?`, `Esc`, navegación en timeline), usar tema oscuro por defecto con alto
  contraste en diffs, cumplir accesibilidad WCAG AA (contraste mínimo 4.5:1 con clases de color de
  texto explícitas en botones, badges y chips), mostrar banner no modal ante índice `stale`, no
  bloquear la UI durante reindexaciones y prohibir mutaciones con un solo clic.

### VI. Privacidad, Gestión de Secretos y Side-Channel Multimedia

El índice SQLite, los vectores y los blobs multimedia **DEBEN** permanecer en máquina local (o
almacenamiento de equipo explícito). Queda **PROHIBIDO** enviar el repositorio completo o la base de
datos del índice a proveedores externos de LLM o embeddings; únicamente **DEBEN** transmitirse los
fragmentos o resúmenes mínimos indispensables para responder la consulta o generar el embedding
configurado. Al remover un repositorio de gitTracer, su índice local asociado **DEBE** limpiarse.

Todas las API keys de proveedores de LLM/embeddings y credenciales **DEBEN** gestionarse fuera del
código fuente y del repositorio (variables de entorno `.env` excluidas de Git o secret store local),
sin exponerse en logs ni respuestas de error. Los artefactos multimedia de fases posteriores (voz,
imágenes, diagramas) **DEBEN** almacenarse exclusivamente en un *side-channel* local vinculado por
`commit_hash` (`media_attachments`), quedando **PROHIBIDO** incrustarlos dentro de objetos Git.

### VII. Testing Determinista con Repositorios Reales y Contratos Verificados (NON-NEGOTIABLE)

Todo contrato público del Core (API Rust), comando CLI, tool MCP y migración de base de datos
**DEBE** contar con pruebas automatizadas antes de dar una tarea o etapa por completada. La pirámide
de pruebas **DEBE** incluir: (1) unit tests (parsing, heurística de módulos, fusión de scores RAG,
normalización de paths), (2) tests de integración del Core en disco temporal real con `git2` y
SQLite, (3) tests de contrato API (`preview`/`apply` y errores tipados), (4) tests de CLI (salida y
exit codes) y (5) tests de Agent/MCP (sin apply real salvo con `approval_id` de prueba).

Los tests de integración del Knowledge Layer **NO DEBEN** mockear `libgit2` (`git2`); **DEBEN**
ejecutarse contra repositorios fixture pequeños y deterministas bajo `fixtures/repos/`
(`simple-linear`, `with-renames`, `multi-module`, `merge-commit`, `dirty-worktree`). Las pruebas
automáticas **NO DEBEN** depender de red externa (el trait de embeddings **DEBE** mockearse en unit
tests, reservando smoke tests offline opcionales).

Ninguna feature de regresión selectiva o `partial_revert` **DEBE** marcarse como completada sin
tests verdes que verifiquen: seguimiento de renames en `file_history`, `preview_*` sin alterar el
disco, `apply_*` creando un commit nuevo limitado a los paths solicitados, filtrado por path en RAG,
indexación incremental sin duplicar commits, migración desde versión previa de DB, ausencia de
regresiones evidentes `O(n^2)` en indexación mediana y fallo claro ante `preview_id` expirado.

## Stack Tecnológico, Idioma y Restricciones Técnicas

### Stack Mandatorio y Estructura

- **Core y CLI**: Rust + `git2` (`libgit2`) + `clap`.
- **Desktop UI**: Tauri 2 + Svelte 5 + Tailwind CSS + visor de diffs (Monaco o visor ligero propio).
  Prohibido migrar a Electron.
- **Persistencia local**: SQLite + `sqlite-vec` o `LanceDB` tras trait `VectorStore`. Prohibido exigir
  PostgreSQL para el MVP.
- **Orquestación Agéntica y MCP**: TypeScript con tipado estricto (`strict`) para lógica de agente y
  tool calling; servidor MCP local en TypeScript o Rust.
- **Dependencias**: Queda **PROHIBIDO** añadir dependencias pesadas sin justificación documentada en
  términos del skill `gittracer-architecture` (`.agents/skills/gittracer-architecture/SKILL.md`).
- **Estructura de monorepo objetivo**: `crates/gittracer-core/`, `crates/gittracer-cli/`,
  `crates/gittracer-tauri/`, `apps/desktop/`, `agent/mcp-server/`, `agent/orchestrator/`,
  `fixtures/repos/`, `plan/` (manteniendo la infraestructura de Spec Kit en `.specify/` y las specs
  en `specs/NNN-<slug>/`; `.agents/` permanece local y excluida en `.gitignore`).

### Decisiones Arquitectónicas Abiertas

Las siguientes decisiones del MVP permanecen abiertas y **DEBEN** cerrarse formalmente mediante ADR
o especificación de la etapa correspondiente antes de su implementación definitiva:
1. Store vectorial principal: `sqlite-vec` embebido frente a `LanceDB` paralelo.
2. Modelo de embeddings por defecto y política de caché local.
3. Granularidad exacta de `Module` (heurística de prefijos de carpetas frente a tags o configuración
   de equipo).

### Idioma, Localización e Higiene del Repositorio

- **Código y contratos**: Todos los identificadores, nombres de APIs, esquemas de datos, comandos,
  errores tipados y comentarios técnicos **DEBEN** escribirse en **inglés**.
- **Documentación y UI**: La documentación de producto, skills, especificaciones y todas las
  etiquetas, alertas y mensajes de interfaz orientados al usuario final **DEBEN** estar en
  **español**, utilizando el sistema de localización del proyecto sin textos hardcodeados cuando
  aplique.
- **Control de versiones e higiene**: La carpeta `.agents/` y cualquier archivo de secretos (`.env`,
  claves locales) **DEBEN** figurar obligatoriamente en el `.gitignore` raíz y **NUNCA** ser
  rastreados por Git. Todo proyecto activo **DEBE** mantener `README.md` actualizado con propósito,
  stack, instrucciones de instalación/build, prueba de interfaces (CLI/API/MCP) y fixtures/datos de
  prueba.

## Flujo de Desarrollo, Etapas y Quality Gates

### Orden de Lectura y Spec-Driven Development (SDD)

1. Antes de diseñar, planificar o implementar cualquier cambio, el agente **DEBE** leer: el skill
   general `gittracer` (`.agents/skills/gittracer/SKILL.md`), `.agents/rules/guardrails.md`,
   `plan/stages.md`, `plan/development-plan.md` y el skill específico de la capa en
   `.agents/skills/gittracer-*/SKILL.md`.
2. Ninguna feature **DEBE** implementarse sin especificación previa aprobada (generada vía
   `/speckit-specify` usando `plan/specify-prompts.md` y registrada en `specs/NNN-<slug>/spec.md`),
   incorporando explícitamente la etapa del plan, contratos
   Core/CLI/MCP/Errores, alcance negativo (Fuera de alcance), seguridad `preview`/`apply`, datos e
   índice, tests de aceptación, guardarrailes aplicados y decisiones abiertas.
3. Antes de redactar un `spec.md` definitivo, se **DEBE** indagar con el usuario (o explicitar
   supuestos aprobados) sobre tres ejes obligatorios: casos borde, errores esperados y reglas de
   negocio e invariantes.
4. En tareas complejas o refactorizaciones, se **DEBE** presentar primero la propuesta/plan de
   implementación y solicitar confirmación antes de modificar archivos o escribir código.

### Ejecución por Etapas y Criterio de Avance

Las entregas **DEBEN** seguir secuencialmente el roadmap de `plan/stages.md`:
- **Etapa 0 (Cimientos)**: estructura de monorepo, `open_repo` con detección de `.git`,
  `gittracer status` mínimo, CI local (`cargo test` / lint).
- **Etapa 1 (Indexación básica)**: walk con `git2`, tablas `commits`, `commit_files` y `files` en
  SQLite, indexación full e incremental, detección de renames (`file_id`), CLI `index` / `history`,
  fixtures `simple-linear` y `with-renames`.
- **Etapa 2 (Knowledge queries + RAG v1)**: embeddings de mensajes + diff summaries truncados,
  vector store, `explain_query` / `gittracer explain`, filtros por path y fechas.
- **Etapa 3 (Regresión selectiva y partial revert)**: `preview_restore_file`,
  `preview_partial_revert`, `apply_*` con commit nuevo y warnings, CLI `--preview` default y
  `--apply`, tests de contrato.
- **Etapa 4 (Módulos + ownership básico)**: heurística por path prefix, `module_evolution`, stats de
  autores, CLI `gittracer module`, fixture `multi-module`.
- **Etapa 5 (UI mínima Tauri + Svelte 5)**: apertura de repo, progreso de índice, timeline de
  evolución, diff pane, confirmación de restore y panel de chat enlazado a `explain_query`.
- **Etapa 6 (MCP read-only + suggest commit)**: MCP server con tools de lectura,
  `suggest_commit_grouping`, `generate_commit_with_context` y guía para Cursor/Codex sin escritura.
- **Etapa 7 (Apply aprobado vía MCP/chat)**: `apply_approved_commit` con `approval_id` y flujo
  unificado chat/UI/MCP.

**Criterio global de avance**: Queda **PROHIBIDO** abrir una etapa `N+1` si la etapa `N` no cumple su
criterio **Done** con tests verdes y guardarrailes respetados.

### Quality Gates, Commits y Comunicación del Agente

- **Verificación antes de entregar**: Todo bloque implementado **DEBE** pasar pruebas unitarias y de
  integración aplicables (`cargo test`, tests TS/UI), análisis de tipado/linter, compilación de
  producción completa y smoke test de ejecución antes de marcarse como completado.
- **Commits atómicos locales**: Una vez aprobado un plan de implementación, cada bloque lógico
  verificado **DEBE** registrarse mediante `git add <rutas-explícitas>` (prohibido `git add .` a
  ciegas si existen temporales o secretos) y `git commit` en formato Conventional Commits
  referenciando la spec correspondiente; queda **PROHIBIDO** ejecutar `git push` automático sin
  autorización explícita del usuario.
- **Comunicación y Checklist Pre-Merge**: El agente **DEBE** citar el skill y la etapa del plan que
  ejecuta, detenerse y preguntar si una instrucción contradice `guardrails.md` o esta Constitución,
  preferir cambios pequeños por etapa frente a entregas monolíticas, actualizar o crear el spec si
  descubre comportamiento no documentado y verificar el checklist de merge: (1) refuerzo causal/evolutivo,
  (2) orden de etapas respetado, (3) mutaciones con preview y default no destructivo, (4) contratos y
  tests al día, (5) sin acoplar vendors en Core, (6) MCP read-only o con aprobación explícita, y (7)
  sin adelantar multimedia, CI profundo ni Modo Operador.

## Governance

Esta Constitución y `.agents/rules/guardrails.md` constituyen la autoridad normativa superior del proyecto gitTracer
y prevalecen sobre cualquier práctica ad-hoc o preferencia local de implementación. Las palabras
clave **DEBE** (`MUST`), **NO DEBE** (`MUST NOT`), **PROHIBIDO** (`MUST NOT`) y **DEBERÍA**
(`SHOULD`) poseen carácter normativo vinculante conforme a RFC 2119.

### Procedimiento de Enmienda y Versionado

1. Toda enmienda a esta Constitución **DEBE** realizarse mediante actualización explícita de
   `.specify/memory/constitution.md`, documentando la justificación, los artefactos impactados
   (`guardrails.md`, `SKILL.md`, `skills/*.md`, `plan/stages.md` o `specs/`) y el plan de migración
   si afecta contratos o esquemas en uso.
2. Ninguna enmienda entra en vigor sin revisión y aprobación explícita del responsable del proyecto.
3. La versión constitucional sigue **Semantic Versioning (`MAJOR.MINOR.PATCH`)**:
   - **MAJOR**: Eliminación o redefinición incompatible hacia atrás de principios `NON-NEGOTIABLE` o
     garantías de seguridad/arquitectura.
   - **MINOR**: Adición de nuevos principios o secciones, o expansión material de reglas obligatorias.
   - **PATCH**: Clarificaciones de redacción, correcciones ortográficas o ajustes no semánticos.

### Revisión de Cumplimiento

Todos los flujos de especificación, planificación (`/speckit-plan`), análisis (`/speckit-analyze`)
y revisión de pull requests **DEBEN** validar explícitamente cada artefacto contra las puertas
constitucionales (*Constitution Check*). Cualquier complejidad adicional o desviación respecto a un
principio no marcado como `NON-NEGOTIABLE` **DEBE** justificarse documentalmente en *Complexity
Tracking*; las violaciones a principios `NON-NEGOTIABLE` bloquean el avance hasta corregirse.
Utilizar `.agents/skills/gittracer/SKILL.md`, `.agents/rules/guardrails.md`, `plan/stages.md`,
`plan/development-plan.md` y `.agents/skills/gittracer-*/SKILL.md` como referencias operativas de
ejecución por capa.

**Version**: 1.0.1 | **Ratified**: 2026-12-13 | **Last Amended**: 2026-12-13
