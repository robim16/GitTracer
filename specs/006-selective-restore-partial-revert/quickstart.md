# Quickstart Validation Guide (`SPEC-006`)

Guía para validar de extremo a extremo la Etapa 3 (`006-selective-restore-partial-revert`).

## Prerrequisitos

- Rust y Cargo instalados (`rustc`, `cargo`).
- Python 3 (para regenerar el fixture determinista `dirty-worktree` si es necesario).
- Fixtures disponibles en `fixtures/repos/`: `with-renames` y `dirty-worktree`.

## 1. Compilación, lint y pruebas automatizadas

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
```

Resultado esperado: compilación limpia sin warnings y todos los tests unitarios, de integración (`with-renames` y `dirty-worktree`), contrato `preview`/`apply` y CLI en verde.

## 2. Validación manual CLI (en una copia temporal del fixture)

1. Copiar `fixtures/repos/with-renames` a una carpeta temporal e indexarla:
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-with-renames> index --full
   ```
2. Ejecutar preview de restore (no modifica disco, exit code `0`):
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-with-renames> restore <current-path> --to <old-commit> --json
   ```
   Verificar que aparece `preview_id`, `expires_at_utc` y advertencia `rename_detected`.
3. Intentar `--apply` sin `--preview-id` (no modifica disco, exit code `3`):
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-with-renames> restore <current-path> --to <old-commit> --apply
   ```
4. Aplicar con el `preview_id` recibido (crea commit nuevo con `"asistido por gitTracer"` y motivo, exit code `0`):
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-with-renames> restore <current-path> --to <old-commit> --apply --preview-id <id> --message "Recuperar versión estable"
   ```
5. Reutilizar el mismo `preview_id` (exit code `3`, `ApplyRejected`):
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-with-renames> restore <current-path> --to <old-commit> --apply --preview-id <id>
   ```

## 3. Validación sobre `dirty-worktree`

1. Indexar una copia temporal de `fixtures/repos/dirty-worktree`:
   ```powershell
   cargo run -p gittracer-cli -- --repo <tmp-dirty> index --full
   ```
2. Ejecutar `preview` sobre el archivo limpio y sobre el archivo sucio: ambos deben retornar exit code `0` con warning `DirtyWorktree` sin tocar disco.
3. Ejecutar `apply` sobre el archivo sucio → debe fallar con exit code `3` (`DirtyWorktree`) sin hacer stash silencioso.
4. Ejecutar `apply` sobre un archivo limpio distinto → debe crear el commit solo con ese archivo dejando intactos el archivo tracked sucio, el staged y el untracked.

## 4. Nota de empaquetado NSIS

`N/A — shell Tauri aún no implementado (Etapa 5)`.
