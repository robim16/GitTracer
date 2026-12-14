# Research & Architectural Decisions: SPEC-001

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-13

---

## 1. Entorno Verificado y Toolchain Local

Verificación directa sobre el entorno de desarrollo anfitrión (`x86_64-pc-windows-msvc`):
- **Compilador y Gestor Rust**: `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1`
- **Calidad y Formato**: `clippy 0.1.100`, `rustfmt 1.11.0-stable`
- **Build Nativo Windows**: `cmake.exe` presente en `PATH` y Visual Studio Installer (`vswhere.exe`) disponible para compilar `libgit2` nativo con MSVC
- **Herramientas auxiliares**: `Python 3.12.3` (scripts de Spec Kit y generador de fixtures), `git 2.40.0.windows.1`

---

## 2. Decisiones Técnicas y Alternativas Evaluadas

### D1. Integración Git vía `git2` (`libgit2`) sin transporte de red ni shell-out
- **Decision**: Incorporar `git2 = { version = "0.21", default-features = false, features = ["vendored-libgit2"] }` únicamente en `crates/gittracer-core`.
- **Rationale**:
  - Cumple el Principio II de la Constitución: cero shell-out al binario `git` en `open_repo` y `repo_status`.
  - Al desactivar las features por defecto (`default-features = false`), se excluyen dependencias pesadas de red (`https`, `ssh`, `libssh2-sys`, `openssl-sys`), minimizando superficie de compilación y respetando `guardrails.md`.
  - `vendored-libgit2` compila `libgit2` estáticamente desde fuente C incluida, garantizando portabilidad en Windows/macOS/Linux sin exigir `libgit2` preinstalado en el sistema.
- **Alternatives considered**:
  - `git2` con features por defecto: descartado por arrastrar OpenSSL/SSH innecesarios en operaciones locales.
  - Enlace dinámico a `libgit2` del sistema: descartado por fragilidad de instalación en Windows.
  - `gix` (`gitoxide`): descartado porque la Constitución y skills establecen `git2` (`libgit2`) como motor obligatorio del proyecto.

### D2. Normalización de Rutas en Windows (`\\?\`) y Separadores POSIX
- **Decision**: Implementar un módulo puro de normalización en `gittracer-core` sin dependencias externas:
  - Las rutas de **frontera del sistema anfitrión** (`canonical_root`, `git_dir`, `data_dir`) se canonicalizan con `std::fs::canonicalize` y, en Windows, convierten el prefijo verbatim `\\?\C:\...` a `C:\...` (y `\\?\UNC\server\share` a `\\server\share`) antes de exponerse y calcular el hash `repo_id`.
  - Las rutas **internas del repositorio** (`WorktreeEntry.path`) se calculan relativas a `canonical_root`, uniendo componentes normales con `/` en cualquier sistema operativo y rechazando componentes `..` o prefijos `./`.
