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
| Core / Motor Git | **Rust (`edition 2021`, MSRV `1.82`) + `git2 0.21` (`vendored-libgit2`)** | **Etapas 0–4 implementadas** (`open_repo`, `repo_status`, `reindex`, `index_status`, `remove_repo_index`, `file_history`, `commit_summary`, `index_embeddings`, `embedding_status`, `explain_query`, `related_commits`, `preview_restore_file`, `preview_partial_revert`, `apply_restore`, `apply_partial_revert`, `list_modules`, `module_evolution`, `ownership_stats`, `CORE_API_VERSION = "0.4.0"`, sin shell-out ni red) |
| CLI | **Rust + `clap 4.5` + `serde_json 1.0`** | **Etapas 0–4 implementadas** (`gittracer open`, `gittracer status`, `gittracer index [--full] [--no-wait]`, `gittracer history <path> [--no-follow]`, `gittracer explain <query> [...]`, `gittracer module [--list \| <name>] [--from] [--to]`, `gittracer restore <path> --to <date\|commit> [--preview] [--apply] [--preview-id <id>] [--message <texto>] [--create-branch <rama>]`, `gittracer revert-partial <commit> --paths <p1,p2> [...]`, `--repo`, `--json`, `--verbose`, `NO_COLOR`, exit codes `0/1/2/3/10`) |
| Persistencia SQLite | **SQLite (`rusqlite 0.32` `bundled`)** | **Etapas 1–4 completas** (DB aislada `<app_data_dir>/repos/<repo_id>/index.db`, migraciones *forward-only* `v1 -> v2 -> v3 -> v4 -> v5 -> v6`, `file_path_history`, `vector_index_meta`, `embeddings`, `embedding_cache`, `pending_previews`, `module_index_meta`, `modules`, `commit_modules`, `clusters`, `cluster_members`, upserts idempotentes, jobs en background) |
| Contratos / Hashing | `serde 1.0`, `thiserror 2.0`, `sha2 0.10`, `dirs 6.0` | **Etapas 0–2 implementadas** (aislamiento local `<app_data_dir>/repos/<repo_id>/`) |
| Vectores y RAG | `SqliteVectorStore` + `EmbeddingProvider` abstracto (`DeterministicLocalProvider` offline) + motor híbrido | **Etapa 2 completa** (`SPEC-004`–`SPEC-005`) |
| Desktop Shell & UI | **Tauri 2 + Svelte 5 + Tailwind CSS 4 + TypeScript (`strict`)** | **Etapa 5 parte 1 (`SPEC-008`) implementada** (`crates/gittracer-tauri` puro IPC + `apps/desktop`: i18n español sin hardcoding, tema oscuro WCAG AA ≥ 4.5:1, `Repo open`, `IndexProgress` no bloqueante, banner `stale` no modal, `EvolutionTimeline` archivo/módulo con renames, `DiffPane` unified/side-by-side con truncamiento, atajos `?`/`Esc`/`j`/`k`/`v`) |
| Agent & MCP | **TypeScript (`strict`) + servidor MCP local** | Planificado en Etapas 6–7 (`SPEC-010`–`SPEC-012`) |

---

## Estado actual y estructura del repositorio

**Estado actual**: **Etapa 5 parte 1 — Desktop Shell & Evolution Timeline (`SPEC-001` a `SPEC-008`) implementados**.

```text
GitTracer/
├── Cargo.toml                            # Workspace Cargo raíz (gittracer-core + gittracer-cli + gittracer-tauri)
├── Cargo.lock                            # Lockfile determinista del workspace
├── rustfmt.toml                          # Reglas de formato Rust
├── crates/
│   ├── gittracer-core/                   # Núcleo local-first (CORE_API_VERSION, CoreError, git2, workspace local)
│   ├── gittracer-cli/                    # Binario CLI de primera clase (`gittracer`)
│   └── gittracer-tauri/                  # Shell Tauri 2 puro IPC (sin lógica Git ni SQLite)
├── apps/
│   └── desktop/                          # UI Svelte 5 + Tailwind CSS 4 + i18n español + tests Vitest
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

## Pruebas de interfaces (CLI y Core API — Etapas 0–2)

### Comandos CLI disponibles

```powershell
# Opcional: aislar el almacenamiento local de gitTracer fuera del perfil de usuario
$env:GITTRACER_DATA_DIR = "$env:TEMP\gittracer-smoke"

