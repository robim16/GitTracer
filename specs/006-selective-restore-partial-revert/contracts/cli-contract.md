# CLI Contract (`SPEC-006`)

## Subcomandos

### `gittracer restore`

```text
gittracer restore <path> --to <date|commit> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes] [--repo <path>] [--json] [--verbose]
```

### `gittracer revert-partial`

```text
gittracer revert-partial <commit> --paths <p1,p2> [--preview] [--apply] [--preview-id <id>] [--message <motivo>] [--create-branch <rama>] [--yes] [--repo <path>] [--json] [--verbose]
```

## Reglas de flags y comportamiento

| Combinación | Comportamiento | Exit code |
|---|---|---|
| Sin flags (o `--preview`) | Solo preview; imprime `DiffPreview` + `preview_id` + comando sugerido para aplicar. No muta disco. | `0` |
| `--yes` (sin `--apply`) | Igual que `--preview`. `--yes` nunca salta preview ni muta por sí solo. | `0` |
| `--apply` sin `--preview-id` | Genera y muestra preview sin mutar; escribe error en `stderr` indicando que se requiere `--preview-id`. | `3` |
| `--apply --preview-id <id>` | Revalida y aplica de forma no destructiva; imprime `ApplyResult` en `stdout`. | `0` |
| `--apply --preview-id <id>` (expirado/sucio/conflicto/consumido/`HEAD` cambiado) | No muta; error tipado en `stderr` (o `ErrorEnvelope` con `--json`). | `3` |
| Fecha `YYYY-MM-DD` ambigua | Error `AmbiguousDate` en `stderr` listando candidatos `(commit_hash, timestamp_utc, message_subject)`. | `1` |
| Path no encontrado / no indexado | Error `PathNotFound` / `NotIndexed` en `stderr`. | `2` |
| Error interno Git/Core/SQLite | Error `GitError` / `IoError` en `stderr`. | `10` |

## Salida

- **`stdout`**: `DiffPreview` o `ApplyResult` (humano en español por defecto respetando `NO_COLOR`, o JSON con `--json`).
- **`stderr`**: errores tipados y advertencias (nunca mezclados con JSON en `stdout`).

## Parsing de `--to`

- Si coincide con fecha `YYYY-MM-DD` o timestamp ISO-8601 con `Z`/`±HH:MM` → `RestoreTarget::Date`.
- En caso contrario → `RestoreTarget::Commit` (validado como hash hex `7..=40`).
