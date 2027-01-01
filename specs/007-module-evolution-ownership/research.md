# Research & Design Decisions — `SPEC-007` (`007-module-evolution-ownership`)

**Fecha**: 2027-01-01  
**Spec**: [spec.md](file:///C:/Users/andre/OneDrive/Desktop/GitTracer/specs/007-module-evolution-ownership/spec.md)

---

## 1. Formato y ubicación de configuración explícita de módulos (ADR-03)

- **Decision**: Usar un archivo JSON opcional `modules.json` dentro del directorio de datos aislado del repositorio (`<data_dir>/<repo_id>/modules.json`), parseado con `serde_json` (dependencia ya presente en `gittracer-core`). No añadir dependencia `toml` en el MVP.
- **Rationale**:
  - Cumple el principio local-first y de no modificar repositorios ajenos ni escribir dentro de `.git`.
  - Mantiene cero dependencias nuevas en `crates/gittracer-core/Cargo.toml` (Constitución: evitar añadir dependencias sin justificación).
  - Permite que las pruebas y futuros consumidores (CLI/UI/MCP) generen o validen reglas con JSON tipado y determinista.
- **Alternatives considered**:
  - `.gittracer/modules.toml` versionado en el repo: descartado porque obliga a alterar repositorios de terceros y añade la dependencia `toml`.
  - Solo heurística fija: descartado porque no cubre proyectos con convenciones de carpetas personalizadas.

## 2. Cálculo determinista de `module_id` y `rules_fingerprint`

- **Decision**:
  - `module_id`: identificador determinista derivado del nombre normalizado del módulo (ej. `mod-<sha256_prefix_12(name)>` o slug normalizado; usar `sha256("module:" + name)[..16]` garantiza unicidad y estabilidad ante nombres con `/` como `crates/auth` sin colisiones entre `a-b` y `a/b`).
  - `rules_fingerprint`: hash SHA-256 canónico sobre `(heuristic_version = 1, sorted(container_prefixes), sorted(explicit_rules))`. Se persiste en `module_index_meta` (o tabla clave/valor dedicada en migración v6) para detectar cambios entre indexaciones.
- **Rationale**: `sha2` ya es dependencia directa de `gittracer-core`. La huella detecta cambios en reglas explícitas o prefijos contenedor en `O(r log r)` al iniciar `reindex(Incremental)`.
- **Alternatives considered**:
  - UUID aleatorio para `module_id`: descartado porque rompe idempotencia y diffs deterministas entre reindexaciones.
  - Comparar solo cantidad de reglas: descartado porque no detecta renombrados ni cambios de prefijo.

## 3. Regla `path → module` y atribución de renames inter-módulo

- **Decision**:
  - Normalizar ruta con separadores `/` y sin prefijo `./` ni `/` inicial.
  - Evaluar primero reglas explícitas (`path_prefix` normalizado terminado en `/` o coincidencia exacta de archivo); si coinciden varias, gana la de mayor longitud en bytes (**longest prefix match**).
  - Fallback heurístico:
    1. Si no contiene `/` → módulo `root` (`path_prefix = ""`, `is_root = true`, `source = "root"`).
    2. Si el primer segmento está en `container_prefixes` (default: `["crates", "packages", "apps"]`) y existen al menos 3 segmentos (es decir, `container/<mod>/<file>`): módulo `<container>/<mod>` (`path_prefix = "<container>/<mod>/"`, `source = "heuristic"`).
    3. En cualquier otro caso: primer segmento `<dir>` (`path_prefix = "<dir>/"`, `source = "heuristic"`).
  - En un cambio `change_type = 'rename'` de `old_path` a `new_path`, el mapeo para `commit_modules` se aplica sobre `path_at_commit` (`new_path`), preservando el linaje histórico en `file_path_history` por `file_id`.
- **Rationale**: Evita duplicar artificialmente un commit de movimiento en el módulo origen cuando el cambio pertenece conceptualmente al destino, sin perder trazabilidad del archivo.

## 4. Fórmula de ownership y normalización de identidad

- **Decision**:
  - Agrupar por `author_email.trim().to_ascii_lowercase()`.
  - `display_name`: `author_name` del commit más reciente (`authored_at` máximo, desempate por `hash` descendente) dentro del conjunto consultado.
  - Por cada autor:
    - `unique_commits`: cantidad de commits distintos del autor dentro del alcance (`module` o `file_id` de `path`) y rango UTC.
    - `files_touched`: cantidad de entradas `(commit_hash, path_at_commit)` del autor dentro del alcance y rango UTC.
    - `commit_share_pct = (unique_commits / total_commits) * 100.0` (0.0 si `total_commits == 0`).
    - `file_touch_share_pct = (files_touched / total_file_touches) * 100.0` (0.0 si `total_file_touches == 0`).
    - `ownership_score = 0.5 * commit_share_pct + 0.5 * file_touch_share_pct`.
  - Orden determinista de resultados: `ownership_score DESC`, `unique_commits DESC`, `author_email ASC`.
- **Rationale**: Objetivo, trazable, sin decaimiento arbitrario ni dependencias de `git blame` de líneas (que queda en `SPEC-014`).

## 5. Agrupación básica de commits relacionados (`clusters` / `cluster_members`)

- **Decision**:
  - Para cada módulo con commits en el índice, ordenar sus commits por `(authored_at ASC, hash ASC)`.
  - Aplicar *single-linkage* determinista dentro de una ventana temporal por defecto de `DEFAULT_CLUSTER_WINDOW_DAYS = 7` días UTC: un commit `c` se une al grupo activo si `(c.authored_at - last_member.authored_at) <= 7 días` **y** comparte al menos un `file_id` con algún miembro del grupo.
  - Solo se persisten grupos con `>= 2` commits como `Cluster`.
  - `cluster_id`: `clu-<sha256_prefix_16(module_id + ":" + sorted_hashes.join(","))>`.
  - `label`: etiqueta determinista corta sin LLM (ej. `"<module> · <shared_file_basename> (<n> commits)"` o `"<module> · <n> commits relacionados"`).
  - `score` en `cluster_members`: `0.5 * temporal_proximity + 0.5 * file_overlap_ratio`, acotado en `[0.0, 1.0]`.
- **Rationale**: Determinista, offline, `O(n * k)` muy rápido en memoria por módulo, totalmente idempotente en reindexaciones repetidas y alineado con `SPEC-007` (sin grafos ni LLM).

## 6. Alineación de exit codes con `crates/gittracer-cli/src/exit_codes.rs`

- **Decision**:
  - `ModuleNotFound` → `EXIT_NOT_FOUND_OR_UNSUPPORTED` (`2`)
  - `InvalidModuleConfig` → `EXIT_USAGE_OR_VALIDATION` (`1`)
  - `StaleIndexRequiresFull` → mantiene `EXIT_USAGE_OR_VALIDATION` (`1`), respetando el contrato ya probado desde `SPEC-002`.
  - `NotIndexed` (`2`), `PathNotFound` (`2`), `InvalidDateRange` (`1`), `GitError`/`IoError` (`10`) sin cambios.
- **Rationale**: Cero regresiones sobre tests de contrato previos de `SPEC-001..SPEC-006`.
