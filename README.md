# gitTracer

Capa agéntica de conocimiento causal y acciones seguras sobre repositorios Git locales (**Pasado, Presente y Futuro** del código).

> **Principio rector**: Los agentes de código escriben. **gitTracer** entiende el repositorio, expone la evolución de archivos y módulos, propone mutaciones y commits contextualizados con evidencia real, y el usuario aprueba antes de aplicar cambios.

---

## Descripción y alcance

gitTracer **no** es un cliente Git genérico con chat ni un automatizador simple de commits. Su diferencial se apoya en:

1. **Knowledge Layer local-first**: lectura e indexación con `git2` (`libgit2`, sin shell-out al binario `git`), seguimiento de linaje/renames (`file_id`), evolución de módulos y recuperación híbrida (RAG causal + filtros estructurales).
2. **Mutaciones seguras (`preview` → `apply`)**: regresión selectiva (`restore`) y `partial_revert` no destructivos por defecto, con revalidación vía `git2` y aprobación humana.
3. **Interfaces paritarias**: Core en Rust consumido unidireccionalmente por CLI (`clap`), UI Desktop (`Tauri 2 + Svelte 5`, Etapas futuras) y servidor MCP local (`read-only` y sugerencia primero; escritura controlada tras aprobación).

---

## Tech Stack

| Capa | Tecnología / Versión | Estado |
|---|---|---|
| Core / Motor Git | **Rust (`edition 2021`, MSRV `1.82`) + `git2 0.21` (`vendored-libgit2`)** | **Etapa 0 implementada** (`open_repo`, `repo_status`, `CORE_API_VERSION = "0.1.0"`, sin shell-out ni red) |
| CLI | **Rust + `clap 4.5` + `serde_json 1.0`** | **Etapa 0 implementada** (`gittracer open`, `gittracer status`, `--repo`, `--json`, `--verbose`, `NO_COLOR`, exit codes `0/1/2/10`) |
| Contratos / Hashing | `serde 1.0`, `thiserror 2.0`, `sha2 0.10`, `dirs 6.0` | **Etapa 0 implementada** (aislamiento local `<app_data_dir>/repos/<repo_id>/repo-meta.json`) |
| Persistencia SQLite y RAG | SQLite + `VectorStore` (`sqlite-vec` o `LanceDB` vía ADR-01) | Planificado en Etapas 1–2 (`SPEC-002`–`SPEC-005`) |
| Desktop Shell & UI | **Tauri 2 + Svelte 5 + Tailwind CSS** | Planificado en Etapa 5 (`SPEC-008`–`SPEC-009`) |
| Agent & MCP | **TypeScript (`strict`) + servidor MCP local** | Planificado en Etapas 6–7 (`SPEC-010`–`SPEC-012`) |

---

## Estado actual y estructura del repositorio

**Estado actual**: **Etapa 0 — Cimientos (`SPEC-001`) implementada**.

```text
GitTracer/
├── Cargo.toml                            # Workspace Cargo raíz (gittracer-core + gittracer-cli)
├── Cargo.lock                            # Lockfile determinista del workspace
├── rustfmt.toml                          # Reglas de formato Rust
├── crates/
│   ├── gittracer-core/                   # Núcleo local-first (CORE_API_VERSION, CoreError, git2, workspace local)
│   └── gittracer-cli/                    # Binario CLI de primera clase (`gittracer`)
├── fixtures/
│   └── repos/                            # Generadores deterministas y manifiestos (materialización ignorada en .gitignore)
├── scripts/
│   └── ci-local.ps1                      # Compuerta local: fixture + fmt + clippy + test + build --release
├── .github/workflows/ci.yml              # CI reproducible en Ubuntu y Windows
├── plan/                                 # Hoja de ruta (stages.md), plan maestro y prompts /speckit-specify
├── specs/                                # Especificaciones, diseños y tareas (SPEC-001+)
├── .specify/                             # Constitución y plantillas/scripts de Spec Kit
├── .gitignore                            # Excluye .agents/, .env, target/ y fixtures materializados con .git interno
└── .agents/                              # Skills y guardarrailes locales del agente (NO rastreado en Git)
```

---

## Instalación, compilación y ejecución local

### Requisitos previos

- **Rust Toolchain** (`rustc` / `cargo` `1.82+`, probado con `1.100.1`), incluyendo componentes `rustfmt` y `clippy`.
- **Windows (MSVC)**: Visual Studio Build Tools C++ (`Desktop development with C++`) y Windows 10/11 SDK para compilar `vendored-libgit2`.
- **Linux / macOS**: compilador C estándar (`gcc` o `clang`) para `vendored-libgit2`.
- **Python 3.12+**: para ejecutar el generador determinista de fixtures y scripts de Spec Kit.
- **Sin secretos ni red requeridos en Etapa 0**: todas las operaciones Core, CLI y pruebas automatizadas operan 100% offline.

