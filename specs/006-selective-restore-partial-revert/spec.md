# Feature Specification: Regresión Selectiva y Partial Revert Seguros (`SPEC-006`)

**Feature Branch**: `feature/006-selective-restore-partial-revert`
**Spec ID**: `SPEC-006`
**Etapa**: Etapa 3 — Regresión selectiva y partial revert (Semanas 6–8)
**Precondición**: `SPEC-003` (`003-file-lineage-rename-tracking`) y `SPEC-005` (`005-hybrid-rag-causal-explain`) Done
**Created**: 2026-12-31
**Status**: Draft (decisiones de indagación aprobadas por el usuario)
**Input**: User description: "SPEC-006 (Etapa 3 — Regresión selectiva y partial revert): resolución temporal/causal de path @ date | commit siguiendo renames (file_id), contrato obligatorio separado en dos fases preview → apply para preview_restore_file / apply_restore y preview_partial_revert / apply_partial_revert, DiffPreview con preview_id con expiración, estadísticas, diffs por archivo y advertencias (DirtyWorktree, RenameDetected, RelatedTestsLikely), revalidación real con git2, modo no destructivo por defecto con atribución 'asistido por gitTracer' y motivo, comandos CLI gittracer restore y gittracer revert-partial (--preview default, exit code 3), fixture determinista dirty-worktree, tests de aceptación sobre with-renames y dirty-worktree, y sección explícita de Fuera de alcance."

---

## Propósito y Alineación Constitucional

Esta especificación materializa el pilar **Futuro** de gitTracer (acciones seguras informadas por el conocimiento causal del historial). Permite a un desarrollador restaurar un archivo a su estado en una fecha o commit anterior —siguiendo su linaje a través de renames— o revertir parcialmente un commit únicamente en las rutas seleccionadas, **sin destruir trabajo previo ni reescribir historia publicada**.

Todas las operaciones de mutación se ejecutan mediante el contrato obligatorio en dos fases **`preview` → `apply`**, con revalidación real del repositorio y trazabilidad explícita en cada commit generado.

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Previsualizar y restaurar un archivo a una fecha o commit anterior siguiendo renames (Priority: P1)

Un desarrollador descubre que un archivo se degradó después de varios cambios e incluso cambió de nombre. Desea inspeccionar primero exactamente qué cambiaría al restaurar el archivo al estado que tenía en un commit o fecha previa (`path @ date | commit`) y, solo después de revisar el diff y las advertencias, confirmar la aplicación para crear un nuevo commit no destructivo.

**Why this priority**: Es el flujo principal de regresión selectiva de la Etapa 3 y protege al usuario de perder cambios o romper el historial.

**Independent Test**: Se prueba sobre el fixture `with-renames` ejecutando primero `preview_restore_file` (verificando que el working tree y `HEAD` no cambian y que se emite `RenameDetected` junto a un `preview_id` vigente) y luego `apply_restore` con ese `preview_id` (verificando que se crea un commit nuevo que modifica únicamente el path solicitado y conserva el nombre actual del archivo en `HEAD`).

**Acceptance Scenarios**:

1. **Given** un repositorio indexado `with-renames` donde un archivo fue renombrado de `old_path` a `new_path`, **When** el usuario solicita `gittracer restore new_path --to <commit_o_fecha_anterior>` (o sin flags, `--preview` por defecto), **Then** el sistema resuelve el blob histórico siguiendo el `file_id`, no modifica el working tree ni el índice, retorna un `DiffPreview` con `preview_id`, fecha de expiración UTC, estadísticas, diff por archivo y advertencia `RenameDetected`, y finaliza con exit code `0`.
2. **Given** un `preview_id` válido y vigente generado para `new_path`, **When** el usuario ejecuta `gittracer restore new_path --to <target> --apply --preview-id <id>` (opcionalmente con `--message "<motivo>"` y/o `--create-branch <rama>`), **Then** el sistema revalida el estado real del repositorio, crea un nuevo commit que restaura únicamente el contenido histórico en `new_path` (sin alterar otros archivos ni revertir el rename automáticamente), incluye `"asistido por gitTracer"` y el motivo en el mensaje de commit, marca el `preview_id` como consumido y finaliza con exit code `0`.
3. **Given** que el usuario invoca `gittracer restore new_path --to <target> --apply` **sin** proporcionar `--preview-id`, **Then** el sistema no muta el repositorio, muestra el preview generado con su `preview_id` y finaliza con exit code `3`.

