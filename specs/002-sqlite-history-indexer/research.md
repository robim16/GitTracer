# Technical Research & Decisions: SPEC-002 — Indexador de Historial en SQLite

**Feature**: `002-sqlite-history-indexer` (`Etapa 1 — Indexación básica, parte 1`)  
**Date**: 2026-12-17  
**Precondition**: `SPEC-001` Done (`CORE_API_VERSION = "0.1.0"`, workspace `gittracer-core` + `gittracer-cli`)

---

## 1. Persistencia SQLite embebida en Rust (`rusqlite` bundled)

- **Decision**: Incorporar `rusqlite = { version = "0.32", features = ["bundled"] }` en `crates/gittracer-core/Cargo.toml` (centralizado en `[workspace.dependencies]` del `Cargo.toml` raíz).
- **Rationale**:
  - Compila e integra `libsqlite3` directamente sin depender de bibliotecas dinámicas preinstaladas en Windows/Linux/macOS, alineado con el enfoque `vendored-libgit2` ya validado en `SPEC-001`.
  - Mantiene el motor 100% síncrono, determinista y libre de dependencias pesadas (sin runtime async tipo Tokio, ORM pesados ni drivers de red).
  - Permite control explícito de `PRAGMA foreign_keys = ON`, `PRAGMA busy_timeout = 5000`, `PRAGMA journal_mode = WAL` en conexiones de escritura, apertura estricta en solo lectura (`OpenFlags::SQLITE_OPEN_READ_ONLY`) para consultas de estado y compatibilidad directa futura si `ADR-01` (`SPEC-004`) adopta `sqlite-vec`.
- **Alternatives considered**:
  - `sqlx`: descartado por introducir runtime async y macros orientadas a servidores/PostgreSQL en un motor local-first síncrono.
  - `diesel`: descartado por acoplamiento ORM innecesario frente a DDL explícito, upserts parametrizados y migraciones controladas.

---

## 2. Estrategia de conexión de solo lectura vs escritura y prohibición de `VACUUM`/`ANALYZE`

- **Decision**:
  - La base de datos vive exclusivamente en `<app_data_dir>/repos/<repo_id>/index.db` (jamás dentro de `.git` ni del working tree).
  - `repo_status` e `index_status` abren la base de datos **únicamente** si `index.db` ya existe en disco y siempre con `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`, sin crear directorios ni archivos nuevos cuando el repositorio no está indexado.
  - Ninguna apertura de repositorio (`open_repo`), consulta de estado (`repo_status`, `index_status`) ni apertura rutinaria de SQLite ejecuta `VACUUM` ni `ANALYZE`.
  - Solo el flujo de escritura (`reindex`) abre en lectura-escritura (`SQLITE_OPEN_READ_WRITE | SQLITE_OPEN_CREATE`), activa `PRAGMA foreign_keys = ON`, `PRAGMA busy_timeout = 5000` y `PRAGMA journal_mode = WAL`.
- **Rationale**: Garantiza los invariantes de solo lectura de `SPEC-001` y la regla constitucional contra tareas pesadas de mantenimiento en el hot path de apertura.
- **Alternatives considered**: Abrir `index.db` siempre en modo RW en `status`; rechazado porque crea archivos `.db`/WAL en disco durante comandos de solo lectura.

---

## 3. Migraciones versionadas forward-only y prueba de upgrade desde versión previa

- **Decision**:
  - Implementar un motor de migraciones embebido en `crates/gittracer-core/src/db/migrations.rs` con versión actual `CURRENT_SCHEMA_VERSION = 2` y tabla de auditoría `schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL)` sincronizada atómicamente con `PRAGMA user_version`:
    - **Migración `v1` (`001_initial_core_tables`)**: crea `schema_migrations`, `repositories`, `commits`, `files` (con `file_id` determinista provisional por `(repo_id, current_path)` sin `file_path_history`) y `commit_files` (con `UNIQUE(commit_hash, path_at_commit)`).
    - **Migración `v2` (`002_index_jobs_and_indexes`)**: crea la tabla `index_jobs` e índices de consulta clave (`idx_commits_repo_authored_at`, `idx_files_repo_path`, `idx_commit_files_file_id`, `idx_index_jobs_repo_status`).
  - Al abrir una base existente:
    1. Verificar integridad estructural mínima (`PRAGMA quick_check(1)` y validación de existencia/consistencia de `schema_migrations` vs `user_version`); si falla, retornar `CoreError::IndexCorrupted` sin sobrescribir el archivo.
    2. Si `db_version > CURRENT_SCHEMA_VERSION`, retornar `CoreError::UnsupportedSchemaVersion` sin degradar ni modificar el archivo.
    3. Si `db_version < CURRENT_SCHEMA_VERSION`, aplicar secuencialmente las migraciones pendientes dentro de transacciones *forward-only* (en conexión RW). En consultas de solo lectura (`status`) sobre una DB `v1` válida no migrada aún, informar estado compatible sin mutar el archivo en disco (y solo migrar al abrir para escritura o validar compatibilidad).
