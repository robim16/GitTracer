# Implementation Plan: SPEC-001 — Cimientos del Monorepo, Core API Base y CLI Inicial

**Branch**: `001-monorepo-core-cli-foundation` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)  
**Input**: Feature specification from [spec.md](./spec.md) (`Etapa 0 — Cimientos`, Semanas 1–2)

---

## Summary

`SPEC-001` construye los cimientos del monorepo Rust de **gitTracer** mediante un workspace Cargo compuesto por la librería central `crates/gittracer-core` y el binario CLI de primera clase `crates/gittracer-cli`, junto al generador determinista del fixture `fixtures/repos/simple-linear` y la compuerta de CI local. En el núcleo (`gittracer-core`), toda operación sobre repositorios Git locales (`open_repo`, `repo_status`) se ejecuta directamente con `git2` (`vendored-libgit2`, sin transporte de red ni shell-out al binario `git`), exponiendo contratos fuertemente tipados y serializables en JSON (`CORE_API_VERSION = "0.1.0"`, `FeatureFlags` post-MVP en `false`, `CoreError` sin `panic` en límites IPC), normalización de rutas internas con `/`, fechas UTC ISO-8601 (`...Z`) y aislamiento local-first en `<app_data_dir>/repos/<repo_id>/repo-meta.json` fuera de `.git`. Sobre esa base, `gittracer-cli` (`clap` v4) implementa `gittracer open [path]` y `gittracer status` con `--repo`, `--json`, `--verbose`, respeto de `NO_COLOR`, separación estricta `stdout`/`stderr`, mensajes de usuario en español y códigos de salida estables (`0`, `1`, `2`, `10`).

---

## Technical Context

**Language/Version**: Rust 2024/2021 edition (toolchain verificada `rustc 1.100.1` / `cargo 1.100.1`, objetivo `edition = "2021"`, `rust-version = "1.82"` para compatibilidad amplia con `IsTerminal` y toolchain estable); Python 3.12+ para script generador de fixtures  
**Primary Dependencies**:
- `gittracer-core`: `git2` `0.21` (`default-features = false`, `features = ["vendored-libgit2"]`), `serde` `1` (`derive`), `serde_json` `1`, `thiserror` `2`, `sha2` `0.10`, `dirs` `6`
- `gittracer-cli`: `gittracer-core` (path dependency), `clap` `4` (`derive`), `serde_json` `1`
- `dev-dependencies`: `tempfile` `3` (repositorios y `GITTRACER_DATA_DIR` aislados en disco temporal real)
*(Justificación de dependencias en [research.md](./research.md); cero dependencias pesadas de red, HTTP, SQLite, Tokio o LLM en Etapa 0).*  
**Storage**: Sistema de archivos local únicamente (`<app_data_dir>/repos/<repo_id>/repo-meta.json` escrito atómicamente vía archivo temporal + `rename` en `open_repo`); sin SQLite ni VectorStore en Etapa 0  
**Testing**: `cargo test --workspace` (unit tests de normalización/timestamps/repo_id/flags/errores, tests de integración en disco temporal con `git2` real sin mocks de `libgit2`, tests de contrato Core API, y tests de integración del binario CLI sobre `stdout`/`stderr`/exit codes/`NO_COLOR`/`GITTRACER_DATA_DIR`), más `cargo clippy --workspace --all-targets -- -D warnings` y `cargo fmt --all -- --check`  
**Target Platform**: Cross-platform desktop/CLI (Windows MSVC `x86_64-pc-windows-msvc`, Linux, macOS); verificada disponibilidad de `cmake` y Visual Studio C++ Build Tools en host Windows  
**Project Type**: Monorepo multi-crate Rust (librería Core + ejecutable CLI + generador de fixture determinista)  
**Performance Goals**: `open_repo` y `repo_status` sobre `simple-linear` por debajo de `200 ms` por invocación CLI compilada; cero llamadas a procesos externos (`git`) y cero operaciones `VACUUM`/pesadas en apertura  
**Constraints**:
- 100% offline-capable (sin llamadas de red ni en runtime ni en `cargo test`)
- Prohibido shell-out a `git` en `gittracer-core` y `gittracer-cli`
- Prohibido escribir cualquier archivo dentro de `.git` o el working tree del repositorio inspeccionado
- Cero `panic!` en rutas públicas del Core y límites IPC/CLI
- Código, APIs, variantes de error, claves JSON y comentarios técnicos en **inglés**; documentación de producto y textos/mensajes al usuario final en **español**  
**Scale/Scope**: Etapa 0 únicamente (`2` crates activos, `2` operaciones Core públicas, `2` subcomandos CLI, `1` fixture determinista `simple-linear`, configuración de CI local y actualización de `.gitignore` / `README.md`)