---

### User Story 2 - Previsualizar y ejecutar un `partial revert` acotado por rutas (Priority: P1)

Un desarrollador necesita deshacer únicamente el efecto de un commit específico sobre uno o dos archivos concretos (`--paths p1,p2`), sin revertir el resto de los archivos modificados por ese mismo commit.

**Why this priority**: Cumple el invariante constitucional de alcance explícito y evita el anti-patrón de revertir commits completos cuando solo falló un subconjunto de archivos.

**Independent Test**: Sobre un repositorio fixture con un commit que modifica múltiples archivos (y/o que contiene renames), ejecutar `preview_partial_revert` para un subconjunto de rutas, confirmar que el disco no cambia y que el diff solo incluye las rutas pedidas, y luego `apply_partial_revert` verificando que los demás archivos del commit original permanecen intactos.

**Acceptance Scenarios**:

1. **Given** un commit `C` que modificó `a.rs`, `b.rs` y `c.rs`, **When** el usuario ejecuta `gittracer revert-partial C --paths a.rs,b.rs` (preview por defecto), **Then** el sistema calcula el reverse-patch en memoria únicamente para `a.rs` y `b.rs`, no toca el working tree, incluye la advertencia `RelatedTestsLikely` si detecta archivos de prueba relacionados, emite un `preview_id` válido y finaliza con exit code `0`.
2. **Given** un `preview_id` vigente de `preview_partial_revert` sin conflictos, **When** el usuario ejecuta `apply_partial_revert` con ese `preview_id`, **Then** el sistema revalida que `HEAD` y los archivos objetivo no hayan cambiado, crea un commit nuevo que revierte exclusivamente `a.rs` y `b.rs` (dejando `c.rs` sin cambios), registra atribución `"asistido por gitTracer"` y el motivo, y marca el `preview_id` como consumido.
3. **Given** un commit `C` donde el archivo `old_path` fue renombrado posteriormente a `new_path` antes de `HEAD`, **When** el usuario solicita `revert-partial C --paths old_path` (o `new_path`), **Then** el sistema resuelve el path actual vía `file_id`, aplica el cambio inverso en `new_path` y emite `RenameDetected`.
4. **Given** que el reverse-patch entra en conflicto con cambios posteriores en `HEAD`, **When** el usuario previsualiza o intenta aplicar el `partial revert`, **Then** el preview reporta el conflicto como advertencia sin escribir en disco, y `apply_partial_revert` aborta atómicamente retornando `ApplyRejected` (exit code `3`) sin dejar marcadores `<<<<<<<` ni mutar el working tree o el índice.

---

### User Story 3 - Protección frente a working tree sucio, expiración y cambios concurrentes (Priority: P2)

Un desarrollador trabaja en un repositorio con cambios locales sin commitear o tarda demasiado entre revisar un preview y confirmar su aplicación. El sistema debe advertir con precisión y bloquear únicamente cuando exista riesgo real de sobrescribir cambios o aplicar un preview obsoleto.

**Why this priority**: Garantiza los invariantes de seguridad y no destrucción en escenarios cotidianos reales.

**Independent Test**: Se valida sobre el fixture determinista `dirty-worktree` (que contiene un archivo tracked modificado sin stagear, un archivo staged y un archivo untracked) y con un reloj/TTL controlado en tests de integración para verificar `DirtyWorktree`, `PreviewExpired` y `ApplyRejected`.

**Acceptance Scenarios**:

