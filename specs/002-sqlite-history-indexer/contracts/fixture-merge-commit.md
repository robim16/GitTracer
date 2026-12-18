# Contract: Deterministic Fixture `merge-commit` — SPEC-002

**Generator**: `fixtures/repos/generate_merge_commit.py`  
**Manifest**: `fixtures/repos/merge-commit.manifest.json`  
**Materialized Path (gitignored)**: `fixtures/repos/merge-commit/`

---

## 1. Propósito y Determinismo

Proporciona un repositorio Git real y pequeño con historial ramificado y al menos un commit merge multipadre para pruebas de integración reales con `git2` y SQLite (sin mockear `libgit2`). Dos ejecuciones limpias de `python fixtures/repos/generate_merge_commit.py` en cualquier entorno offline deben generar exactamente los mismos hashes SHA-1.

## 2. Parámetros Fijos

- **Rama principal**: `main`
- **Rama integrada**: `feature/payments` (fusionada con `--no-ff` y opcionalmente eliminada o conservada sin afectar el alcance `HEAD`)
- **Autor y committer constantes**: `GitTracer Fixture <fixture@gittracer.dev>`
- **Fechas UTC deterministas**: secuenciales desde `2026-02-01T10:00:00Z` en incrementos fijos de 1 día.
- **Topología mínima (6 commits)**:
  1. `C1` (raíz en `main`): `chore: initialize base repository` — agrega `README.md` y `src/core.txt`
  2. `C2` (padre `[C1]` en `main`): `feat: add core module baseline` — modifica `src/core.txt`
  3. `C3` (padre `[C1]` en `feature/payments`): `feat: add payments draft` — agrega `src/payments.txt`
  4. `C4` (padre `[C3]` en `feature/payments`): `fix: refine payments calculation` — modifica `src/payments.txt`
  5. `C5` (merge `--no-ff` en `main`, padres `[C2, C4]`): `merge: integrate feature/payments into main` — `is_merge = true`, net diff contra `parents[0]` (`C2`) refleja `add src/payments.txt`
  6. `C6` (padre `[C5]` en `main`, `HEAD`): `docs: document merged architecture` — modifica `README.md`

## 3. Verificación en CI Local

`python fixtures/repos/generate_merge_commit.py --verify` regenera en un directorio temporal o verifica el manifiesto asegurando coincidencia exacta del orden topológico, hashes de commits, hashes de padres del merge, rutas normalizadas y estado limpio del working tree.