---

## Constitution Check

*GATE: Evaluado antes de Phase 0 (Research) y re-evaluado tras Phase 1 (Design & Contracts).*

| Principio Constitucional | Estado Pre-Design | Estado Post-Design | Verificación de Diseño en `SPEC-001` |
|---|---|---|---|
| **I. Identidad Causal y Prioridad de Valor** *(NON-NEGOTIABLE)* | PASS | PASS | Respeta estrictamente Etapa 0 del roadmap (`stages.md`); no adelanta cliente Git genérico ni capacidades Post-MVP (7–9). `FeatureFlags` (`multimedia`, `ci_diagnostics`, `operator_mode`) permanecen inicializadas en `false` por defecto. |
| **II. Arquitectura Unidireccional y Local-First** | PASS | PASS | `gittracer-cli` depende únicamente de `gittracer-core`; `gittracer-core` no depende de CLI, UI, MCP, Agent ni HTTP. Usa `git2` (`vendored-libgit2`) sin shell-out a `git`. Persiste `repo-meta.json` únicamente en `<app_data_dir>/repos/<repo_id>/` (nunca dentro de `.git`). |
| **III. Knowledge Layer Causal, Híbrido y Basado en Evidencia** | N/A (Etapa 1–2) | N/A (Etapa 1–2) | No se implementa SQLite, RAG ni embeddings en Etapa 0; `RepoStatus.index_state` reporta honestamente `"not_indexed"` sin fabricar estado. |
| **IV. Mutaciones Seguras, No Destructivas y con Preview + Aprobación** *(NON-NEGOTIABLE)* | PASS | PASS | Etapa 0 es estrictamente de solo lectura sobre el repositorio Git (`open_repo` solo escribe `repo-meta.json` aislado en `app_data_dir`). No existen comandos de mutación del working tree ni commits. |
| **V. Interfaces Consistentes, Contratos Tipados y UX de Alta Densidad** | PASS | PASS | `CORE_API_VERSION = "0.1.0"`, errores `CoreError` tipados serializables a JSON sin `panic`, rutas internas relativas con `/`, timestamps UTC ISO-8601 (`Z`), CLI con `--repo`, `--json`, `--verbose`, `NO_COLOR`, separación `stdout`/`stderr`, códigos `0/1/2/10` y textos de usuario en español. |
| **VI. Privacidad, Gestión de Secretos y Side-Channel Multimedia** | PASS | PASS | Operación 100% local sin red ni secretos; `.agents/` y `.env` permanecen excluidos en `.gitignore`; sin side-channel multimedia en esta etapa. |
| **VII. Testing Determinista con Repositorios Reales y Contratos Verificados** *(NON-NEGOTIABLE)* | PASS | PASS | Pirámide completa planificada: unit tests, integración real con `git2` en disco temporal sin mockear `libgit2`, tests de contrato API/JSON, tests CLI (`stdout`/`stderr`/exit codes/`NO_COLOR`) y generador determinista `fixtures/repos/simple-linear` offline. |
| **Idioma, Higiene GitFlow y Compuertas** | PASS | PASS | Código/APIs/comentarios técnicos en inglés; mensajes de usuario y docs en español; `README.md` incluido en alcance de actualización; branch `feature/001-monorepo-core-cli-foundation` (o rama dedicada desde base) verificada antes de implementar. |