### Compilación y compuerta de CI local

Desde la raíz del repositorio:

```powershell
# Compuerta completa (fixture determinista + fmt + clippy -D warnings + tests + release build)
.\scripts\ci-local.ps1
```

O ejecutando cada comando manualmente:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

*(En entornos sin conexión después del primer `cargo fetch`, puedes añadir `--offline` o `-Offline` en `scripts/ci-local.ps1`).*

---

## Pruebas de interfaces (CLI y Core API — Etapa 0)

### Comandos CLI disponibles

```powershell
# Opcional: aislar el almacenamiento local de gitTracer fuera del perfil de usuario
$env:GITTRACER_DATA_DIR = "$env:TEMP\gittracer-smoke"

# 1. Consultar estado en modo solo lectura (sin crear carpetas locales si no fue abierto aún)
.\target\release\gittracer.exe status --repo fixtures/repos/simple-linear --json

# 2. Abrir y registrar un repositorio local (inicializa repo-meta.json fuera de .git)
.\target\release\gittracer.exe open fixtures/repos/simple-linear

# 3. Consultar estado humano en español con diagnóstico extendido y sin color ANSI
$env:NO_COLOR = "1"
.\target\release\gittracer.exe status --repo fixtures/repos/simple-linear --verbose

# 4. Consultar ayuda o versión (incluye CORE_API_VERSION)
.\target\release\gittracer.exe --help
.\target\release\gittracer.exe --version
```

### Códigos de salida estables

| Código | Significado | Canal de salida |
|---|---|---|
| `0` | Ejecución exitosa, `--help` o `--version` | Datos en `stdout`, `stderr` vacío |
| `1` | Error de uso CLI o `InvalidPath` (ruta vacía, inexistente o archivo regular) | `stdout` vacío, error en `stderr` |
| `2` | `RepoNotFound` o `BareRepositoryUnsupported` | `stdout` vacío, error en `stderr` |
| `3` | *(Reservado para `preview`/`apply` en `SPEC-006`)* | — |
| `10` | `PermissionDenied`, `IoError` o `GitError` | `stdout` vacío, error en `stderr` |

### Contratos públicos de `gittracer-core`

- `CORE_API_VERSION = "0.1.0"` (SemVer) y `FeatureFlags` post-MVP (`multimedia`, `ci_diagnostics`, `operator_mode` en `false` por defecto).
- `open_repo(path: &Path) -> Result<RepoHandle, CoreError>`
- `repo_status(path: &Path) -> Result<RepoStatus, CoreError>`
- Garantías: cero `panic` en fronteras públicas, rutas internas normalizadas con `/` relativas al repo, marcas temporales en UTC ISO-8601 (`...Z`) y errores serializables mediante `ErrorEnvelope`.

---

## Datos y repositorios de prueba (Fixtures)

En `SPEC-001` no existen usuarios ni credenciales preconfiguradas (producto local-first sin autenticación). Para pruebas deterministas sin red externa ni mockear `libgit2`:

- **`simple-linear` (`SPEC-001`)**:
  - Generador: [generate_simple_linear.py](fixtures/repos/generate_simple_linear.py)
  - Manifiesto SHA-1 / UTC esperado: [simple-linear.manifest.json](fixtures/repos/simple-linear.manifest.json)
  - Autoría fija del fixture: `GitTracer Fixture <fixture@gittracer.dev>`, rama `main`, archivo rastreado `notes.txt`, 3 commits lineales (`2026-01-01T10:00:00Z` → `2026-01-03T10:00:00Z`, `HEAD = 323d5699c6ec845edaf005beeb01b4b2cf66ad18`).
  - Regenerar y verificar determinismo:

```powershell
python fixtures/repos/generate_simple_linear.py --verify
```

Fixtures planificados para etapas siguientes: `merge-commit` (`SPEC-002`), `with-renames` (`SPEC-003`), `dirty-worktree` (`SPEC-006`) y `multi-module` (`SPEC-007`).

---

## Flujo Spec-Driven Development (SDD)

1. Consultar [constitution.md](.specify/memory/constitution.md), [stages.md](plan/stages.md) y [development-plan.md](plan/development-plan.md).
2. Seleccionar el prompt en [specify-prompts.md](plan/specify-prompts.md) e invocar `/speckit-specify`.
3. Responder la indagación obligatoria sobre **casos borde**, **errores esperados** y **reglas de negocio**.
4. Ejecutar `/speckit-plan` → `/speckit-tasks` → `/speckit-implement` en rama `feature/*` desde `develop`.
