# gitTracer

Capa agéntica de conocimiento causal y acciones seguras sobre repositorios Git locales (**Pasado, Presente y Futuro** del código).

> **Principio rector**: Los agentes de código escriben. **gitTracer** entiende el repositorio, expone la evolución de archivos y módulos, propone mutaciones y commits contextualizados con evidencia real, y el usuario aprueba antes de aplicar cambios.

---

## Descripción y alcance

gitTracer **no** es un cliente Git genérico con chat ni un automatizador simple de commits. Su diferencial se apoya en:

1. **Knowledge Layer local-first**: indexación con `git2`, seguimiento de linaje/renames (`file_id`), evolución de módulos y recuperación híbrida (RAG causal + filtros estructurales).
2. **Mutaciones seguras (`preview` → `apply`)**: regresión selectiva (`restore`) y `partial_revert` no destructivos por defecto, con revalidación vía `git2` y aprobación humana.
3. **Interfaces paritarias**: Core en Rust consumido por CLI (`clap`), UI Desktop (`Tauri 2 + Svelte 5`) y servidor MCP local (`read-only` y sugerencia primero; escritura controlada tras aprobación).

---

## Tech Stack

| Capa | Tecnología | Notas |
|---|---|---|
| Core / Motor Git | **Rust + `git2` (`libgit2`)** | Indexación, linaje, RAG, `preview`/`apply` (sin shell-out a `git` en hot path) |
| CLI | **Rust (`clap`)** | Ciudadana de primera clase (`--json`, `--preview` por defecto, exit codes estables) |
| Desktop Shell | **Tauri 2** | Transporte IPC puro hacia `gittracer-core` |
| UI Desktop | **Svelte 5 + Tailwind CSS** | Tema oscuro de alta densidad, accesible (WCAG AA), localizada en español |
| Persistencia Local | **SQLite + `sqlite-vec` o `LanceDB`** | Local-first por repositorio; migraciones forward-only |
| Embeddings | Proveedor abstracto + caché local | API configurable y mock determinista offline para tests |
| Agent & MCP | **TypeScript (`strict`)** | Orquestación (`agent/orchestrator`) y servidor MCP local (`agent/mcp-server`) |

---

## Estado actual y estructura del repositorio

El proyecto se encuentra en fase de **planificación SDD** (previa a la implementación de `SPEC-001`):

```text
GitTracer/
├── .specify/                 # Constitución del proyecto y plantillas/scripts de Spec Kit
│   └── memory/constitution.md
├── plan/
│   ├── stages.md             # Hoja de ruta oficial (Etapas 0–7 y Post-MVP)
│   ├── development-plan.md   # Plan maestro dividido en fases y specs (SPEC-001..SPEC-019)
│   └── specify-prompts.md    # Prompts listos para invocar /speckit-specify por cada spec
├── specs/                    # Directorio reservado para specs generadas (specs/NNN-<slug>/)
├── .gitignore                # Excluye .agents/, .env, estado local Spec Kit y artefactos de build
└── .agents/                  # Skills y guardarrailes locales del agente (NO rastreado en Git)
```

> **Nota de higiene**: La carpeta `.agents/` contiene las customizaciones locales de Antigravity (skills `gittracer*`, `speckit-*` y `rules/guardrails.md`) y permanece excluida en `.gitignore`.

---

## Flujo Spec-Driven Development (SDD)

Ninguna funcionalidad se implementa sin su especificación aprobada ni antes de completar el criterio **Done** de la fase previa:

1. Consultar [constitution.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/.specify/memory/constitution.md), [stages.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/stages.md) y [development-plan.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/development-plan.md).
2. Tomar el prompt correspondiente en [specify-prompts.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/plan/specify-prompts.md) e invocar `/speckit-specify`.
3. Responder la indagación obligatoria sobre **casos borde**, **errores esperados** y **reglas de negocio**.
4. Continuar el ciclo Spec Kit: `/speckit-clarify` → `/speckit-plan` → `/speckit-tasks` → `/speckit-implement`.

---

## Instalación, ejecución y pruebas (objetivo a partir de `SPEC-001`)

### Requisitos previos
- **Rust** (`cargo`, `rustc` estables) y dependencias de compilación de `libgit2` / Tauri 2.
- **Node.js + pnpm** (para `apps/desktop`, `agent/orchestrator` y `agent/mcp-server`).
- **Python 3** (scripts de Spec Kit en `.specify/scripts/python/`).
- Archivo `.env` local (fuera de Git, basado en `.env.example` cuando se introduzca en `SPEC-004`/`SPEC-010`) para proveedores externos opcionales de embeddings/LLM.

### Comandos y pruebas de interfaces (se habilitan incrementalmente por spec)
- **Compilación y tests del Core/CLI** (`SPEC-001`+): `cargo test` y `cargo clippy --all-targets`.
- **Pruebas de contrato CLI** (`SPEC-001`+): `gittracer status --json`, `gittracer index`, `gittracer history <path>`, `gittracer explain <query>`, `gittracer restore <path> --to <date|commit> --preview`.
- **App Desktop Tauri + Svelte** (`SPEC-008`+): build y smoke test desde `apps/desktop` y `crates/gittracer-tauri`.
- **Servidor MCP local** (`SPEC-011`+): transporte local `stdio`/socket con contrato de herramientas verificable en pruebas automatizadas y conexión desde Cursor/Codex.

### Datos y repositorios de prueba (fixtures)
A partir de `SPEC-001`..`SPEC-007` se generarán repositorios Git deterministas bajo `fixtures/repos/` (sin depender de red externa ni mockear `libgit2` en integración):
- `simple-linear` (`SPEC-001`): commits lineales y evolución básica.
- `merge-commit` (`SPEC-002`): historial con merges y múltiples padres.
- `with-renames` (`SPEC-003`): cadenas de renames detectables y seguimiento de `file_id`.
- `dirty-worktree` (`SPEC-006`): cambios sin commitear para validar advertencias y seguridad en `preview`/`apply`.
- `multi-module` (`SPEC-007`): múltiples prefijos de carpeta para evolución y ownership por módulo.
