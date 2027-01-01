# Core API Contract (`SPEC-006`)

Todos los contratos viven en `gittracer-core` y son serializables en JSON sin emitir `panic`.

## Funciones Públicas

### `preview_restore_file`

```rust
pub fn preview_restore_file(
    repo_path: &Path,
    file_path: &str,
    target: &RestoreTarget,
) -> Result<DiffPreview, CoreError>;
```

- **Efectos**: estrictamente de solo lectura sobre working tree, índice Git y referencias. Persiste un registro `pending` en `pending_previews` con TTL `DEFAULT_PREVIEW_TTL_SECONDS = 900`.
- **Resolución de `target`**:
  - `RestoreTarget::Commit { hash }`: valida hash (`7..=40` hex), resuelve el objeto en `git2` y busca el archivo en ese commit (siguiendo `file_id` si fue renombrado). Si no existía → `PathNotFound`.
  - `RestoreTarget::Date { value }`:
    - Si es `YYYY-MM-DD` (sin hora): consulta commits del linaje `file_id` en ese día UTC. Si hay ≥ 2 → `AmbiguousDate`. Si hay 1 → usa ese commit. Si hay 0 → resuelve al último commit del linaje `<= YYYY-MM-DDT23:59:59Z`; si no existe → `PathNotFound`.
    - Si incluye hora y timezone (`Z` o `±HH:MM`): resuelve al último commit del linaje `<= target_utc`. Si no existe → `PathNotFound`.
- **Advertencias posibles**: `RenameDetected`, `DirtyWorktree`, `RelatedTestsLikely`, `NoChanges`.

### `preview_partial_revert`

```rust
pub fn preview_partial_revert(
    repo_path: &Path,
    commit_hash: &str,
    paths: &[String],
) -> Result<DiffPreview, CoreError>;
```

- **Efectos**: estrictamente de solo lectura sobre working tree, índice Git y referencias. Persiste `pending_previews`.
- **Normalización**: deduplica y normaliza todas las rutas en `paths`. Si `paths` está vacío → `InvalidPath`. Si una ruta no fue modificada por el commit objetivo → `PathNotFound`.
- **Cálculo**: fusión de tres vías en memoria por cada ruta (resolviendo su ruta actual en `HEAD` vía `file_id` si hubo rename). Ante conflicto, marca `has_conflict = true` y agrega `PreviewWarningCode::ConflictDetected`.
- **Advertencias posibles**: `RenameDetected`, `DirtyWorktree`, `RelatedTestsLikely`, `ConflictDetected`, `NoChanges`.

### `apply_restore`

```rust
pub fn apply_restore(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
) -> Result<ApplyResult, CoreError>;
```

- **Precondiciones validadas con `git2`**:
  1. `preview_id` existe, `operation_kind == Restore`, `status == Pending` (si `Consumed` → `ApplyRejected`).
  2. `now_utc <= expires_at_utc` (si expiró → `PreviewExpired`).
  3. `HEAD` actual == `snapshot.head_commit_hash` (si difiere → `ApplyRejected`).
  4. Ningún path objetivo está dirty/staged/conflicted en el working tree ni en el índice (si lo está → `DirtyWorktree`).
  5. Si `options.create_branch` está presente, la rama destino no existe (si existe → `ApplyRejected`).
  6. El cambio efectivo no es vacío (si no hay diff → `ApplyRejected`).
- **Efectos**: crea un commit nuevo modificando únicamente `applied_paths`, actualiza el working tree/índice solo para esas rutas (preservando el resto intacto), incluye `"asistido por gitTracer"` y motivo en el mensaje, y marca `pending_previews.status = 'consumed'`.

### `apply_partial_revert`

```rust
pub fn apply_partial_revert(
    repo_path: &Path,
    preview_id: &str,
    options: &ApplyOptions,
) -> Result<ApplyResult, CoreError>;
```

- Mismas precondiciones que `apply_restore` (con `operation_kind == PartialRevert`), más:
  - Recalcula en memoria el reverse-patch contra `HEAD` real. Si produce conflicto → aborta atómicamente con `ApplyRejected` sin escribir marcadores `<<<<<<<` ni mutar working tree/índice.

## Constantes

- `DEFAULT_PREVIEW_TTL_SECONDS: i64 = 900` (15 minutos).
