# Research & Technical Decisions (`SPEC-006`)

## Decision 1: Persistencia local de `pending_previews` en SQLite (`v5`)

- **Decision**: Añadir una migración forward-only `MIGRATION_V5_SQL` (`CURRENT_SCHEMA_VERSION = 5`) en `index.db` con la tabla `pending_previews` (fuera de `.git`), almacenando el snapshot de precondiciones, el payload JSON de `DiffPreview`, `created_at_utc`, `expires_at_utc` y `consumed_at_utc`.
- **Rationale**:
  - Permite que `preview_id` sobreviva entre invocaciones independientes del CLI (`gittracer restore ... --preview` y luego `gittracer restore ... --apply --preview-id <id>`).
  - Mantiene todo local-first sin crear archivos adicionales ni tocar `.git`.
  - Facilita consumo atómico de un solo uso mediante `UPDATE ... WHERE preview_id = ?1 AND status = 'pending'`.
- **Alternatives considered**:
  - *Almacenamiento en memoria*: descartado porque no sobrevive entre ejecuciones del CLI.
  - *Archivos JSON sueltos en `data_dir/previews/`*: descartado por duplicar manejo de concurrencia/limpieza cuando ya existe SQLite WAL transaccional.

## Decision 2: Reverse-patch y detección de conflictos en memoria vía `git2`

- **Decision**: Calcular el `partial_revert` en memoria mediante fusión de tres vías por archivo con `git2::Repository::merge_trees` / `git2::MergeFileInput` sobre las tres versiones del blob:
  - `ancestor`: blob del commit objetivo `C` en `path_at_commit` (si el archivo fue añadido en `C`, el ancestro es el contenido de `C` y `theirs` es vacío/borrado).
  - `ours`: blob actual en `HEAD` en `current_path` (resuelto por `file_id`).
  - `theirs`: blob del primer padre de `C` (`C^1`) en `old_path_at_commit` (o vacío si `C` lo creó).
- **Rationale**:
  - Opera 100% en memoria sin tocar el working tree, ni el índice en disco, ni hacer shell-out a `git`.
  - `git2::MergeOptions::fail_on_conflict(true)` y la inspección de `index.has_conflicts()` permiten detectar conflictos con exactitud y abortar atómicamente sin escribir marcadores `<<<<<<<`.
  - Permite producir un diff unificado exacto (`git2::Diff::tree_to_tree` o `blob_to_buffer`) tanto para `preview` como para validar el árbol resultante antes de crear el commit.
- **Alternatives considered**:
  - *`git2::Repository::revert()`*: descartado como mecanismo directo porque revierte el commit completo y modifica el índice/working tree en disco.
  - *Shell-out a `git apply --reverse --check`*: prohibido por Constitución II y `guardrails.md §7`.

## Decision 3: Escritura selectiva del commit sin tocar rutas sucias no relacionadas

- **Decision**: En `apply_*`:
  1. Construir el nuevo árbol Git (`git2::Tree`) partiendo del árbol de `HEAD` y reemplazando/eliminando **únicamente** las entradas correspondientes a los paths objetivo mediante `TreeBuilder` (recursivo para subdirectorios).
  2. Crear el objeto commit vía `repo.commit(Some(target_ref), ...)` donde `target_ref` es `HEAD` (si no hay `create_branch`) o `refs/heads/<branch>` (actualizando luego `HEAD` simbólico a esa rama nueva).
  3. Actualizar en el índice en memoria/disco **únicamente** los paths objetivo y materializar **únicamente** los blobs de los paths objetivo en el working tree (`fs::write` o `fs::remove_file` tras validar que estaban limpios), preservando intactos los archivos staged, modificados y untracked no relacionados.
- **Rationale**:
  - Garantiza por construcción que ningún archivo fuera de scope entre en el commit ni sea alterado en el working tree.
  - Evita ejecutar `checkout_head(force)` o `reset --hard`.
  - Si `apply_*` falla en cualquier paso previo al commit, ni `HEAD`, ni el índice, ni el working tree habrán sido modificados.
- **Alternatives considered**:
  - *`index.write_tree()` sobre el índice global*: descartado porque arrastraría cambios staged no relacionados del usuario.

## Decision 4: Determinismo de IDs, reloj y pruebas

- **Decision**:
  - Generar `preview_id` determinista/único con `SHA-256` sobre `(repo_id, operation_kind, head_commit_hash, target_commit, paths, created_at_utc, nonce)` prefijado con `prv-` (16 hex chars).
  - Exponer variantes internas/públicas con reloj inyectado o `ttl_seconds` opcional (manteniendo `DEFAULT_PREVIEW_TTL_SECONDS = 900` en la API estándar) para probar `PreviewExpired` de forma instantánea y determinista sin `thread::sleep`.
- **Rationale**: Evita tests lentos o flaky y mantiene cero dependencias adicionales (sin añadir `uuid` ni `chrono`).
- **Alternatives considered**:
  - *Añadir crate `uuid` / `chrono`*: innecesario porque `sha2` y `time_utc.rs` ya están en `gittracer-core`.

## Decision 5: Heurística de `RelatedTestsLikely`

- **Decision**: Detectar posibles archivos de prueba relacionados combinando:
  1. Convenciones de nombre/ruta en el índice (archivos que contienen `test`, `spec`, `_test.`, `.test.`, `.spec.` o viven bajo `tests/`/`__tests__/` cuyo stem coincide con el stem del archivo modificado).
  2. Co-cambio histórico en `commit_files` (archivos de prueba modificados en los mismos commits que el `file_id` afectado).
- **Rationale**: Local, rápido, determinista y no requiere AST ni ejecutar test runners externos.
- **Alternatives considered**:
  - *Análisis AST por lenguaje*: sobre-ingeniería fuera del alcance de Etapa 3.