1. **Given** el fixture `dirty-worktree` con cambios locales en `tracked_dirty.txt`, **When** el usuario ejecuta `preview_restore_file` o `preview_partial_revert`, **Then** la operación no se bloquea, no modifica disco y emite la advertencia `DirtyWorktree` listando las rutas sucias relevantes (exit code `0`).
2. **Given** un `preview_id` vigente cuya ruta objetivo **tiene cambios sin commitear** (o conflictos en el índice), **When** el usuario ejecuta `apply_*`, **Then** el sistema rechaza la operación con `DirtyWorktree` (exit code `3`) sin modificar disco ni hacer stash silencioso.
3. **Given** un `preview_id` vigente donde las rutas sucias son **exclusivamente otros paths no relacionados** con la operación, **When** el usuario ejecuta `apply_*`, **Then** la operación procede, crea el commit solo con los paths objetivo y deja intactos los demás archivos sucios/staged/untracked.
4. **Given** un `preview_id` cuyo TTL expiró, **When** el usuario ejecuta `apply_*`, **Then** el sistema rechaza con `PreviewExpired` (exit code `3`) sin mutar el repositorio.
5. **Given** un `preview_id` vigente pero `HEAD` avanzó o el contenido de algún path objetivo cambió después de generar el preview, **When** el usuario ejecuta `apply_*`, **Then** el sistema rechaza con `ApplyRejected` (exit code `3`) exigiendo generar un nuevo preview.

---

### Edge Cases *(ver Casos Borde y Comportamientos Límite)*

Ver sección dedicada **Casos Borde y Comportamientos Límite** más abajo.

---

## Reglas de Negocio e Invariantes

1. **Contrato obligatorio en dos fases (`preview` → `apply`)**:
   - `preview_restore_file` y `preview_partial_revert` son operaciones **estrictamente de solo lectura** respecto al árbol de trabajo, al índice Git y a las referencias (`HEAD`, ramas). Solo persisten el registro temporal del preview en la base local SQLite del índice del repositorio (fuera de `.git`).
   - `apply_restore` y `apply_partial_revert` **siempre** exigen un `preview_id` válido, no expirado y no consumido previamente.
2. **Default no destructivo**:
   - Toda aplicación crea un **commit nuevo** en la rama actual (`HEAD`) o en una **rama nueva** si se especifica `create_branch`.
   - Queda prohibido ejecutar `reset --hard`, `git commit -am`, `stash` silencioso o reescribir historia publicada.
3. **Alcance estrictamente acotado**:
   - El commit resultante solo puede contener cambios en los paths explícitamente solicitados en el preview (resueltos a su ruta actual en `HEAD` cuando exista rename).
   - Queda prohibido revertir un commit completo cuando el usuario solicitó rutas concretas.
4. **TTL y consumo único (idempotencia) de `preview_id`**:
   - Cada `preview_id` tiene un TTL por defecto de **15 minutos (`900` segundos)** expresado en UTC (`created_at_utc`, `expires_at_utc`), configurable en el Core para pruebas deterministas.
   - El preview se persiste en la base SQLite local del índice del repositorio para sobrevivir entre ejecuciones separadas del CLI (`--preview` seguido de `--apply --preview-id <id>`).
   - Cada `preview_id` es de **un solo uso**: una vez que `apply_*` finaliza con éxito, su estado cambia a `consumed`. Cualquier intento posterior de reutilizarlo falla con `ApplyRejected` (sin duplicar commits).
5. **Snapshot de precondiciones y revalidación con `git2`**:
   - Al generar un preview se almacena: `head_commit_hash`, la lista de rutas normalizadas (original y resuelta en `HEAD`), el hash/estado del blob objetivo en `HEAD`, el tipo de operación (`restore` | `partial_revert`), el commit/fecha objetivo y el resumen de stats.
   - Al ejecutar `apply_*`, el Core revalida directamente con `git2` (sin confiar en diffs externos ni asumir que el índice no cambió) que:
     1. El `preview_id` existe, no está consumido y `now_utc <= expires_at_utc`.
     2. `HEAD` coincide exactamente con `head_commit_hash`.
     3. El estado/hash de cada ruta objetivo en `HEAD` y working tree coincide con el snapshot y no está sucio.
     4. Si se solicitó `create_branch`, la rama destino no existe todavía.
     5. La aplicación del cambio/reverse-patch no produce conflictos.
