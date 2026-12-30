# Quickstart & Validation Guide (`SPEC-005`)

**Feature**: `005-hybrid-rag-causal-explain` | **Date**: 2026-12-30

Guía de verificación end-to-end para validar el motor híbrido y la CLI `gittracer explain` una vez implementadas las tareas de `tasks.md`.

---

## Prerrequisitos

- Toolchain Rust instalado (`cargo`, `rustc`).
- Repositorios fixture generados o disponibles bajo `fixtures/repos/` (`simple-linear`, `with-renames`, `merge-commit`).
- Contratos de referencia: [core-api-contract.md](./contracts/core-api-contract.md) y [cli-contract.md](./contracts/cli-contract.md).

## 1. Compilación y suite automatizada

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Resultado esperado**: 0 errores, 0 warnings críticos, todos los tests unitarios, de integración (`retrieval_integration.rs`) y CLI (`cli_explain.rs`) en verde sin acceso a red.

## 2. Validación CLI sobre un repositorio indexado

```powershell
# Indexar repositorio (ejemplo con fixture)
cargo run -p gittracer-cli -- --repo <ruta-fixture> index --full

# Consulta causal en lenguaje natural (salida humana y detallada)
cargo run -p gittracer-cli -- --repo <ruta-fixture> explain "auth rename" --verbose

# Consulta estructurada en JSON
cargo run -p gittracer-cli -- --repo <ruta-fixture> explain "initial" --json

# Filtro estricto por ruta (actual o histórica en with-renames) + rango UTC
cargo run -p gittracer-cli -- --repo <ruta-with-renames> explain "change" --path <ruta-historica> --from 2026-01-01 --to 2026-12-31 --json

# Consulta sin coincidencias (anti-alucinación: exit 0, items: [], confidence: low)
cargo run -p gittracer-cli -- --repo <ruta-fixture> explain "xyznonexistenttoken999" --json
```

## 3. Validación de errores esperados y exit codes

- Query vacía (`explain "   "`): exit `1`, error `InvalidQuery` en `stderr`.
- Rango invertido (`--from 2026-12-31 --to 2026-01-01`): exit `1`, error `InvalidDateRange` en `stderr`.
- Ruta inexistente (`--path no/existe.rs`): exit `2`, error `PathNotFound` en `stderr`.
- Repositorio sin indexar: exit `2`, error `NotIndexed` en `stderr`.

## 4. Criterios de verificación manual clave

1. Cada `commit_hash` y `path_at_commit` devuelto existe realmente en SQLite / `git log`.
2. Filtrar por ruta actual o histórica en `with-renames` retorna solo commits del mismo `file_id` (0% contaminación cruzada).
3. Al agregar un commit nuevo sin reindexar (`stale`), `gittracer explain` advierte por `stderr` y acota `confidence` a máximo `medium`.
4. Ninguna consulta modifica archivos del working tree ni `.git`.