# 1. Consultar estado en modo solo lectura (sin crear carpetas locales si no fue abierto aún)
.\target\release\gittracer.exe status --repo fixtures/repos/merge-commit --json

# 2. Abrir y registrar un repositorio local (inicializa repo-meta.json fuera de .git)
.\target\release\gittracer.exe open fixtures/repos/merge-commit

# 3. Indexar historial completo y embeddings en SQLite local (soporta --full y --no-wait)
.\target\release\gittracer.exe index --repo fixtures/repos/merge-commit --json

# 4. Inspeccionar la evolución de un archivo siguiendo renames (soporta --no-follow y --json)
.\target\release\gittracer.exe history pkg/core/gamma.txt --repo fixtures/repos/with-renames

# 5. Ejecutar consulta causal híbrida basada en evidencia verificable (soporta --path, --author, --from, --to, --limit, --json, --verbose)
.\target\release\gittracer.exe explain "payments calculation" --repo fixtures/repos/merge-commit --verbose
.\target\release\gittracer.exe explain "alpha" --repo fixtures/repos/with-renames --path src/alpha.txt --from 2026-03-01 --to 2026-03-31 --json

# 6. Listar módulos, evolución, ownership y clusters básicos (SPEC-007)
.\target\release\gittracer.exe module --list --repo fixtures/repos/multi-module
.\target\release\gittracer.exe module crates/auth --repo fixtures/repos/multi-module --json

# 7. Previsualizar y aplicar restauración selectiva / partial revert (contrato en dos fases)
.\target\release\gittracer.exe restore pkg/core/gamma.txt --to <commit-o-fecha> --repo <copia-tmp-with-renames> --json
.\target\release\gittracer.exe restore pkg/core/gamma.txt --to <commit-o-fecha> --repo <copia-tmp-with-renames> --apply --preview-id <id> --message "Recuperar versión estable"
.\target\release\gittracer.exe revert-partial <commit> --paths src/clean.txt --repo <copia-tmp-dirty-worktree> --json

# 6. Consultar estado humano en español con diagnóstico extendido y sin color ANSI
$env:NO_COLOR = "1"
.\target\release\gittracer.exe status --repo fixtures/repos/merge-commit --verbose

# 7. Consultar ayuda o versión (incluye CORE_API_VERSION)
.\target\release\gittracer.exe --help
.\target\release\gittracer.exe --version
```

### Códigos de salida estables

| Código | Significado | Canal de salida |
|---|---|---|
| `0` | Ejecución exitosa (incluye `not_found` / `incomplete_index` en `explain`), `--help` o `--version` | Datos en `stdout`, `stderr` vacío (o advertencia `stale`) |
| `1` | Error de uso CLI, `InvalidPath`, `InvalidCommitHash`, `InvalidQuery`, `InvalidDateRange`, `AmbiguousDate`, `StaleIndexRequiresFull` o `IndexJobInProgress` | `stdout` vacío, error en `stderr` |
| `2` | `RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `PathNotFound`, `CommitNotFound`, `IndexJobNotFound` o `VectorIndexIncompatible` | `stdout` vacío, error en `stderr` |
| `3` | `PreviewRequired`, `DirtyWorktree` (en `apply_*`), `PreviewExpired` o `ApplyRejected` | `stderr` (y preview en `stdout` cuando falta `--preview-id`) |
| `10` | `IndexCorrupted`, `UnsupportedSchemaVersion`, `EmbeddingProviderError`, `VectorStoreError`, `PermissionDenied`, `IoError` o `GitError` | `stdout` vacío, error en `stderr` |

### Contratos públicos de `gittracer-core`