**Resultado del Gate**: **APROBADO SIN VIOLACIONES** (`Complexity Tracking` vacío — no se requieren justificaciones de excepción).

---

## Project Structure

### Documentation (this feature)

```text
specs/001-monorepo-core-cli-foundation/
├── spec.md                              # Especificación aprobada (Etapa 0)
├── plan.md                              # Este archivo (/speckit-plan)
├── research.md                          # Investigación técnica y decisiones (Phase 0)
├── data-model.md                        # Entidades de dominio y errores (Phase 1)
├── quickstart.md                        # Guía ejecutable de validación y smoke test (Phase 1)
├── checklists/
│   └── requirements.md                  # Checklist de calidad del spec
└── contracts/
    ├── core-api.md                      # Contrato Rust/IPC de gittracer-core
    ├── cli-contract.md                  # Contrato de comandos, flags, JSON y exit codes CLI
    └── fixture-simple-linear.md         # Contrato del fixture determinista simple-linear
```

### Source Code (repository root)

```text
GitTracer/
├── Cargo.toml                           # Workspace Cargo raíz (members = ["crates/gittracer-core", "crates/gittracer-cli"])
├── Cargo.lock                           # Lockfile determinista del workspace Rust
├── rustfmt.toml                         # Configuración estándar de formato para CI local
├── .gitignore                           # Excluir fixtures/repos/simple-linear/ (contenido .git anidado), manteniendo scripts/manifiestos
├── README.md                            # Actualizado con comandos reales Cargo, CLI Etapa 0 y fixture simple-linear
├── .github/
│   └── workflows/
│       └── ci.yml                       # Pipeline CI reproducible (fmt, clippy, test, build) espejo de CI local
├── scripts/
│   └── ci-local.ps1                     # Script de verificación CI local unificada (fmt + clippy + test + release build)
├── crates/
│   ├── gittracer-core/
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs                   # Exportaciones públicas: CORE_API_VERSION, open_repo, repo_status, tipos y errores
│   │   │   ├── version.rs               # Constante SemVer CORE_API_VERSION y struct FeatureFlags (post-MVP off)
│   │   │   ├── error.rs                 # Enum CoreError (thiserror + Serialize) y ErrorEnvelope JSON en español/inglés
│   │   │   ├── normalize.rs             # Normalización de rutas (POSIX '/', strip verbatim Windows), slug + SHA-256 repo_id
│   │   │   ├── time_utc.rs              # Formateo puro UTC ISO-8601 (YYYY-MM-DDTHH:MM:SSZ) sin dependencias pesadas
│   │   │   ├── data_dir.rs              # Resolución GITTRACER_DATA_DIR / SO, lectura/escritura atómica de repo-meta.json
│   │   │   ├── model.rs                 # RepoHandle, RepoStatus, HeadCommit, WorktreeSummary, WorktreeEntry, IndexState
│   │   │   └── repo.rs                  # Descubrimiento y lectura git2 sin shell-out (open_repo, repo_status, edge cases)
│   │   └── tests/
│   │       ├── support/
│   │       │   └── mod.rs               # Builder determinista en disco temporal vía git2 (espejo de simple-linear + fixtures de borde)
│   │       ├── contract_core_api.rs     # Contratos SemVer, FeatureFlags=false, ErrorEnvelope JSON, invariantes UTC/rutas
│   │       └── integration_repo.rs      # Pruebas reales con git2: simple-linear, subdirs, symlinks, worktrees, unborn, bare, permisos
│   └── gittracer-cli/
│       ├── Cargo.toml
│       ├── src/
│       │   ├── main.rs                  # Punto de entrada: clap try_parse, normalización exit code 1, dispatch y salida
│       │   ├── cli.rs                   # Definición clap v4 (open [path], status, flags globales --repo/--json/--verbose)
│       │   ├── output.rs                # Renderizado humano español, JSON estable, detección TTY + NO_COLOR, stdout vs stderr
│       │   └── exit_codes.rs            # Mapeo estable CoreError / uso CLI -> 0 / 1 / 2 / 10
│       └── tests/
│           └── cli_contract.rs          # Tests de proceso real: open, status, --json, --verbose, NO_COLOR, stdout/stderr, codes 0/1/2/10
└── fixtures/
    └── repos/
        ├── README.md                    # Documentación de fixtures y comando de regeneración determinista
        ├── generate_simple_linear.py    # Generador determinista offline de fixtures/repos/simple-linear/
        └── simple-linear.manifest.json  # Hashes SHA-1 esperados, mensajes y timestamps UTC para validación cruzada
```