6. **Formato obligatorio del mensaje de commit**:
   - Todo commit generado debe incluir la atribución `"asistido por gitTracer"` y el motivo explícito, respetando `--message` opcional como motivo adicional:
     - **Restore**:
       ```text
       restore(<path>): restaurar al estado de <short_hash_o_fecha>

       Motivo: <message_o_descripcion_por_defecto>
       Rutas: <path_actual>[ (linaje desde <old_path>)]
       Origen: asistido por gitTracer
       Preview-ID: <preview_id>
       ```
     - **Partial revert**:
       ```text
       revert(<scope>): revertir parcialmente <short_hash>

       Motivo: <message_o_descripcion_por_defecto>
       Rutas: <lista_de_paths_actuales>
       Origen: asistido por gitTracer
       Preview-ID: <preview_id>
       ```
7. **Semántica CLI de `--preview`, `--apply`, `--preview-id` y `--yes`**:
   - Sin flags de ejecución (o con `--preview`): ejecuta únicamente `preview_*`, imprime el `DiffPreview` con su `preview_id` e instrucciones de aplicación, sin mutar disco (exit code `0`).
   - Con `--apply --preview-id <id>`: ejecuta `apply_*` con validación y revalidación completa.
   - Con `--apply` **sin** `--preview-id`: **no muta**; imprime el preview generado y finaliza con exit code `3` (preview requerido).
   - `--yes` **nunca** salta el preview ni muta por sí solo sin `--apply --preview-id <id>`.
8. **Ramas nuevas opcionales (`--create-branch <name>`)**:
   - Si no se especifica, el nuevo commit avanza la rama actual (`HEAD`).
   - Si se especifica, el Core crea la nueva rama apuntando al `HEAD` actual, crea el commit sobre ella y actualiza `HEAD` a dicha rama. Si la rama ya existe, falla con `ApplyRejected` sin modificar nada.
9. **Detección heurística de pruebas relacionadas (`RelatedTestsLikely`)**:
   - Al generar `DiffPreview`, si alguno de los archivos afectados tiene archivos de prueba asociados en el repositorio (por convención de nombre/ruta o co-cambio histórico en el índice), se añade la advertencia `RelatedTestsLikely` con las rutas sugeridas.
10. **Normalización de rutas y fechas**:
    - Todas las rutas se normalizan relativas a la raíz del repositorio con separadores `/` (rechazando traversal fuera del repo).
    - Todas las marcas de tiempo almacenadas o expuestas en contratos JSON se expresan en UTC (RFC 3339).

---

## Casos Borde y Comportamientos Límite

1. **Archivo inexistente en la fecha o commit objetivo**:
   - Si el archivo fue creado después de la fecha/commit solicitado o ya había sido eliminado en ese punto, retornar `PathNotFound` indicando, cuando esté disponible en el índice, la fecha/commit más cercano donde el archivo sí existió.
2. **Fecha ambigua entre múltiples commits**:
   - Si `--to` recibe una fecha sin hora (ej. `YYYY-MM-DD`) y existen 2 o más commits en ese día UTC que modificaron el archivo (o cualquier ruta de su linaje `file_id`), retornar `AmbiguousDate` incluyendo la lista de candidatos `(commit_hash, timestamp_utc, message)` para que el usuario desambigue con un hash o timestamp exacto.
   - Si `--to` incluye hora y zona horaria explícita (ej. RFC 3339), resolver al último commit cuyo `timestamp_utc <= target_utc` sin marcar ambigüedad.
3. **Archivo renombrado entre el commit objetivo y `HEAD`**:
   - En `restore`: resolver el blob histórico mediante `file_id` y `old_path`, emitir `RenameDetected` y restaurar el **contenido** sobre el path actual en `HEAD` (sin revertir el rename automáticamente).
   - En `revert-partial`: si el commit objetivo renombró o modificó `old_path`, resolver su path actual en `HEAD` vía `file_id`, aplicar el cambio inverso en el path actual y emitir `RenameDetected`.
4. **Working tree sucio en el mismo path vs en otros paths no relacionados**:
   - En `preview_*`: **nunca** bloquear ni modificar disco; emitir siempre `DirtyWorktree` listando las rutas sucias detectadas (y destacando si alguna coincide con los paths objetivo).
   - En `apply_*`:
     - Si algún path objetivo tiene cambios sin commitear (unstaged/staged) o existen conflictos en el índice → rechazar con `DirtyWorktree` (exit code `3`).
     - Si el working tree está sucio **únicamente** en rutas no relacionadas → permitir `apply_*`, crear el commit exclusivamente con las rutas solicitadas y preservar intactos los demás archivos (staged, unstaged y untracked).