- **Rationale**: Garantiza que tanto `canonical_root` como el hash `repo_id` sean 100% idénticos entre invocaciones desde raíz, subdirectorios anidados o symlinks, y evita incompatibilidades visuales o de `libgit2` con rutas verbatim `\\?\` en Windows.
- **Alternatives considered**:
  - Crate externo `dunce`: innecesario para una transformación acotada de ~15 líneas con tests unitarios propios.
  - Conservar `\\?\`: genera salidas confusas en CLI y diferencias de formato frente a `Repository::workdir()`.

### D3. Resolución del Directorio de Datos Local y Aislamiento Determinista
- **Decision**:
  - Prioridad de resolución de `app_data_dir`: `GITTRACER_DATA_DIR` (si existe y no está vacío) → `dirs::data_local_dir()` + `gittracer`.
  - Subdirectorio por repositorio: `<app_data_dir>/repos/<repo_id>/`, con `repo_id = "<slug>-<sha256_12>"` usando `sha2` sobre la ruta canónica UTF-8 normalizada (con `/` unificado internamente al calcular el hash para consistencia cross-platform).
  - Persistencia en Etapa 0: escritura atómica (archivo temporal en el mismo directorio + `rename`) de `repo-meta.json` únicamente durante `open_repo` / `gittracer open`.
- **Rationale**: `dirs` es una librería mínima estándar para resolver carpetas nativas del SO (`LOCALAPPDATA`, `XDG_DATA_HOME`, `Application Support`), `sha2` provee hashing determinista libre de colisiones prácticas, y la escritura atómica evita dejar metadatos corruptos o carpetas huérfanas ante `PermissionDenied`.
- **Alternatives considered**:
  - Variables de entorno puras (`LOCALAPPDATA` / `HOME`): menos resiliente en subprocesos Windows sin entorno completo que `SHGetKnownFolderPath` vía `dirs`.
  - Guardar metadatos dentro de `.git/gittracer/`: prohibido explícitamente por la Constitución (Principio II).

### D4. Formateo de Marcas Temporales UTC (`YYYY-MM-DDTHH:MM:SSZ`)
- **Decision**: Implementar un formateador puro en `std` (`time_utc`) mediante aritmética de calendario Unix Epoch sobre `i64` (algoritmo civil desde días) para formatear `SystemTime` y `git2::Time::seconds()` a ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`).
- **Rationale**: Etapa 0 solo requiere serialización UTC determinista (sin parseo de fechas humanas, que entra en `SPEC-005`/`SPEC-006`). Evita introducir `chrono` o `time` prematuramente y soporta commits con timestamps previos a 1970 sin `panic`.
- **Alternatives considered**:
  - `chrono` o `time`: útiles cuando se requiera parseo de filtros de fecha (`--to <date>`), pero innecesarios en Etapa 0.

### D5. CLI `clap` v4, Normalización de Exit Codes (`0/1/2/10`) y `NO_COLOR`
- **Decision**:
  - Definir la CLI con `clap` v4 (`derive`) usando `Cli::try_parse()` en lugar de `Cli::parse()`.
  - Mapear `ErrorKind::DisplayHelp` y `ErrorKind::DisplayVersion` a `stdout` con exit code `0`.
  - Mapear cualquier otro error de parseo/validación de `clap` (así como conflictos `[path]` vs `--repo` y `CoreError::InvalidPath`) a `stderr` con exit code **`1`**, respetando `--json` si fue solicitado en los argumentos.
  - Detectar TTY usando `std::io::IsTerminal` (nativo en Rust std desde 1.70) y verificar `NO_COLOR` no vacío para emitir secuencias ANSI solo cuando corresponde.
- **Rationale**: Por defecto `clap` retorna código `2` en errores de uso, lo que entraría en conflicto con el contrato `gittracer-cli` (`1 = uso/validación`, `2 = RepoNotFound / BareRepositoryUnsupported`, `10 = GitError / PermissionDenied / IoError`).
- **Alternatives considered**:
  - `Cli::parse()` directo: impide retornar código `1` y emitir errores `--json` estructurados en fallos de sintaxis CLI.
  - Crates `colored` / `owo-colors` / `is-terminal`: redundantes frente a `std::io::IsTerminal` y formateo ANSI mínimo controlado.

### D6. Casos Borde `git2`: Descubrimiento, `bare`, `worktrees`, `unborn HEAD` y Submódulos
- **Decision**:
  - Validar la existencia física de la ruta y que sea directorio antes de llamar a `Repository::discover`.
  - Rechazar `repo.is_bare() == true` con `CoreError::BareRepositoryUnsupported` antes de crear cualquier directorio en `app_data_dir`.
  - Aceptar linked worktrees (`repo.is_worktree() == true`), derivando `canonical_root` y `repo_id` desde su propio working tree (`repo.workdir()`).
  - Manejar `ErrorCode::UnbornBranch` en `repo.head()` consultando la referencia simbólica `HEAD` (`repo.find_reference("HEAD")?.symbolic_target()`) para extraer el nombre de la rama inicial sin error y reportar `is_unborn: true`, `head_commit: None`.
  - Configurar `StatusOptions` con `StatusShow::IndexAndWorkdir`, `include_untracked(true)`, `recurse_untracked_dirs(true)` y `exclude_submodules(true)` para no descender a submódulos en Etapa 0.
