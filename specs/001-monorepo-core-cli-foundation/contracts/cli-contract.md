# Contract: CLI Interface (`gittracer-cli`) — SPEC-001

**Binary**: `gittracer` (`crates/gittracer-cli`)  
**API Dependency**: Consume exclusivamente `gittracer-core` (`CORE_API_VERSION = "0.1.0"`).

---

## 1. Sinopsis y Flags Globales

```text
gittracer [GLOBAL_FLAGS] <COMMAND>

GLOBAL FLAGS:
  --repo <PATH>   Ruta al repositorio (por defecto: directorio de trabajo actual '.')
  --json          Emite salida estructurada JSON en stdout (o error JSON en stderr)
  --verbose       Amplía la salida humana con diagnóstico técnico (rutas canónicas, data_dir, flags)
  -h, --help      Muestra ayuda en español/estándar y sale con código 0
  -V, --version   Muestra versión de gittracer y CORE_API_VERSION y sale con código 0

ENVIRONMENT:
  NO_COLOR            Si está definida y no vacía, deshabilita colores ANSI en stdout y stderr
  GITTRACER_DATA_DIR  Sobrescribe el directorio base local de datos de la aplicación
```

---

## 2. Comandos de Etapa 0

### `gittracer open [path]`
- **Argumento**: `[path]` opcional. Si se omite, utiliza `--repo <PATH>` o `.` por defecto.
- **Validación de conflicto**: Si se pasan `[path]` posicional y `--repo <PATH>` simultáneamente con valores distintos, retorna error de uso con exit code **`1`** en `stderr`.
- **Acción**: Invoca `gittracer_core::open_repo(target)`.
- **Salida humana (`stdout`, sin `--json`)**:
  - Resumen en español con nombre del repositorio, identificador `repo_id`, raíz canónica, estado de workspace inicializado (`data_dir` en `--verbose`) e indicación de índice pendiente (Etapa 1).
- **Salida `--json` (`stdout`)**:
  ```json
  {
    "api_version": "0.1.0",
    "repo_id": "simple-linear-a1b2c3d4e5f6",
    "name": "simple-linear",
    "canonical_root": "/abs/path/to/simple-linear",
    "git_dir": "/abs/path/to/simple-linear/.git",
    "is_worktree": false,
    "data_dir": "/abs/data/gittracer/repos/simple-linear-a1b2c3d4e5f6",
    "opened_at_utc": "2026-12-13T20:00:00Z",
    "feature_flags": {
      "multimedia": false,
      "ci_diagnostics": false,
      "operator_mode": false
    }
  }
  ```

### `gittracer status`
- **Target**: Usa `--repo <PATH>` o `.` por defecto.
- **Acción**: Invoca `gittracer_core::repo_status(target)` en modo estrictamente solo lectura.
- **Salida humana (`stdout`, sin `--json`)**:
  - Por defecto (compacta, español):
    - Repositorio (`name`), estado del workspace local (`Inicializado` / `No inicializado`), índice (`Sin indexar (Etapa 1)`), rama/`HEAD` (`main @ abc1234` o `Rama inicial sin commits`), resumen del working tree (`Limpio` o conteos `staged`/`modificados`/`sin rastrear`).
  - Con `--verbose`:
    - Añade raíz canónica, ruta `.git`, `data_dir` asignado, `CORE_API_VERSION`, `feature_flags` (`desactivadas`) y lista ordenada de rutas internas normalizadas con `/`.
- **Salida `--json` (`stdout`)**:
  ```json
  {
    "api_version": "0.1.0",
    "repo_id": "simple-linear-a1b2c3d4e5f6",
    "name": "simple-linear",
    "canonical_root": "/abs/path/to/simple-linear",
    "git_dir": "/abs/path/to/simple-linear/.git",
    "is_worktree": false,
    "data_dir": "/abs/data/gittracer/repos/simple-linear-a1b2c3d4e5f6",
    "workspace_initialized": true,
    "index_state": "not_indexed",
    "head_branch": "main",
    "is_unborn": false,
    "is_detached": false,
    "head_commit": {
      "hash": "0123456789abcdef0123456789abcdef01234567",
      "short_hash": "0123456",
      "commit_time_utc": "2026-01-03T10:00:00Z"
    },
    "worktree": {
      "is_clean": true,
      "staged": 0,
      "modified": 0,
      "untracked": 0,
      "entries": []
    },
    "feature_flags": {
      "multimedia": false,
      "ci_diagnostics": false,
      "operator_mode": false
    },
    "checked_at_utc": "2026-12-13T20:00:00Z"
  }
  ```

---

## 3. Códigos de Salida y Flujos `stdout`/`stderr`

| Exit Code | Origen | `stdout` | `stderr` |
|---|---|---|---|
| `0` | Operación exitosa, `--help`, `--version` | Datos en español o JSON único válido | Vacío (0 bytes) |
| `1` | Uso CLI inválido (flags `clap`, conflicto `[path]`/`--repo`), `CoreError::InvalidPath` | Vacío (0 bytes) | Mensaje español o `ErrorEnvelope` JSON (`CliUsageError` / `InvalidPath`) |
| `2` | `CoreError::RepoNotFound`, `CoreError::BareRepositoryUnsupported` | Vacío (0 bytes) | Mensaje español o `ErrorEnvelope` JSON |
| `3` | *(Reservado para `SPEC-006` preview/apply)* | — | — |
| `10` | `CoreError::PermissionDenied`, `CoreError::IoError`, `CoreError::GitError` | Vacío (0 bytes) | Mensaje español o `ErrorEnvelope` JSON |

- **Regla `--json` + `--verbose`**: Cuando se combinan ambos flags, la salida en `stdout` sigue siendo exactamente un único objeto JSON válido sin líneas de texto adicional.
- **Regla `NO_COLOR`**: Si `NO_COLOR` está definida y no vacía, o si el stream de salida no es una TTY, no se emite ningún carácter de escape ANSI (`\x1b[`).