- `CORE_API_VERSION = "0.4.0"` (SemVer) y `FeatureFlags` post-MVP (`multimedia`, `ci_diagnostics`, `operator_mode` en `false` por defecto).
- `open_repo(path: &Path) -> Result<RepoHandle, CoreError>`
- `repo_status(path: &Path) -> Result<RepoStatus, CoreError>`
- `reindex(path: &Path, mode: IndexMode) -> Result<IndexJobHandle, CoreError>` (ejecución no bloqueante en segundo plano)
- `index_status(path: &Path) -> Result<IndexStatus, CoreError>` (solo lectura, detecta `indexed` / `behind` / `stale`)
- `file_history(repo_path: &Path, file_path: &str, follow_renames: bool) -> Result<FileHistoryResult, CoreError>` (solo lectura, sigue renames y reporta `is_stale`)
- `commit_summary(repo_path: &Path, commit_hash: &str) -> Result<CommitSummary, CoreError>` (solo lectura, acepta hash completo o prefijo único `7..=40`)
- `index_embeddings(repo_path: &Path, provider: &dyn EmbeddingProvider, rebuild: bool) -> Result<EmbeddingStats, CoreError>`
- `embedding_status(repo_path: &Path) -> Result<VectorIndexStatus, CoreError>`
- `explain_query(repo_path: &Path, natural_language: &str, filters: Option<&RetrievalFilters>) -> Result<RetrievalResult, CoreError>` (y `explain_query_with_provider`)
- `related_commits(repo_path: &Path, target: &RelatedTarget, limit: Option<usize>) -> Result<Vec<RelatedCommit>, CoreError>` (y `related_commits_with_provider`)
- `get_index_job(path: &Path, job_id: &str) -> Result<IndexJobInfo, CoreError>` y `wait_for_index_job(...)`
- `remove_repo_index(path: &Path) -> Result<RemoveRepoIndexResult, CoreError>` (limpieza aislada en `<app_data_dir>/repos/<repo_id>/`)
- `list_modules(repo_path: &Path) -> Result<Vec<ModuleSummary>, CoreError>` (ADR-03: reglas explícitas `modules.json` + fallback heurístico `root`/2.º nivel/1.er nivel)
- `module_evolution(repo_path: &Path, module_name: &str, from: Option<&str>, to: Option<&str>) -> Result<ModuleEvolution, CoreError>` (incluye `cross_module`, `touched_modules` y clusters deterministas)
- `list_indexed_files(repo_path: &Path) -> Result<Vec<IndexedFileSummary>, CoreError>` (solo lectura, lista archivos indexados para selectores de UI)
- `commit_diff(repo_path: &Path, commit_hash: &str) -> Result<CommitDiff, CoreError>` (solo lectura, diff estructurado con hunks y renames vía `git2`)
- `ownership_stats(repo_path: &Path, target: OwnershipTarget, from: Option<&str>, to: Option<&str>) -> Result<OwnershipSummary, CoreError>` (por módulo o ruta siguiendo renames)
- Garantías: cero `panic` en fronteras públicas, cero shell-out a `git`, cero LLMs externos en el Core, cero `VACUUM`/`ANALYZE` en apertura, migraciones *forward-only* (`v1 -> v2 -> v3 -> v4 -> v5 -> v6`), rutas internas normalizadas con `/` relativas al repo y fechas UTC ISO-8601 (`...Z`).

### Aplicación Desktop (Tauri 2 + Svelte 5 — `SPEC-008`)

Requisitos adicionales: **Node.js 22+**, **npm 10+** y **WebView2 Runtime** en Windows.

```powershell
# Desarrollo y verificación frontend
cd apps/desktop
npm install
npm run check
npm test
npm run build

# Ejecutar shell desktop en modo desarrollo
cd crates/gittracer-tauri
..\..\apps\desktop\node_modules\.bin\tauri.cmd dev

# Generar instalador Windows NSIS en target/release/bundle/nsis/
..\..\apps\desktop\node_modules\.bin\tauri.cmd build --bundles nsis
```

Atajos de teclado principales en la app desktop: `?` (ayuda), `Esc` (cerrar modal/aviso), `j`/`↓` y `k`/`↑` (navegar `EvolutionTimeline`), `v` (alternar `unified` / `side-by-side` en `DiffPane`), `Tab`/`Shift+Tab` (foco entre controles y paneles).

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