**Structure Decision**: Se adopta la estructura multi-crate definida en `constitution.md`, `development-plan.md` y `gittracer-architecture/SKILL.md`, activando únicamente los módulos correspondientes a Etapa 0 (`crates/gittracer-core`, `crates/gittracer-cli`, `fixtures/repos/`, scripts/CI local) sin crear esqueletos vacíos prematuros de Tauri (`crates/gittracer-tauri`), Svelte (`apps/desktop`) ni Agent/MCP (`agent/`), que pertenecen a Etapas 5–6.

---

## Architecture & Implementation Design Notes

### 1. Flujo de Dependencias y Frontera IPC/JSON
- `gittracer-cli` únicamente importa símbolos públicos desde `gittracer_core` (`open_repo`, `repo_status`, `CORE_API_VERSION`, `CoreError`, `ErrorEnvelope`, `FeatureFlags`, `RepoHandle`, `RepoStatus`).
- Todas las estructuras de retorno y error del Core derivan `Serialize` / `Deserialize` con nombres de campo en `snake_case` inglés, `api_version` explícita y ordenamiento determinista de colecciones (`entries` ordenado por `(path, status)`).
- La mensajería orientada al usuario final (mensajes descriptivos dentro de `CoreError` / `ErrorEnvelope.error.message` y salida humana de CLI) se redacta en **español**; códigos de error (`RepoNotFound`, `InvalidPath`, etc.), identificadores Rust, nombres de comandos/flags y claves JSON permanecen en **inglés**.

### 2. Descubrimiento Git (`git2`) y Casos Borde en `repo.rs`
1. **Pre-validación de ruta** (`validate_target_dir`):
   - Rechaza cadena vacía o ruta inexistente (incluyendo symlinks rotos detectados con `std::fs::metadata` / `symlink_metadata`) con `CoreError::InvalidPath` (exit `1`).
   - Verifica `is_dir()`; si apunta a archivo regular retorna `CoreError::InvalidPath` (exit `1`).
   - Canonicaliza la ruta de entrada (`normalize_host_path`) y verifica accesibilidad básica (mapeando `PermissionDenied` a código `10`).
2. **Descubrimiento ascendente**:
   - Invoca `git2::Repository::discover(&canonical_input)`.
   - Mapea `ErrorCode::NotFound` a `CoreError::RepoNotFound` (exit `2`); cualquier error de permisos del SO durante el recorrido se traduce a `CoreError::PermissionDenied` (exit `10`), y fallos internos de `libgit2` a `CoreError::GitError` (exit `10`).
3. **Rechazo explícito de repositorios `bare`**:
   - Si `repo.is_bare()` o `repo.workdir().is_none()`, retorna `CoreError::BareRepositoryUnsupported` (exit `2`) antes de tocar `app_data_dir`.
