# Fixtures de Repositorios — gitTracer

Este directorio contiene los generadores deterministas y manifiestos de verificación para los repositorios Git de prueba utilizados en `SPEC-001`, `SPEC-002` y etapas posteriores.

> **Higiene de Git**: Las carpetas materializadas con `.git` interno (como `fixtures/repos/simple-linear/`, `fixtures/repos/merge-commit/`, `fixtures/repos/with-renames/`, `fixtures/repos/dirty-worktree/` y `fixtures/repos/multi-module/`) están excluidas en el `.gitignore` raíz para evitar repositorios Git anidados; los scripts generadores y manifiestos (`*.py`, `*.manifest.json`) sí se versionan.

## `simple-linear` (`SPEC-001`)

Repositorio lineal de un solo archivo (`notes.txt`) con 3 commits secuenciales sobre la rama `main`, autoría fija (`GitTracer Fixture <fixture@gittracer.dev>`), marcas UTC deterministas y working tree limpio.

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_simple_linear.py --verify
```

## `merge-commit` (`SPEC-002`)

Repositorio ramificado de 6 commits sobre `main` + rama `feature/payments` fusionada con `--no-ff` (`is_merge = true`, 2 padres), autoría fija (`GitTracer Fixture <fixture@gittracer.dev>`), marcas UTC deterministas y 3 archivos rastreados (`README.md`, `src/core.txt`, `src/payments.txt`).

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_merge_commit.py --verify
```

## `with-renames` (`SPEC-003`)

Repositorio determinista de 8 commits sobre `main` que cubre:
- Cadena de renames y movimientos entre directorios: `src/alpha.txt` → `lib/beta.txt` → `pkg/core/gamma.txt` (incluyendo edición menor con similitud > 50%).
- Archivo eliminado y recreado en la misma ruta (`ephemeral/notes.txt`), verificando dos `file_id` distintos.
- Copia de archivo sin eliminar el origen (`orig/template.txt` → `copy/template_copy.txt`), verificando que no se confunde con un rename.

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_with_renames.py --verify
```

## `dirty-worktree` (`SPEC-006`)

Repositorio determinista de 3 commits sobre `main` con working tree sucio controlado para validar advertencias `DirtyWorktree` y rechazo selectivo en `apply_*`:
- Archivo tracked modificado sin stagear: `src/tracked_dirty.txt`.
- Archivo tracked modificado y staged: `src/staged_file.txt`.
- Archivo sin rastrear (*untracked*): `untracked_note.txt`.
- Archivos limpios (incluyendo un test relacionado `tests/clean_test.txt`): `src/clean.txt`, `src/extra.txt`, `tests/clean_test.txt`.

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_dirty_worktree.py --verify
```

## `multi-module` (`SPEC-007`)

Repositorio determinista de 10 commits sobre `main` diseñado para validar ADR-03, evolución por módulo, ownership objetivo y clustering básico:
- Archivos en raíz (`root`): `README.md`, `Cargo.toml`.
- Módulos de segundo nivel bajo prefijo contenedor (`crates/`): `crates/auth`, `crates/billing`.
- Módulo de primer nivel: `docs`.
- Commits *cross-module*: `C5` (`crates/auth`, `crates/billing`) y `C7` (`docs`, `root`).
- Rename inter-módulo: `C8` (`crates/auth/src/tokens.rs` → `crates/billing/src/tokens.rs`).
- Múltiples autores: consolidación insensible a mayúsculas (`alice@gittracer.dev` / `Alice@GitTracer.dev`) y separación de emails distintos con el mismo nombre (`alice.alt@external.dev`).
- Ráfagas de commits relacionados dentro de ventana de 7 días UTC para clustering determinista (`crates/auth`: 1 cluster, `crates/billing`: 2 clusters, `docs`: 1 cluster, `root`: 0 clusters).

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_multi_module.py --verify
```
