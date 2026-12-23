# Research & Design Decisions: SPEC-003 — Detección de Renames y Seguimiento de Linaje

**Spec**: [spec.md](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/specs/003-file-lineage-rename-tracking/spec.md)  
**Date**: 2026-12-22

---

## R1. Versión de migración SQLite real (`v2 → v3`, no `v1 → v2`)

- **Decision**: La migración *forward-only* de `SPEC-003` será **`v2 → v3`** (`003_file_lineage_and_renames`), incrementando `CURRENT_SCHEMA_VERSION` de `2` a `3` en `crates/gittracer-core/src/db/migrations.rs`.
- **Rationale**: Al inspeccionar `crates/gittracer-core/src/db/migrations.rs`, `SPEC-002` ya utiliza `v1` (`001_initial_core_tables`) y `v2` (`002_index_jobs_and_indexes`). Mantener la numeración real evita colisiones y garantiza que la migración sea *forward-only* sobre bases reales creadas por `SPEC-002`.
- **Alternatives considered**: Reescribir `MIGRATION_V2_SQL` (rechazado por violar el principio constitucional de migraciones *forward-only* e inmutabilidad de migraciones históricas).

## R2. Detección de renames con `git2::Diff::find_similar`

- **Decision**: Ejecutar `diff.find_similar(Some(&mut find_opts))` en cada commit durante `extract_commit_files` con:
  - `renames(true)`
  - `copies(false)` (exclusión explícita de copias)
  - `rename_threshold(50)` (`DEFAULT_RENAME_THRESHOLD = 50`)
  - `renames_from_rewrites(true)` (requerido para detectar intercambios simultáneos `A ↔ B` en el mismo commit conforme al Caso Borde #5 de `spec.md`)
- **Rationale**: `libgit2` (`git2`) es obligatorio por la Constitución (prohibido shell-out a `git`). Con `copies(false)` y `rename_threshold(50)`, los renames y movimientos con edición moderada se detectan de forma estándar (igual a Git por defecto), mientras las copias permanecen como `add` con un nuevo `file_id`.
- **Alternatives considered**:
  - `copies(true)` (rechazado: mezcla linajes divergentes cuando se copia un template o archivo existente).
  - Heurística propia de similitud fuera de `git2` (rechazado: innecesario y propenso a divergencias frente a `libgit2`).

## R3. Identidad determinista de `file_id`

- **Decision**: Introducir `derive_lineage_file_id(repo_id: &str, first_seen_commit: &str, initial_path: &str) -> String` con formato `f-<sha256_16>` usando `sha2::Sha256` (ya presente en `crates/gittracer-core/src/normalize.rs`).
- **Rationale**: Dos indexaciones completas (`Full`) sobre el mismo grafo producen exactamente los mismos `file_id` en cualquier sistema operativo. Cuando un archivo es eliminado y recreado en la misma ruta, su `first_seen_commit` es distinto, garantizando automáticamente un nuevo `file_id` sin lógica especial de desempate. En migración `v2 → v3`, los `file_id` provisionales existentes de `v2` se conservan intactos hasta una reindexación `Full`, evitando romper claves foráneas durante la migración.
- **Alternatives considered**:
  - UUID aleatorio v4 (rechazado: rompe determinismo en tests y reindexaciones completas).
  - Mantener `derive_provisional_file_id(repo_id, path)` (rechazado: colisiona en renames y en archivos eliminados/recreados).

## R4. Resolución de swaps (`A → B` y `B → A`) y múltiples cambios en un mismo commit

- **Decision**: En `upsert_commits_in_tx`, procesar cada commit en dos fases dentro de la misma transacción:
  1. **Snapshot / lectura previa**: para todos los eventos `mod`, `del` y `rename` del commit, resolver primero el `file_id` activo de `old_path_at_commit` (o `path_at_commit`) desde el estado actual de `files` en un mapa en memoria.
  2. **Aplicación ordenada**:
     - Primero cerrar intervalos en `file_path_history` (`end_commit = commit.hash`) para `del` y `rename`, y liberar temporalmente `current_path` (o marcar `is_deleted = 1` / actualizar usando índice único parcial `WHERE is_deleted = 0`).
     - Luego actualizar `current_path` y `last_seen_commit` de los `rename`, crear filas nuevas para `add`, abrir nuevos intervalos en `file_path_history` y finalmente insertar `commit_files`.
- **Rationale**: Resuelve limpiamente intercambios simultáneos (`A → B`, `B → A`) en un mismo commit sin violar la restricción de unicidad de rutas activas.
- **Alternatives considered**: Aplicar cada delta secuencialmente en el orden del bucle (rechazado: provoca colisiones temporales en swaps o cadenas en un mismo commit).

## R5. Reconstrucción de la tabla `commit_files` y `files` en SQLite `v2 → v3`

- **Decision**: Como SQLite no permite `ALTER TABLE` para modificar restricciones `CHECK` ni añadir un índice único parcial eliminando un `UNIQUE` inline en `CREATE TABLE`, la migración `v3` ejecutará la recreación estándar de tabla en transacción (`PRAGMA foreign_keys = OFF` fuera/antes del batch o preservando el orden de copia seguro: crear `*_new`, copiar filas, `DROP TABLE`, `ALTER TABLE RENAME`, recrear índices):
  - `files`: añade `is_deleted INTEGER NOT NULL DEFAULT 0 CHECK (is_deleted IN (0, 1))`, reemplaza `UNIQUE(repo_id, current_path)` por índice único parcial `CREATE UNIQUE INDEX idx_files_active_path ON files(repo_id, current_path) WHERE is_deleted = 0;`.
  - `commit_files`: añade `old_path_at_commit TEXT NULL`, amplía `CHECK (change_type IN ('add', 'mod', 'del', 'rename'))`.
  - `file_path_history`: nueva tabla con `id INTEGER PRIMARY KEY AUTOINCREMENT`, `repo_id`, `file_id`, `path`, `start_commit`, `end_commit NULL`, más índices `(repo_id, path)` y `(file_id, start_commit)`.
  - Poblado inicial de `file_path_history` desde `files` existentes en `v2` (`start_commit = first_seen_commit`, `end_commit = NULL`).
- **Rationale**: Preserva 100% de integridad referencial y datos de `SPEC-002` con `PRAGMA foreign_key_check` limpio al finalizar.

## R6. Ordenamiento determinista de `file_history`

- **Decision**: Ordenar las entradas de `file_history` por:
  1. `authored_at` UTC descendente (formato ISO-8601 ordenable lexicográficamente),
  2. Orden topológico descendente respecto al grafo de padres almacenado en `parent_hashes_json` (cuando dos commits empatan en el mismo segundo UTC),
  3. `commit_hash` lexicográfico descendente como desempate final.
- **Rationale**: Coincide con la expectativa estándar de `git log` y `EvolutionTimeline`, manteniendo determinismo total en fixtures cuyos commits comparten segundo UTC.

## R7. Resolución de `commit_summary(hash)` con prefijos cortos

- **Decision**: Validar `hash` con `validate_commit_hash`: solo caracteres hexadecimales ASCII (`0-9`, `a-f`, `A-F`), longitud mínima `7` y máxima `40`, normalizado a minúsculas. Si longitud == `40`, búsqueda exacta por PK; si `7..40`, búsqueda por prefijo `LIKE '<prefix>%'` — retorna el commit si hay exactamente `1` coincidencia, `CommitNotFound` si hay `0`, o error `InvalidCommitHash` si el prefijo es ambiguo (`> 1`).
- **Rationale**: Excelente ergonomía para usuarios y agentes que citan hashes cortos de 7–12 caracteres sin arriesgar ambigüedades silenciosas.

## R8. Indexación incremental sobre renames

- **Decision**: En `run_background_index_job`, como el revwalk ya se ejecuta en orden `TOPOLOGICAL | TIME | REVERSE` (más antiguo → más reciente), el commit que introduce un `rename` se procesa siempre después de su padre. En modo `Incremental`, `files` y `file_path_history` ya contienen el estado activo hasta `last_indexed_commit`, por lo que `persist_commit_with_lineage` resuelve naturalmente el `file_id` previo del archivo renombrado y extiende su linaje.
- **Rationale**: Evita recorrer de nuevo commits antiguos y mantiene el costo de actualización incremental proporcional únicamente a los commits nuevos.