5. **Conflictos al aplicar `partial revert`**:
   - `preview_partial_revert` evalúa el reverse-patch en memoria vía `git2` (sin escribir en disco); ante conflicto, marca el archivo correspondiente y añade una advertencia descriptiva de conflicto en `DiffPreview`.
   - `apply_partial_revert` revalida en memoria; si existe conflicto, aborta atómicamente retornando `ApplyRejected` (exit code `3`) sin dejar marcadores de conflicto `<<<<<<<` ni mutar el working tree o el índice.
6. **Expiración o cambio del repositorio entre `preview` y `apply`**:
   - Si `now_utc > expires_at_utc` → `PreviewExpired` (exit code `3`).
   - Si `HEAD` avanzó o el contenido de alguno de los paths objetivo cambió respecto al snapshot del preview → `ApplyRejected` (exit code `3`) solicitando nuevo preview.
7. **Preview con resultado vacío (sin cambios efectivos)**:
   - Si el contenido del archivo objetivo ya es idéntico al del commit/fecha destino (o el reverse-patch produce un diff vacío), `preview_*` informa `0` líneas cambiadas con advertencia explícita y `apply_*` rechaza crear un commit vacío con `ApplyRejected`.
8. **Rutas duplicadas o inválidas en `--paths`**:
   - En `revert-partial --paths p1,p2`, normalizar y deduplicar rutas antes de calcular el preview. Si alguna ruta solicitada no fue tocada por el commit objetivo, retornar `PathNotFound`.
9. **Reindexación o estado `stale` tras `apply_*`**:
   - Al crear el commit nuevo, `HEAD` avanza legítimamente; el índice SQLite queda en posición conocida o se marca apropiadamente para actualización incremental sin corromper `file_path_history`.

---

## Errores Esperados y Manejo de Fallos

Todos los mensajes orientados al usuario final deben redactarse en **español** y emitirse por `stderr` (o en el campo estructurado cuando se use `--json`). Ninguna operación debe emitir `panic` a través de límites de librería/IPC.

