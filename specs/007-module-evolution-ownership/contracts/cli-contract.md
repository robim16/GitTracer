# CLI Contract — `SPEC-007` (`gittracer module`)

Subcomando nuevo en `crates/gittracer-cli`:

```text
gittracer module --list [--repo <path>] [--json]
gittracer module <name> [--from <UTC>] [--to <UTC>] [--repo <path>] [--json]
```

## Comportamiento y validación de argumentos

- `--list` y `<name>` son mutuamente excluyentes; si se omiten ambos o se pasan juntos → exit code `1` con mensaje en español por `stderr`.
- `--from` y `--to` solo se aceptan junto con `<name>` (si se usan con `--list` → exit code `1`).
- Respeta flags globales `--repo <path>`, `--json`, `--verbose` y variable de entorno `NO_COLOR`.
- Datos únicamente a `stdout`; errores y diagnósticos únicamente a `stderr`.

## Salida Humana (español)

### `gittracer module --list`
Lista tabular/compacta con nombre del módulo, origen (`explícito` / `heurístico` / `raíz`), prefijo, commits y archivos.

### `gittracer module <name>`
1. Cabecera: nombre, `module_id`, prefijo, origen y rango UTC aplicado.
2. Métricas: commits totales, commits *cross-module*, archivos únicos, autores únicos.
3. Ownership: tabla de autores (`email`, `nombre`, `commits`, `archivos`, `score %`).
4. Evolución: lista de commits con hash corto, fecha UTC, autor, asunto y marca `[cross-module: m1, m2]` cuando aplique.
5. Clusters básicos: grupos relacionados detectados (etiqueta, ventana, cantidad de commits).
6. Rango sin actividad: mensaje explícito `"Sin commits en el rango temporal consultado."` con exit code `0`.

## Salida JSON (`--json`)

- `gittracer module --list --json`:
  ```json
  {
    "api_version": "...",
    "modules": [ /* Vec<ModuleSummary> */ ]
  }
  ```
- `gittracer module <name> --json`:
  ```json
  {
    "api_version": "...",
    "evolution": { /* ModuleEvolution */ },
    "ownership": { /* OwnershipSummary */ }
  }
  ```
- Errores con `--json`: `ErrorEnvelope` estándar por `stderr` con el exit code correspondiente.

## Exit Codes

| Code | Condición |
|---|---|
| `0` | Éxito (incluido rango temporal válido sin actividad o módulo explícito vacío) |
| `1` | Uso inválido, `InvalidDateRange`, `InvalidModuleConfig`, `StaleIndexRequiresFull` |
| `2` | `RepoNotFound`, `NotIndexed`, `ModuleNotFound`, `PathNotFound` |
| `10` | `GitError`, `IoError`, `IndexCorrupted`, `UnsupportedSchemaVersion` |