- **Rationale**: Dividir el esquema inicial de `SPEC-002` en dos pasos versionados (`v1` núcleo de historial + `v2` jobs e índices) permite que una base recién inicializada alcance exactamente las 5 tablas requeridas (`repositories`, `commits`, `files`, `commit_files`, `index_jobs`) y al mismo tiempo permite que las pruebas automatizadas construyan una base `v1` real con datos previos y verifiquen el upgrade *forward-only* a `v2` sin pérdida de registros.
- **Alternatives considered**: Definir una sola migración `v1` y simular una versión `v0` artificial solo en tests; descartado porque `v1 -> v2` ejercita el motor real de producción sin código especial de prueba.

---

## 4. Recorrido de historial vía `git2` y manejo de merges/raíz/unborn

- **Decision**:
  - **Alcance del walk**: Commits alcanzables desde `HEAD` usando `git2::Revwalk` con `Sort::TOPOLOGICAL | Sort::TIME | Sort::REVERSE` (orden causal desde ancestros hacia `HEAD`).
  - **Repositorio `unborn HEAD`**: `repo.head()` retorna `ErrorCode::UnbornBranch`; en modo `Full` (o primer `index`), la transacción inicializa `repositories` con `last_indexed_commit = NULL`, `0` commits y cierra el job como `completed`. Cuando luego exista un commit inicial, `last_indexed_commit IS NULL` y `HEAD` no unborn se clasifica como `IndexState::Behind`, permitiendo indexarlo incrementalmente.
  - **Incremental vs `stale`**:
    - Si `last_indexed_commit == head_oid`: estado `IndexState::Indexed` (`0` commits por recorrer).
    - Si `repo.find_commit(last_oid)` falla (`NotFound`): `IndexState::Stale` (`StaleReason::LastCommitMissing`, típico tras `git gc --prune`).
    - Si `repo.graph_descendant_of(head_oid, last_oid)` es `true`: `IndexState::Behind`; el walk incremental hace `revwalk.push_head()` y `revwalk.hide(last_oid)`, capturando tanto commits lineales como ramas integradas vía merge nuevo.
    - Si `repo.graph_descendant_of(head_oid, last_oid)` es `false`: `IndexState::Stale` (`StaleReason::HistoryDivergedOrRewritten`, típico tras `amend`, `rebase`, `reset` o cambio a rama divergente).
  - **Extracción de `commit_files`**:
    - `0` padres (commit raíz): `diff_tree_to_tree(None, Some(&commit_tree), ...)` → `add`.
    - `1` padre: `diff_tree_to_tree(Some(&parent0_tree), Some(&commit_tree), ...)`.
    - `>= 2` padres (`is_merge = true`): `diff_tree_to_tree(Some(&parent0_tree), Some(&commit_tree), ...)` contra el primer padre (`parents[0]`), almacenando todos los padres en orden dentro de `parent_hashes_json`.
    - Sin `diff.find_similar(...)` (detección de renames diferida a `SPEC-003`).
- **Rationale**: Usa exclusivamente `libgit2` (`git2`), evita explosión combinatoria en octopus merges, maneja limpiamente `unborn HEAD` y garantiza cero shell-out a `git` en el hot path.

---

## 5. Ejecución en background no bloqueante, atomicidad de jobs y CLI `--no-wait`