| Error tipado (`CoreError`) | Cuándo ocurre | Exit code CLI | Comportamiento / Recuperación |
|---|---|---|---|
| `AmbiguousDate` | Fecha sin hora (`YYYY-MM-DD`) con ≥ 2 commits en ese día sobre el linaje del archivo | `1` | Lista los commits candidatos (`commit_hash`, `timestamp_utc`, `message`) en `stderr` y `--json` para que el usuario repita con un hash o timestamp exacto. |
| `PathNotFound` | Ruta no existe en el repo/índice, no existía en la fecha/commit objetivo, o no fue modificada por el commit en `revert-partial` | `2` | Informa la ruta y, si se conoce, la fecha/commit más cercano donde sí existió. Sin efectos colaterales. |
| `NotIndexed` | El repositorio no ha sido indexado previamente | `2` | Sugiere ejecutar `gittracer index`. Sin efectos colaterales. |
| `RepoNotFound` | Ruta no válida o sin repositorio Git | `2` | Informa el motivo. Sin efectos colaterales. |
| `DirtyWorktree` | En `apply_*`, uno o más paths objetivo tienen cambios sin commitear o hay conflictos en el índice | `3` | Lista los paths bloqueantes. No ejecuta `stash` silencioso ni modifica disco. (En `preview_*` es un *warning* con exit code `0`.) |
| `PreviewExpired` | El `preview_id` superó su TTL (`expires_at_utc`) | `3` | Solicita generar un nuevo preview. No modifica disco. |
| `ApplyRejected` | `preview_id` inválido o ya consumido, `HEAD` o blobs modificados tras el preview, conflicto al aplicar `partial revert`, rama `--create-branch` ya existente, o diff vacío | `3` | Explica la causa exacta del rechazo en español. Operación atómica: no deja archivos modificados a medias. |
| `GitError(code, message)` | Fallo interno de `git2` o persistencia SQLite | `10` | Registra código/detalle técnico sin exponer secretos. |

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: El Core DEBE resolver `path @ date | commit` siguiendo el linaje de renames (`file_id` y `file_path_history`) usando `git2` y la base SQLite del índice, manejando `PathNotFound` y `AmbiguousDate` conforme a las reglas definidas.
- **FR-002**: El Core DEBE exponer las operaciones de solo lectura `preview_restore_file(path, to)` y `preview_partial_revert(commit, paths)` que no modifiquen el working tree, el índice ni las referencias Git.
- **FR-003**: Ambas operaciones `preview_*` DEBEN retornar un `DiffPreview` tipado y serializable en JSON con: `preview_id`, `operation_kind`, `created_at_utc`, `expires_at_utc`, `head_commit_hash`, `stats` (archivos afectados, líneas añadidas/eliminadas), `files: [FileDiff]` (path histórico, path actual en `HEAD`, diff unificado, estado de conflicto si aplica) y `warnings: [Warning]` (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`, `ConflictDetected`, `NoChanges`).
- **FR-004**: El Core DEBE persistir los previews en la base SQLite local del índice del repositorio (fuera de `.git`) con un TTL por defecto de 15 minutos (`900s`) configurable para pruebas y un ciclo de vida de un solo uso (`pending` → `consumed`).
- **FR-005**: El Core DEBE exponer `apply_restore(preview_id, options)` y `apply_partial_revert(preview_id, options)` con `options: { create_branch?, message? }`, exigiendo un `preview_id` válido, no expirado y no consumido.
- **FR-006**: Antes de escribir en el repositorio, `apply_*` DEBE revalidar el estado real del repo directamente con `git2` contra el snapshot guardado en el preview (`HEAD`, hashes/estado de los paths objetivo, working tree limpio en los paths objetivo, inexistencia de conflictos y de `create_branch` si aplica).
- **FR-007**: `apply_*` DEBE operar siempre de forma no destructiva, creando un nuevo commit en la rama actual o en la rama nueva indicada por `create_branch`, restringido exclusivamente a los paths solicitados y preservando intactos los archivos no relacionados (incluso si están sucios, staged o untracked).
- **FR-008**: Todo commit generado por `apply_*` DEBE incluir la atribución `"asistido por gitTracer"`, el motivo explícito (o `--message` adicional), las rutas afectadas y el `preview_id`.
- **FR-009**: `apply_partial_revert` DEBE evaluar y aplicar el reverse-patch de forma atómica; si detecta conflicto, DEBE abortar sin modificar el working tree ni el índice, retornando `ApplyRejected`.
- **FR-010**: La CLI DEBE incorporar los comandos `gittracer restore <path> --to <date|commit> [--preview] [--apply] [--preview-id <id>] [--message <texto>] [--create-branch <rama>] [--yes]` y `gittracer revert-partial <commit> --paths <p1,p2> [--preview] [--apply] [--preview-id <id>] [--message <texto>] [--create-branch <rama>] [--yes]`, soportando `--repo`, `--json`, `--verbose` y `NO_COLOR`, con salida humana en español por defecto, datos por `stdout` y errores por `stderr`.
- **FR-011**: En la CLI, `--preview` DEBE ser el comportamiento por defecto; `--apply` sin `--preview-id` DEBE imprimir el preview sin mutar y retornar exit code `3`; `--yes` NUNCA debe saltar el preview ni mutar por sí solo.
- **FR-012**: El repositorio DEBE incluir el fixture determinista `fixtures/repos/dirty-worktree` (script generador + manifest + repo reproducible) con al menos un archivo tracked modificado sin stagear, un archivo staged y un archivo untracked.
- **FR-013**: Ninguna capa cliente (CLI) puede acceder directamente a `.git` ni a SQLite saltándose `gittracer-core`, ni ejecutar shell-out al binario `git` en el hot path de preview/revalidación/apply.

### Key Entities

- **`DiffPreview`**: Objeto serializable retornado por `preview_*`. Contiene `preview_id` (identificador único), `operation_kind` (`restore` | `partial_revert`), `created_at_utc`, `expires_at_utc`, `head_commit_hash`, `target_commit`, `stats`, `files: [FileDiff]`, `warnings: [PreviewWarning]`, `status` (`pending` | `consumed`).
- **`FileDiff`**: Detalle por archivo dentro de `DiffPreview`: `requested_path`, `historical_path`, `current_path`, `file_id`, `additions`, `deletions`, `unified_diff`, `has_conflict`.
- **`PreviewWarning`**: Advertencia tipada con código (`DirtyWorktree`, `RenameDetected`, `RelatedTestsLikely`, `ConflictDetected`, `NoChanges`), mensaje localizado en español y lista opcional de `related_paths`.
- **`ApplyOptions`**: Opciones opcionales para `apply_*`: `create_branch: Option<String>`, `message: Option<String>`.
- **`ApplyResult`**: Resultado serializable de `apply_*`: `commit_hash`, `branch_name`, `created_branch: bool`, `applied_paths: Vec<String>`, `preview_id`.
- **`PendingPreview` (persistencia SQLite)**: Tabla forward-only (nueva migración versionada sin alterar migraciones históricas de `SPEC-002`/`SPEC-003`) que almacena el snapshot de precondiciones, payload serializado de `DiffPreview`, `created_at_utc`, `expires_at_utc` y `consumed_at_utc`.

---

## Contratos Core / CLI / Errores (Resumen)

### Core API (`gittracer-core`)

```text
preview_restore_file(repo_handle, path, to: RestoreTarget) -> Result<DiffPreview, CoreError>
preview_partial_revert(repo_handle, commit: &str, paths: &[PathBuf]) -> Result<DiffPreview, CoreError>
apply_restore(repo_handle, preview_id: &str, options: ApplyOptions) -> Result<ApplyResult, CoreError>
apply_partial_revert(repo_handle, preview_id: &str, options: ApplyOptions) -> Result<ApplyResult, CoreError>
```

*Nota*: Todos los identificadores, tipos y campos JSON del contrato están en inglés conforme a la Constitución; los mensajes orientados al usuario final en la CLI y descripciones de advertencias se presentan en español.

### CLI (`gittracer-cli`)

```text
gittracer restore <path> --to <date|commit> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes] [--repo <path>] [--json]
gittracer revert-partial <commit> --paths <p1,p2> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes] [--repo <path>] [--json]
```

---

## Tests de Aceptación Obligatorios

1. **Unit tests**:
   - Parsing de `RestoreTarget` (`commit`, fecha `YYYY-MM-DD`, timestamp RFC 3339).
   - Normalización y deduplicación de `--paths`.
   - Construcción del mensaje de commit (atribución `"asistido por gitTracer"`, motivo, rutas, `preview_id`).
   - Detección heurística de `RelatedTestsLikely`.
2. **Integración real (`git2` + SQLite en disco temporal) sobre `with-renames`**:
   - `file_history` + `preview_restore_file` siguiendo rename emite `RenameDetected` y **no** modifica working tree ni `HEAD`.
   - `apply_restore` con `preview_id` vigente crea un commit nuevo que restaura el contenido histórico en el path actual (`HEAD`), con atribución y motivo, y no altera otros archivos.
   - `preview_partial_revert` y `apply_partial_revert` sobre un commit multi-archivo modifican exclusivamente los paths solicitados.
   - `preview_partial_revert` con conflicto retorna advertencia; `apply_partial_revert` aborta atómicamente con `ApplyRejected` sin dejar marcadores de conflicto.
   - `AmbiguousDate` cuando hay ≥ 2 commits el mismo día UTC sobre el mismo linaje.
   - `PathNotFound` cuando el archivo no existía en la fecha/commit objetivo.
3. **Integración real sobre `dirty-worktree`**:
   - `preview_*` no bloquea, no toca disco y emite `DirtyWorktree`.
   - `apply_*` rechaza con `DirtyWorktree` si el archivo objetivo está sucio/staged.
   - `apply_*` procede cuando solo otros archivos no relacionados están sucios, dejándolos intactos (sin stash silencioso).
4. **Contrato `preview`/`apply` y seguridad**:
   - `preview_id` expirado → `PreviewExpired`.
   - `preview_id` reutilizado tras éxito → `ApplyRejected`.
   - `HEAD` avanzado o blob objetivo modificado entre `preview` y `apply` → `ApplyRejected`.
   - `--create-branch` crea rama nueva con el commit; si ya existe → `ApplyRejected`.
   - Prueba de migración SQLite forward-only desde la versión previa de esquema.
5. **CLI (salida y exit codes)**:
   - Default (`--preview`) → exit code `0`, imprime `preview_id` y no muta.
   - `--apply` sin `--preview-id` → exit code `3`, imprime preview y no muta.
   - `--yes` solo → no salta preview ni muta.
   - `--json` devuelve estructura JSON válida en `stdout` y errores en `stderr`.
   - Exit codes exactos: `0` OK, `1` `AmbiguousDate`/uso, `2` `PathNotFound`/`NotIndexed`, `3` `DirtyWorktree`/`PreviewExpired`/`ApplyRejected`, `10` `GitError`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: El 100% de las invocaciones a `preview_restore_file` y `preview_partial_revert` dejan idénticos el working tree, el índice Git y `HEAD` (verificable por hash de árbol y estado).
- **SC-002**: El 100% de los commits generados por `apply_restore` y `apply_partial_revert` modifican exclusivamente las rutas solicitadas y contienen `"asistido por gitTracer"` y el motivo explícito.
- **SC-003**: El 100% de los intentos de aplicar un `preview_id` expirado, consumido o con precondiciones invalidadas (`HEAD`/blob alterado o conflicto) son rechazados de forma atómica sin dejar archivos modificados a medias.
- **SC-004**: El 100% de los tests de integración sobre `with-renames` y `dirty-worktree`, tests de contrato y tests de CLI (incluidos exit codes `0/1/2/3/10`) pasan sin depender de red externa ni mockear `libgit2`.
- **SC-005**: `gittracer restore` y `gittracer revert-partial` mantienen paridad de salida humana en español y `--json` determinista para automatización.

---

## Guardarraíles Aplicados

- **Mutaciones seguras (`guardrails.md §3`, Constitución IV)**: Default no destructivo (commit o rama nueva), prohibido `reset --hard`, `git commit -am`, stash silencioso o reescritura de historia publicada.
- **Separación `preview` → `apply`**: Ninguna mutación sin `preview_id` vigente y revalidación real vía `git2`.
- **Scope explícito**: Solo paths solicitados, nunca revertir un commit completo por defecto.
- **Local-first y sin shell-out (`guardrails.md §7`, Constitución II)**: Todo en Rust + `git2` + SQLite local fuera de `.git`.
- **Tests deterministas (`guardrails.md §9`, Constitución VII)**: Fixtures `with-renames` y `dirty-worktree` reales en disco temporal sin mockear `libgit2`.
- **Empaquetado NSIS (`guardrails.md §11`)**: `N/A — shell Tauri aún no implementado (Etapa 5)`.

---

## Fuera de alcance

Queda explícitamente **fuera del alcance** de `SPEC-006`:

- **UI visual de confirmación** (`ConfirmApplyDialog` y vistas en Tauri 2 + Svelte 5) — corresponde a `SPEC-009` (Etapa 5).
- **Herramientas MCP** (`preview_restore_or_partial_revert`, `apply_approved_commit`) y capa agéntica TypeScript — corresponden a `SPEC-011` y `SPEC-012` (Etapas 6–7).
- **Auto-stash silencioso** o gestión automática de stashes sin consentimiento explícito del usuario.
- **Reescritura de historia publicada** (`rebase`, `filter-repo`, `reset --hard`, `force push`).
- **Resolución interactiva de conflictos** o escritura de marcadores `<<<<<<<` en el working tree.
- **Revertir el rename automáticamente** durante `restore` (se restaura el contenido en el path actual en `HEAD`).
- **Generación asistida de commits nuevos desde working tree sucio** (`commit-suggest` / `apply_approved_commit`).

---

## Assumptions

- Los repositorios utilizados en `restore` y `revert-partial` ya han sido indexados al menos una vez con `SPEC-002`/`SPEC-003` (si no, retornan `NotIndexed` con exit code `2`).
- La tabla de previews pendientes se añade mediante una nueva migración forward-only en el esquema SQLite existente de `gittracer-core`, sin modificar migraciones previas.
- La heurística de `RelatedTestsLikely` en esta etapa se basa en convenciones de nombre/ruta y co-cambio básico en el índice SQLite (sin requerir análisis AST ni ejecución de tests externos).
