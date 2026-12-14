# Contract: Deterministic Fixture `simple-linear` — SPEC-001

**Location**: `fixtures/repos/`  
**Generator Script**: `fixtures/repos/generate_simple_linear.py` (versionado en Git)  
**Materialized Path**: `fixtures/repos/simple-linear/` (excluido en `.gitignore` por contener `.git` interno)

---

## 1. Especificación del Historial Determinista

El fixture `simple-linear` representa un repositorio Git lineal limpio con 1 archivo rastreado (`notes.txt`) y 3 commits secuenciales sobre la rama `main`:

| Orden | Mensaje | Archivo | Autor y Committer | Fecha UTC |
|---|---|---|---|---|
| Commit 1 (root) | `chore: initialize project notes` | `notes.txt` (`v1`) | `GitTracer Fixture <fixture@gittracer.dev>` | `2026-01-01T10:00:00Z` |
| Commit 2 | `feat: add initial causal note` | `notes.txt` (`v2`) | `GitTracer Fixture <fixture@gittracer.dev>` | `2026-01-02T10:00:00Z` |
| Commit 3 (`HEAD`) | `docs: clarify linear milestone` | `notes.txt` (`v3`) | `GitTracer Fixture <fixture@gittracer.dev>` | `2026-01-03T10:00:00Z` |

---

## 2. Invariantes de Determinismo

1. **Line endings LF fijos**: El contenido de `notes.txt` y objetos escritos al repositorio usa `\n` (`LF`) explícito y `core.autocrlf = false` local en el fixture para que los SHA-1 de Git sean idénticos en Windows, Linux y macOS.
2. **Sin dependencias de reloj ni configuración global del usuario**: El generador sobrescribe `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`, `GIT_AUTHOR_DATE`, `GIT_COMMITTER_NAME`, `GIT_COMMITTER_EMAIL`, `GIT_COMMITTER_DATE` y limpia variables `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM` (o pasa `-c user.name=...`) para aislar completamente la generación.
3. **Working tree limpio**: Tras el tercer commit, no existen archivos sin rastrear, modificados ni staged (`worktree.is_clean == true`).
4. **Tests Rust offline sin shell-out en el Core**: La suite de pruebas de `gittracer-core` y `gittracer-cli` construye el mismo fixture en memoria/disco temporal vía `git2` (sin mockear `libgit2`) y valida la coincidencia exacta de hashes y estructura con `generate_simple_linear.py`.
