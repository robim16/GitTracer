# CLI Contract: SPEC-003 (`gittracer history`)

**Binary**: `crates/gittracer-cli` (`gittracer`)

## 1. Sintaxis

```text
gittracer history <PATH> [--no-follow] [--repo <REPO>] [--json] [--verbose]
```

- `<PATH>`: ruta relativa al repositorio (se normaliza con `/`).
- `--no-follow`: desactiva el seguimiento de renames (`follow_renames = false`). Por defecto es `true`.
- Flags globales heredados: `--repo <path>`, `--json`, `--verbose`, respeto de `NO_COLOR`.

## 2. Salida humana (`stdout`, por defecto)

Idioma español, respetando `NO_COLOR`, orden cronológico descendente (más reciente → más antiguo):

```text
Historial de: pkg/core/c.txt
Archivo ID:   f-0123456789abcdef
Estado:       activo (3 eventos, seguimiento de renames: sí)

  [rename] 2026-01-12T10:02:00Z  a1b2c3d  Mover a pkg/core/c.txt (Ada <ada@example.com>)
           lib/b.txt -> pkg/core/c.txt
  [rename] 2026-01-11T10:01:00Z  e4f5a6b  Renombrar a lib/b.txt (Ada <ada@example.com>)
           src/a.txt -> lib/b.txt
  [add]    2026-01-10T10:00:00Z  7890abc  Agregar archivo inicial src/a.txt (Ada <ada@example.com>)
```

Si `is_stale == true`, se emite advertencia en español por `stderr` (sin cambiar el exit code `0`):

```text
Advertencia: el índice está desactualizado (stale). Ejecuta 'gittracer index --full' para actualizarlo.
```

## 3. Salida `--json` (`stdout`)

Objeto JSON único serializado desde `FileHistoryResult` (snake_case, sin texto adicional en `stdout`).

## 4. Códigos de salida

| Code | Condición |
|---|---|
| `0` | Éxito (incluyendo consultas sobre índice `stale` con advertencia en `stderr`). |
| `1` | Error de validación / argumentos (`InvalidPath`, `InvalidCommitHash`, `CliUsageError`). |
| `2` | `NotIndexed`, `PathNotFound`, `CommitNotFound`, `RepoNotFound`, `BareRepositoryUnsupported`. |
| `10` | Error interno Git/SQLite/IO (`GitError`, `IndexCorrupted`, `UnsupportedSchemaVersion`, `IoError`). |
