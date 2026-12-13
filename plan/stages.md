# Plan por etapas — gitTracer MVP y siguientes

## Principio

Cada etapa debe dejar el producto **usable en su eje diferencial**, no solo “infra lista”.
No adelantar multimedia, CI profundo ni Operador autónomo.

---

## Etapa 0 — Cimientos (semana 1–2)

**Objetivo:** monorepo, Core vacío, abrir repo, CLI hello.

- Estructura de crates/apps según `skills/architecture.md`
- `open_repo` + detección de `.git`
- CLI: `gittracer status` mínimo
- CI local: `cargo test` / lint
- **Done:** clonar/iniciar proyecto y listar path del repo abierto

---

## Etapa 1 — Indexación básica (semana 2–4)

**Objetivo:** commits + archivos en SQLite; walk con git2.

- Tablas `commits`, `commit_files`, `files` (sin vectores aún)
- Index full + incremental por `last_indexed_commit`
- Detección básica de renames → `file_id`
- CLI: `gittracer index`, `gittracer history <path>`
- Tests con fixtures `simple-linear` y `with-renames`
- **Done:** `history` sigue un rename en fixture

---

## Etapa 2 — Knowledge queries + RAG v1 (semana 4–6)

**Objetivo:** recuperación híbrida mínima.

- Embeddings de mensajes (+ diff summary truncado)
- Vector store (sqlite-vec o LanceDB)
- `explain_query` / CLI `gittracer explain`
- Filtros por path y rango de fechas
- **Done:** pregunta en lenguaje natural devuelve commits reales con evidencia

---

## Etapa 3 — Regresión selectiva y partial revert (semana 6–8)

**Objetivo:** diferencial de mutación segura.

- `preview_restore_file` / `preview_partial_revert`
- `apply_*` con commit nuevo y mensajes claros
- Warnings: dirty worktree, renames
- CLI con `--preview` default y `--apply`
- Tests de contrato preview/apply
- **Done:** restaurar un archivo a fecha en fixture sin tocar otros paths

---

## Etapa 4 — Módulos + ownership básico (semana 8–9)

**Objetivo:** eje módulo.

- Heurística de módulos por path prefix
- `module_evolution`, stats de autores
- CLI `gittracer module`
- **Done:** listar evolución de un módulo en `multi-module` fixture

---

## Etapa 5 — UI mínima Tauri + Svelte (semana 9–12)

**Objetivo:** superficie visual del diferencial.

- Open repo, progreso de índice
- Timeline de evolución de archivo/módulo
- Diff pane + confirm dialog para restore
- Chat panel conectado a `explain_query`
- **Done:** flujo UI: elegir archivo → ver historia → restore con confirmación

---

## Etapa 6 — MCP read-only + suggest commit (semana 12–14)

**Objetivo:** integración AI-first sin escritura ciega.

- MCP server con tools de lectura
- `suggest_commit_grouping` + `generate_commit_with_context`
- Documentación de conexión desde Cursor/Codex
- **Done:** un agente externo obtiene explicación de evolución y un mensaje de commit sugerido **sin** escribir en el repo

---

## Etapa 7 — Apply aprobado vía MCP/chat (semana 14–16)

**Objetivo:** cierre del loop con aprobación.

- `apply_approved_commit` con `approval_id`
- Flujo chat/UI/MCP unificado
- **Done:** commit aplicado solo tras preview explícito

---

## Post-MVP (orden sugerido)

1. Clustering visual de commits relacionados  
2. Multimedia side-channel (voz corta + transcript)  
3. Blame semántico mejorado  
4. CI diagnóstico (lectura de logs/status, no orquestación)  
5. Predicción de conflictos / impacto de merge  
6. Modo Operador acotado por políticas  
7. Optimización monorepos grandes  

---

## Criterio global de avance

No se abre una etapa N+1 si la N no cumple su **Done** con tests verdes y guardarrailes respetados.
