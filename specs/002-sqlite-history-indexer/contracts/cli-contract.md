# Contract: CLI Interface (`gittracer-cli`) — SPEC-002

**Binary**: `gittracer` (`crates/gittracer-cli`)  
**API Dependency**: Consume exclusivamente `gittracer-core` (`CORE_API_VERSION = "0.2.0"`).

---

## 1. Subcomandos Activos en Etapa 1 (Parte 1)

Mantiene los comandos de `SPEC-001` (`open`, `status`) y añade `index`:

### `gittracer index [--full] [--no-wait]`
- **Target**: `--repo <PATH>` o `.` por defecto.
- **Banderas del subcomando**:
  - `--full`: fuerza `IndexMode::Full` (reconstruye el índice desde cero; permite recuperarse de estado `stale` o `IndexCorrupted`).
  - `--no-wait`: inicia el trabajo en segundo plano mediante worker desacoplado de `gittracer` y retorna de inmediato con el `job_id` en estado `"running"`.
- **Resolución automática sin `--full`**:
  - Consulta `index_status(target)` antes de lanzar `reindex`:
    - Si `index_state == NotIndexed`: invoca `reindex(target, IndexMode::Full)`.
    - Si `index_state == Indexed | Behind`: invoca `reindex(target, IndexMode::Incremental)`.
    - Si `index_state == Stale`: falla con `CoreError::StaleIndexRequiresFull` (exit code `1`).
    - Si `index_state == Indexing`: falla con `CoreError::IndexJobInProgress` (exit code `1`).
- **Comportamiento de salida (`stdout` / `stderr`)**:
  - **Sin `--no-wait` (default)**: espera finalización del job.
    - Si `job.status == Completed`: imprime resumen en español (modo, `job_id`, commits procesados, total indexados, `last_indexed_commit`, duración/fechas UTC; detalles técnicos extra con `--verbose`) o JSON único (`IndexStatus` + `job`) cuando `--json` está activo. Exit code `0`.
    - Si `job.status == Failed` / `Cancelled`: reporta el error por `stderr` (texto español o `ErrorEnvelope` JSON) con `stdout` vacío y exit code `10`.
  - **Con `--no-wait`**: imprime `IndexJobHandle` en español o JSON por `stdout` y termina con exit code `0`.

### `gittracer status` (Actualizado)
- Refleja en salida humana y `--json` el `index_state` real (`not_indexed`, `indexed`, `behind`, `stale`, `indexing`) obtenido en modo solo lectura.
- Con `--verbose` (y en `--json`), incluye detalles del estado de índice cuando existe (`last_indexed_commit`, `indexed_commits_count`, `stale_reason` si aplica).

### Subcomando interno oculto (`--internal-index-worker` / `clap(hide = true)`)
- Uso interno exclusivo de `--no-wait` para ejecutar el worker en un proceso hijo desacoplado sin exponerlo en `--help` y sin invocar al binario `git`.

---

## 2. Códigos de Salida Estables

| Exit Code | Origen | `stdout` | `stderr` |
|---|---|---|---|
| `0` | Operación exitosa (`open`, `status`, `index` completado o lanzado con `--no-wait`) | Texto español o JSON único válido | Vacío (`0` bytes) |
| `1` | Uso CLI inválido, `InvalidPath`, `StaleIndexRequiresFull`, `IndexJobInProgress` | Vacío (`0` bytes) | Mensaje español o `ErrorEnvelope` JSON |
| `2` | `RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `IndexJobNotFound` | Vacío (`0` bytes) | Mensaje español o `ErrorEnvelope` JSON |
| `3` | *(Reservado para `SPEC-006` preview/apply)* | — | — |
| `10` | `IndexCorrupted`, `UnsupportedSchemaVersion`, `PermissionDenied`, `IoError`, `GitError`, fallo de job en ejecución | Vacío (`0` bytes) | Mensaje español o `ErrorEnvelope` JSON |

- Se preservan sin cambios `--repo <PATH>`, `--json`, `--verbose`, `NO_COLOR`, `GITTRACER_DATA_DIR`, y el formato JSON de `ErrorEnvelope` en `stderr`.