- **Rationale**: Garantiza paridad de comportamiento en los 8 casos borde definidos en `spec.md` sin invocar al binario `git` y sin `panic`.
- **Alternatives considered**:
  - `Repository::open` sin `discover`: fallaría al ejecutarse desde subdirectorios anidados.
  - Aceptar repositorios `bare`: incompatible con el resumen de working tree y la normalización relativa de archivos del modelo MVP.

### D7. Estrategia para el Fixture Determinista `fixtures/repos/simple-linear`
- **Decision**:
  - Proveer un generador determinista (`fixtures/repos/generate_simple_linear.py`) versionado en Git que crea `fixtures/repos/simple-linear` con 3 commits lineales deterministas (autor, committer, email y timestamps UTC fijos sobre `README.md`), produciendo hashes de commit invariantes entre ejecuciones.
  - Excluir los directorios materializados con `.git` interno (`fixtures/repos/simple-linear/`) en `.gitignore` raíz (manteniendo rastreados el generador, manifiesto de hashes esperados y documentación en `fixtures/repos/`), de modo que el repositorio padre `GitTracer` nunca genere advertencias de "embedded git repository" al hacer commits.
  - Además, los tests de integración Rust en `crates/gittracer-core` y `crates/gittracer-cli` construyen o reutilizan el mismo fixture determinista vía `git2` en disco temporal (sin mockear `libgit2`), garantizando que `cargo test` funcione offline en cualquier checkout limpio incluso sin ejecutar scripts previos, y validan que los hashes coincidan con los del generador `simple-linear`.
- **Rationale**: Un directorio `.git` anidado dentro de un repo rastreado por Git no puede commitearse como archivos normales sin convertirlo en submódulo/gitlink roto. Separar el script generador determinista + helper `git2` en disco temporal + materialización ignorada en `fixtures/repos/simple-linear/` mantiene el repo principal limpio y asegura determinismo del 100% tanto en CI automática como en pruebas manuales de CLI.
- **Alternatives considered**:
  - Commitear `.git` renombrado (`.gitted`): requeriría lógica ad-hoc de renombrado para usarlo desde CLI.
  - Submódulo Git separado: obligaría a mantener otro repo remoto/local acoplado.

---

## 3. Resumen de Dependencias Cargo Propuestas (Etapa 0)

| Crate | Destino | Justificación |
|---|---|---|
| `git2` (`0.21`, `default-features = false`, `features = ["vendored-libgit2"]`) | `gittracer-core` | Mandato constitucional para acceso local a Git sin shell-out ni red |
| `serde` (`1`, `features = ["derive"]`) + `serde_json` (`1`) | `gittracer-core`, `gittracer-cli` | Serialización IPC/JSON y contrato `--json` |
| `thiserror` (`2`) | `gittracer-core` | Errores tipados ergonómicos sin `panic` |
| `sha2` (`0.10`) | `gittracer-core` | Cálculo determinista del identificador `repo_id` (`<slug>-<sha256_12>`) |
| `dirs` (`6`) | `gittracer-core` | Resolución multiplataforma de `data_local_dir` |
| `clap` (`4`, `features = ["derive"]`) | `gittracer-cli` | Mandato de stack para CLI de primera clase |
| `tempfile` (`3`, `dev-dependencies`) | `gittracer-core`, `gittracer-cli` | Directorios temporales aislados para tests reales con `git2` en disco |

*(Cero dependencias de bases de datos SQLite, embeddings, HTTP, Tokio async runtime o frameworks UI en Etapa 0).*
