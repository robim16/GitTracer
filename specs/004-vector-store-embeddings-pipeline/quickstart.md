# Quickstart Validation Guide: SPEC-004

Esta guía permite verificar de extremo a extremo `SPEC-004` (store vectorial local, `diff_summary` truncado, proveedor determinista offline, caché, migración `v3 → v4` y rendimiento lineal).

## Prerrequisitos

- Toolchain Rust `>= 1.82` con `cargo`, `clippy` y `rustfmt`.
- Repositorios fixture ya generados en `fixtures/repos/` (`simple-linear`, `with-renames`, `merge-commit`).
- No se requiere conexión a internet ni API keys.

## Comandos de Validación

1. **Unit & Integration Tests (offline)**:
   ```powershell
   cargo test --workspace
   ```
   Valida:
   - Extracción y truncado determinista de `diff_summary` (4 KB / 100 líneas por archivo, 16 KB por commit, omisión de binarios).
   - Determinismo y normalización L2 de `DeterministicLocalProvider`.
   - Upsert idempotente, caché local por `(content_hash, provider_id, model, dims)` y búsqueda coseno en `SqliteVectorStore`.
   - Detección de `VectorIndexIncompatible` y `EmbeddingDimensionMismatch`.
   - Resiliencia ante fallo parcial del proveedor (fase relacional intacta y reanudación incremental).
   - Migración *forward-only* `v3 → v4` preservando commits, archivos y linaje `file_path_history`.
   - Escalamiento lineal sobre un fixture mediano (~200–300 commits).

2. **Lint, formato y compilación de producción**:
   ```powershell
   cargo fmt --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo build --release
   ```

3. **Smoke test rápido de CLI existente**:
   ```powershell
   .\target\release\gittracer.exe index --repo fixtures/repos/with-renames --full --json
   .\target\release\gittracer.exe history src/auth/session.rs --repo fixtures/repos/with-renames --json
   ```
   Esperado: exit code `0`, `index` completado sin errores y `history` intacto siguiendo renames.