- **`merge-commit` (`SPEC-002`)**:
  - Generador: [generate_merge_commit.py](fixtures/repos/generate_merge_commit.py)
  - Manifiesto SHA-1 / UTC esperado: [merge-commit.manifest.json](fixtures/repos/merge-commit.manifest.json)
  - Autoría fija del fixture: `GitTracer Fixture <fixture@gittracer.dev>`, rama `main` + `feature/payments` fusionada con `--no-ff`, 6 commits (`2026-02-01T10:00:00Z` → `2026-02-06T10:00:00Z`, `HEAD = 09626bf242b45b886374d7a8973c544d33fa3c8a`), archivos `README.md`, `src/core.txt`, `src/payments.txt`.
  - Regenerar y verificar determinismo:

```powershell
python fixtures/repos/generate_merge_commit.py --verify
```

- **`with-renames` (`SPEC-003`)**:
  - Generador: [generate_with_renames.py](fixtures/repos/generate_with_renames.py)
  - Manifiesto SHA-1 / UTC esperado: [with-renames.manifest.json](fixtures/repos/with-renames.manifest.json)
  - Autoría fija del fixture: `GitTracer Fixture <fixture@gittracer.dev>`, rama `main`, 8 commits (`2026-03-01T10:00:00Z` → `2026-03-08T10:00:00Z`, `HEAD = adf4bd62e7c8703058f520e944afe618aa42349a`), cadena de renames `src/alpha.txt` → `lib/beta.txt` → `pkg/core/gamma.txt`, delete+recreate (`ephemeral/notes.txt`) y copia sin rename (`orig/template.txt` → `copy/template_copy.txt`).
  - Regenerar y verificar determinismo:

```powershell
python fixtures/repos/generate_with_renames.py --verify
```

- **`dirty-worktree` (`SPEC-006`)**:
  - Generador: [generate_dirty_worktree.py](fixtures/repos/generate_dirty_worktree.py)
  - Manifiesto SHA-1 / UTC esperado: [dirty-worktree.manifest.json](fixtures/repos/dirty-worktree.manifest.json)
  - Autoría fija del fixture: `GitTracer Fixture <fixture@gittracer.dev>`, rama `main`, 3 commits (`2026-04-01T10:00:00Z` → `2026-04-03T10:00:00Z`, `HEAD = a1c4ad3b4eff1373e0dad4a769e648f43cba41e5`), working tree sucio determinista (`src/tracked_dirty.txt` modificado sin stagear, `src/staged_file.txt` staged, `untracked_note.txt` sin rastrear) junto a archivos limpios (`src/clean.txt`, `src/extra.txt`, `tests/clean_test.txt`).
  - Regenerar y verificar determinismo:

```powershell
python fixtures/repos/generate_dirty_worktree.py --verify
```

- **`multi-module` (`SPEC-007`)**:
  - Generador: [generate_multi_module.py](fixtures/repos/generate_multi_module.py)
  - Manifiesto SHA-1 / UTC esperado: [multi-module.manifest.json](fixtures/repos/multi-module.manifest.json)
  - 10 commits sobre `main` cubriendo módulo reservado `root` (`README.md`, `Cargo.toml`), módulos de segundo nivel (`crates/auth`, `crates/billing`), módulo de primer nivel (`docs`), commits *cross-module*, rename inter-módulo (`crates/auth/src/tokens.rs` → `crates/billing/src/tokens.rs`), normalización de email (`alice@gittracer.dev` / `Alice@GitTracer.dev`), separación de emails distintos del mismo autor (`alice.alt@external.dev`) y ráfagas deterministas para clustering básico.
  - Regenerar y verificar determinismo:

```powershell
python fixtures/repos/generate_multi_module.py --verify
```

---

## Flujo Spec-Driven Development (SDD)

1. Consultar [constitution.md](.specify/memory/constitution.md), [stages.md](plan/stages.md) y [development-plan.md](plan/development-plan.md).
2. Seleccionar el prompt en [specify-prompts.md](plan/specify-prompts.md) e invocar `/speckit-specify`.
3. Responder la indagación obligatoria sobre **casos borde**, **errores esperados** y **reglas de negocio**.
4. Ejecutar `/speckit-plan` → `/speckit-tasks` → `/speckit-implement` en rama `feature/*` desde `develop`.
