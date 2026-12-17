# Quickstart Validation Guide: SPEC-002 — Indexador de Historial en SQLite

**Feature**: `002-sqlite-history-indexer`  
**Prerequisites**: Rust toolchain (`rustc` >= 1.82, `cargo`), Python 3.12+, entorno local Windows/Linux/macOS offline.

---

## 1. Preparar fixtures deterministas

```powershell
python fixtures/repos/generate_simple_linear.py --verify
python fixtures/repos/generate_merge_commit.py --verify
```

Ambas ejecuciones deben terminar con código `0` y coincidir con [simple-linear.manifest.json](file:///c:/Users/andre/OneDrive/Desktop/GitTracer/fixtures/repos/simple-linear.manifest.json) y `fixtures/repos/merge-commit.manifest.json`.

---

## 2. Compilar y validar compuerta completa (Tests + Linter + Formato + Release)

```powershell
.\scripts\ci-local.ps1
```

Valida:
1. Determinismo de fixtures (`simple-linear` y `merge-commit`).
2. `cargo fmt --all -- --check`.
3. `cargo clippy --workspace --all-targets -- -D warnings`.
4. `cargo test --workspace` (unit, migración `v1 -> v2`, corrupción/versión futura, integración real `git2` + SQLite, contratos Core API y procesos reales CLI).
5. `cargo build --release --workspace`.

---

## 3. Smoke Test CLI Manual (Aislado en `GITTRACER_DATA_DIR`)

```powershell
$env:GITTRACER_DATA_DIR = "$env:TEMP\gittracer-smoke-spec002"

# 1) Verificar estado inicial de solo lectura (sin crear archivos)
cargo run -p gittracer-cli -- status --repo fixtures/repos/merge-commit --json

# 2) Indexar historial completo (incluye commit merge multipadre)
cargo run -p gittracer-cli -- index --repo fixtures/repos/merge-commit --json

# 3) Verificar estado actualizado tras indexación
cargo run -p gittracer-cli -- status --repo fixtures/repos/merge-commit --verbose

# 4) Verificar idempotencia (re-ejecución sin cambios no duplica commits)
cargo run -p gittracer-cli -- index --repo fixtures/repos/merge-commit --json
```

**Resultados esperados**:
- `gittracer status` previo reporta `"index_state": "not_indexed"` sin crear directorios en `$env:GITTRACER_DATA_DIR`.
- `gittracer index` sobre `merge-commit` reporta `6` commits indexados, `0` errores y `index.db` ubicado únicamente dentro de `$env:GITTRACER_DATA_DIR\repos\<repo_id>\` (nunca dentro de `.git`).
- La segunda corrida de `gittracer index` mantiene exactamente `6` commits sin duplicados.
- `fixtures/repos/merge-commit/.git` no contiene ningún archivo creado por gitTracer.