- **Decision**:
  - **Coordinación en Core**: Un registro ligero en memoria por proceso (`JobCoordinator` con `OnceLock<Mutex<HashMap<String, ActiveJobEntry>>>`) + estado persistente en `index_jobs` garantiza como máximo un trabajo activo por `repo_id` dentro del proceso, lanzando el worker en `std::thread::Builder::new().name(...)` y retornando `IndexJobHandle { job_id, ... }` en `< 50 ms`.
  - **Atomicidad de `last_indexed_commit`**:
    - El estado `running` y sus actualizaciones de progreso (`processed_commits`, `total_commits`, `progress`) se persisten en `index_jobs`.
    - La escritura de commits, archivos y relaciones en modo `Full` o `Incremental` se ejecuta dentro de una transacción controlada (en `Full`, limpieza de tablas de datos + inserción dentro de la misma transacción SQLite; en `Incremental`, upsert de lote dentro de transacción), actualizando `repositories.last_indexed_commit` y pasando `index_jobs.status` a `completed` **únicamente** al final exitoso. Si ocurre un error o cancelación antes de confirmar, la transacción de datos se revierte (o `last_indexed_commit` permanece intacto) y una transacción breve registra `failed`/`cancelled` en `index_jobs`.
  - **Recuperación de jobs huérfanos**: Si un proceso anterior murió bruscamente dejando una fila `running` en `index_jobs` sin lock de escritura SQLite activo ni worker vivo en el proceso actual, `reindex` marca ese job previo huérfano como `failed` antes de iniciar el nuevo trabajo (y `index_status` lo reporta con honestidad sin bloquear futuras indexaciones).
  - **CLI `gittracer index [--full] [--no-wait]`**:
    - Por defecto (sin `--no-wait`): invoca `reindex` y espera con polling ligero (`get_index_job`) hasta completar/fallar para imprimir el resultado determinista en `stdout`/`stderr` y retornar el exit code exacto.
    - Con `--no-wait`: si la CLI saliera inmediatamente tras `std::thread::spawn`, el sistema operativo mataría el hilo antes de terminar; por ello la CLI lanza un subproceso desacoplado de sí misma (`std::env::current_exe()` con subcomando oculto `--internal-index-worker`, sin invocar al binario externo `git`), espera brevemente a que el job quede registrado como `running` en `index_jobs` y retorna de inmediato `job_id` en `stdout` con exit code `0`.
- **Rationale**: Combina respuesta inmediata `< 50 ms` en `gittracer-core` (ideal para UI Tauri y tests) con comportamiento real no bloqueante incluso en invocaciones CLI `--no-wait` de corta vida, sin añadir Tokio ni `unsafe`.

---

## 6. Identidad determinista de `file_id` (provisional previo a `SPEC-003`) y `CORE_API_VERSION`

- **Decision**:
  - `file_id` provisional en `SPEC-002` se deriva determinísticamente como UUID-hex/hash estable (`sha256_16` o `f-<sha256_16>`) de `"{repo_id}:{normalized_path}"`.
  - Cuando `SPEC-003` implemente renames y `file_path_history`, migrará hacia adelante (`v3`) conservando los `file_id` existentes y fusionando linajes cuando corresponda.
  - `CORE_API_VERSION` pasa de `"0.1.0"` a `"0.2.0"` (incremento `MINOR` retrocompatible en estructura JSON de `RepoHandle`/`RepoStatus`, añadiendo nuevos valores de `IndexState`, nuevas operaciones públicas y nuevas variantes tipadas en `CoreError`).
- **Rationale**: Mantiene determinismo multi-SO en tests y evita colisiones entre archivos homónimos de distintos repositorios.

---

## 7. Fixture determinista `merge-commit`

- **Decision**: Añadir `fixtures/repos/generate_merge_commit.py` y `fixtures/repos/merge-commit.manifest.json`, siguiendo exactamente la convención de `generate_simple_linear.py` (autor fijo `GitTracer Fixture <fixture@gittracer.dev>`, fechas UTC explícitas, `--verify` offline, directorio materializado `fixtures/repos/merge-commit/` excluido por `.gitignore`).
- **Topología**:
  - 6 commits totales en DAG alcanzable desde `main`: 2 lineales iniciales (`main`), 2 en rama `feature/payments`, 1 commit merge `--no-ff` con 2 padres (`is_merge = true`) y 1 commit final post-merge en `main`.
- **Rationale**: Cubre de forma compacta y 100% determinista commits raíz, ramas divergentes, commit merge multipadre, diff respecto al primer padre y commits posteriores al merge.