4. **Resolución de `canonical_root`, `git_dir`, `is_worktree` y `repo_id`**:
   - Canonicaliza `repo.workdir()` y `repo.path()`, retirando prefijos verbatim Windows (`\\?\`).
   - Lee `repo.is_worktree()` para distinguir checkouts principales vs linked worktrees.
   - Calcula `repo_id = format!("{slug}-{sha256_12}")` sobre la representación POSIX normalizada de `canonical_root` para que raíz, subdirectorios y symlinks produzcan exactamente el mismo `repo_id`.
5. **Lectura de `HEAD` y `WorktreeSummary` (`repo_status`)**:
   - `repo.head()` maneja `ErrorCode::UnbornBranch`: lee `repo.find_reference("HEAD")?.symbolic_target()` (eliminando prefijo `refs/heads/` si aplica) para reportar `is_unborn: true`, `head_branch: Some(...)`, `is_detached: false`, `head_commit: None`.
   - Si `HEAD` existe y apunta a un commit, extrae `hash` (40 hex), `short_hash` (7 hex), `commit_time_utc` (desde `commit.time().seconds()`), `is_detached = repo.head_detached()?` y `head_branch`.
   - Escanea el working tree con `StatusOptions` (`StatusShow::IndexAndWorkdir`, `include_untracked(true)`, `recurse_untracked_dirs(true)`, `exclude_submodules(true)`) evitando recursión en submódulos, normalizando cada ruta a POSIX `/` relativa a `canonical_root` y ordenando `entries` lexicográficamente.
   - Determina `workspace_initialized` únicamente comprobando si `<data_dir>/repo-meta.json` existe y es JSON válido sin crear directorios ni archivos.

### 3. Aislamiento Local Atómico (`data_dir.rs`)
- `resolve_app_data_dir()` lee `GITTRACER_DATA_DIR` (si presente y no vacío tras trim); si no, `dirs::data_local_dir().map(|d| d.join("gittracer"))`.
- En `open_repo`:
  - Crea `<app_data_dir>/repos/<repo_id>` únicamente si no existía (`track_created_dir` para limpiar el directorio vacío recién creado si falla la escritura subsiguiente por `PermissionDenied` o `IoError`).
  - Lee `repo-meta.json` si ya existe y es válido para conservar `created_at_utc`; actualiza `last_opened_at_utc` y `core_api_version`.
  - Escribe a un archivo temporal único dentro de `<data_dir>` y realiza `std::fs::rename` atómico sobre `repo-meta.json`.

### 4. Manejo de Argumentos, `NO_COLOR` y Canales CLI (`gittracer-cli`)
- `Cli::try_parse()` intercepta errores de `clap`:
  - `DisplayHelp` / `DisplayVersion` → escribe en `stdout` y termina con `0`.
  - Cualquier otro `clap::Error` → detecta si `--json` estuvo presente en `env::args_os()`; emite texto en español (o `ErrorEnvelope` con `code: "CliUsageError"` en `--json`) por **`stderr`** y sale con **`1`** (nunca `2`).
- En `gittracer open [path]`: si se proporcionan tanto `[path]` posicional como `--repo <path>` con rutas no equivalentes, rechaza con `CliUsageError` por `stderr` y código **`1`**.
- `NO_COLOR`: si `std::env::var_os("NO_COLOR")` existe y no es vacío, deshabilita toda secuencia ANSI; en caso contrario, solo aplica estilos ANSI mínimos cuando el stream destino (`stdout` o `stderr`) cumple `IsTerminal::is_terminal()`.

---

## Pre-Implementation GitFlow & Delivery Gates

1. **Rama Feature GitFlow**: Antes de iniciar la fase de implementación (`/speckit-implement`), crear y cambiar a la rama `feature/001-monorepo-core-cli-foundation` desde la rama base activa del repositorio (verificando árbol de trabajo limpio).
2. **Commits Atómicos Verificados**: Dividir la implementación en bloques lógicos verificables (`chore/workspace`, `feat(core)`, `feat(cli)`, `test(fixtures)/ci/docs`), ejecutando `cargo fmt --check`, `cargo clippy` y `cargo test` antes de cada `git commit` local (sin `git push` automático).
3. **Verificación de Cierre de Etapa 0**: Completar los pasos de [quickstart.md](./quickstart.md), incluido el build `--release` y smoke test real con el binario compilado sobre `fixtures/repos/simple-linear` antes de habilitar `SPEC-002`.

---

## Complexity Tracking

> Sin violaciones detectadas en el Constitution Check (no se requiere justificación de excepciones).
