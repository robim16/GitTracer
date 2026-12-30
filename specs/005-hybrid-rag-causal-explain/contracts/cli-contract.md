# CLI Contract: `gittracer explain` (`SPEC-005`)

**Binary**: `gittracer` (`crates/gittracer-cli`)

---

## 1. Sintaxis

```text
gittracer explain <QUERY> [OPTIONS]
```

### Argumentos y flags

| Argumento / Flag | Obligatorio | Descripción |
|---|---|---|
| `<QUERY>` | Sí | Consulta en lenguaje natural (entre comillas si tiene espacios). |
| `--path <PATH>` | No | Filtra por ruta relativa al repo (sigue renames vía `file_id` por defecto). |
| `--author <AUTHOR>` | No | Filtra por nombre o correo de autor (insensible a mayúsculas). |
| `--from <ISO_UTC>` | No | Fecha/hora inicial inclusiva (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SSZ` o offset explícito). |
| `--to <ISO_UTC>` | No | Fecha/hora final inclusiva (debe cumplir `from <= to`). |
| `--limit <N>` | No | Máximo de evidencias a devolver (`1..=50`, default `10`). |
| `--repo <PATH>` | No | Global: ruta del repositorio objetivo (default `.`). |
| `--json` | No | Global: salida o error en JSON por `stdout` / `stderr`. |
| `--verbose` | No | Global: incluye `partial_scores`, `weights_used` y metadatos extendidos en salida humana. |

Respeta `NO_COLOR`. No muta disco ni `.git`.

---

## 2. Formato de salida

### Salida humana (`--json` desactivado)

- **Con resultados**:
  - Cabecera: `Confianza: <baja|media|alta> | Estado: <ok|no encontrado|índice incompleto> | Índice: <fresh|stale|empty|no_vectors>`
  - Si `index_state == stale`, aviso explícito por `stderr` (`Advertencia: el índice está desactualizado (stale)...`).
  - Lista numerada de evidencias:
    - Hash corto (7 chars), fecha UTC, autor (`author_name`), `path_at_commit` (si aplica), `score` y `source`.
    - Fragmento real acotado.
    - Con `--verbose`: `partial_scores` (`vector`, `structural`, `lineage`, `temporal`) y `weights_used`.
- **Sin resultados (`not_found` / `incomplete_index`)**:
  - Imprime claramente `"no encontrado"` o `"índice incompleto"` con `Confianza: baja` por `stdout` y termina con **exit `0`**.

### Salida JSON (`--json`)

- Éxito: serializa `RetrievalResult` completo en `stdout` con **exit `0`** (incluyendo `items: []` cuando no hay coincidencias).
- Error: serializa `ErrorEnvelope` en `stderr` con el exit code correspondiente.

---

## 3. Exit Codes

| Code | Errores / Escenarios |
|---|---|
| `0` | Consulta exitosa (incluye resultado vacío `"no encontrado"` o `"índice incompleto"` cuando el índice existe). |
| `1` | Error de uso/argumentos, `InvalidQuery`, `InvalidDateRange`, `InvalidPath`, `InvalidCommitHash`, `limit` fuera de rango. |
| `2` | `RepoNotFound`, `BareRepositoryUnsupported`, `NotIndexed`, `PathNotFound`, `CommitNotFound`, `VectorIndexIncompatible`. |
| `10` | `IoError`, `PermissionDenied`, `GitError`, `IndexCorrupted`, `UnsupportedSchemaVersion`, `EmbeddingProviderError`, `VectorStoreError`. |
