# Quickstart Validation Guide: SPEC-003

## Requisitos previos

- Toolchain Rust estable y Python 3.
- Directorio temporal para aislar el índice local (`GITTRACER_DATA_DIR`).

## 1. Generar fixture determinista `with-renames`

```powershell
python fixtures/repos/generate_with_renames.py
```

Verificar en dos corridas consecutivas que los hashes coinciden con `fixtures/repos/with-renames.manifest.json`.

## 2. Compilar y ejecutar tests

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo build --release
```

## 3. Smoke test CLI de extremo a extremo

```powershell
$env:GITTRACER_DATA_DIR = "$env:TEMP\gittracer-spec003-smoke"
.\target\release\gittracer.exe index --repo fixtures/repos/with-renames --full --json
.\target\release\gittracer.exe history pkg/core/c.txt --repo fixtures/repos/with-renames
.\target\release\gittracer.exe history src/a.txt --repo fixtures/repos/with-renames --json
.\target\release\gittracer.exe history src/a.txt --repo fixtures/repos/with-renames --no-follow --json
```

### Resultados esperados
- `gittracer index --full` retorna exit `0` y crea `index.db` en `GITTRACER_DATA_DIR` (nunca en `.git`).
- `history pkg/core/c.txt` y `history src/a.txt` comparten el mismo `file_id` y muestran la cadena `A → B → C` destacando cada evento `rename`.
- `history src/a.txt --no-follow` solo muestra los commits donde el archivo estuvo exactamente en `src/a.txt`.
- Una ruta inexistente retorna exit `2` con `PathNotFound` en `stderr` y `stdout` vacío.
- `gittracer status` y `git status` en `fixtures/repos/with-renames` confirman que no se modificó `.git` ni el working tree.
