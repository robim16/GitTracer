# Data Model — `SPEC-007` (`007-module-evolution-ownership`)

**Schema Version**: `v5` → `v6` (`CURRENT_SCHEMA_VERSION = 6`, migración forward-only `006_modules_and_clusters`)

---

## Nuevas Tablas SQLite (Migración v6)

### `module_index_meta`
Almacena la huella determinista de las reglas con las que se construyeron `modules` y `commit_modules` para validar consistencia en indexaciones incrementales.

| Columna | Tipo | Restricciones | Descripción |
|---|---|---|---|
| `repo_id` | `TEXT` | `PRIMARY KEY`, `FK -> repositories(id) ON DELETE CASCADE` | Repositorio dueño del índice |
| `rules_fingerprint` | `TEXT` | `NOT NULL` | Hash SHA-256 canónico de las reglas efectivas |
| `heuristic_version` | `INTEGER` | `NOT NULL CHECK (heuristic_version >= 1)` | Versión de la heurística ADR-03 (`1`) |
| `config_json` | `TEXT` | `NOT NULL` | Snapshot JSON serializado de las reglas aplicadas |
| `updated_at` | `TEXT` | `NOT NULL` | Timestamp UTC ISO-8601 de la última escritura |

### `modules`
Inventario de módulos explícitos, heurísticos y módulo reservado `root`.

| Columna | Tipo | Restricciones | Descripción |
|---|---|---|---|
| `module_id` | `TEXT` | `PRIMARY KEY` | Hash determinista `mod-<16hex>` |
| `repo_id` | `TEXT` | `NOT NULL`, `FK -> repositories(id) ON DELETE CASCADE` | Repositorio |
| `name` | `TEXT` | `NOT NULL` | Nombre normalizado (ej. `root`, `docs`, `crates/auth`) |
| `path_prefix` | `TEXT` | `NOT NULL` | Prefijo normalizado (`""` para `root`, `"docs/"`, `"crates/auth/"`) |
| `is_root` | `INTEGER` | `NOT NULL DEFAULT 0 CHECK (is_root IN (0, 1))` | `1` solo para el módulo reservado `root` |
| `source` | `TEXT` | `NOT NULL CHECK (source IN ('explicit', 'heuristic', 'root'))` | Origen de la definición |
| `UNIQUE(repo_id, name)` | — | Constraint | Garantiza nombres únicos por repositorio |

### `commit_modules`
Relación N:M entre commits y módulos afectados.

| Columna | Tipo | Restricciones | Descripción |
|---|---|---|---|
| `commit_hash` | `TEXT` | `NOT NULL`, `FK -> commits(hash) ON DELETE CASCADE` | Commit |
| `module_id` | `TEXT` | `NOT NULL`, `FK -> modules(module_id) ON DELETE CASCADE` | Módulo tocado |
| `PRIMARY KEY (commit_hash, module_id)` | — | Constraint | Garantiza unicidad N:M por commit y módulo |

### `clusters`
Agrupaciones básicas deterministas de commits relacionados dentro de un módulo.

| Columna | Tipo | Restricciones | Descripción |
|---|---|---|---|
| `cluster_id` | `TEXT` | `PRIMARY KEY` | Hash determinista `clu-<16hex>` |
| `repo_id` | `TEXT` | `NOT NULL`, `FK -> repositories(id) ON DELETE CASCADE` | Repositorio |
| `module_id` | `TEXT` | `NOT NULL`, `FK -> modules(module_id) ON DELETE CASCADE` | Módulo al que pertenece el grupo |
| `label` | `TEXT` | `NOT NULL` | Etiqueta determinista (no LLM) |
| `window_days` | `INTEGER` | `NOT NULL CHECK (window_days >= 1)` | Ventana temporal usada (`7` por defecto) |
| `created_at` | `TEXT` | `NOT NULL` | Timestamp UTC ISO-8601 |

### `cluster_members`
Membresía ponderada de commits en un cluster.

| Columna | Tipo | Restricciones | Descripción |
|---|---|---|---|
| `cluster_id` | `TEXT` | `NOT NULL`, `FK -> clusters(cluster_id) ON DELETE CASCADE` | Cluster |
| `commit_hash` | `TEXT` | `NOT NULL`, `FK -> commits(hash) ON DELETE CASCADE` | Commit miembro |
| `score` | `REAL` | `NOT NULL CHECK (score >= 0.0 AND score <= 1.0)` | Score determinista de cohesión |
| `PRIMARY KEY (cluster_id, commit_hash)` | — | Constraint | Sin duplicados |

### Índices añadidos en v6
- `idx_modules_repo_name ON modules(repo_id, name)`
- `idx_commit_modules_module ON commit_modules(module_id, commit_hash)`
- `idx_clusters_repo_module ON clusters(repo_id, module_id)`
- `idx_cluster_members_commit ON cluster_members(commit_hash)`

---

## Modelos de Dominio Rust (`gittracer-core::model`)

- `ModuleSource`: `Explicit | Heuristic | Root` (`snake_case` en JSON)
- `ModuleRule`: `{ name: String, path_prefix: String }`
- `ModuleConfig`: `{ container_prefixes: Vec<String>, rules: Vec<ModuleRule>, cluster_window_days: u32 }`
- `ModuleSummary`: `{ module_id, name, path_prefix, is_root, source, commit_count, file_count }`
- `ModuleCommitEntry`: `{ hash, author_name, author_email, authored_at_utc, message_subject, is_merge, cross_module, touched_modules, files_in_module }`
- `ModuleClusterSummary`: `{ cluster_id, label, window_days, commit_hashes, scores }`
- `ModuleEvolution`: `{ api_version, module, from_utc, to_utc, commit_count, cross_module_commit_count, unique_file_count, unique_author_count, commits, clusters }`
- `OwnershipTarget`: `Module(String) | Path(String)`
- `OwnershipEntry`: `{ author_email, display_name, unique_commits, files_touched, commit_share_pct, file_touch_share_pct, ownership_score, first_commit_at_utc, last_commit_at_utc }`
- `OwnershipSummary`: `{ api_version, target_kind, target, from_utc, to_utc, total_commits, total_file_touches, authors }`

---

## Invariantes de Integridad y Transiciones

1. **Upgrade v5 → v6**: Solo crea las 5 tablas nuevas + índices y actualiza `repositories.index_version = 6` y `PRAGMA user_version = 6`, preservando íntegramente `commits`, `files`, `commit_files`, `file_path_history`, `embeddings`, `embedding_cache`, `vector_index_meta` y `pending_previews`.
2. **Backfill post-migración**: Una base migrada de v5 a v6 sin `module_index_meta` no rompe `open_repo` ni `index_status`; al ejecutar `reindex(Full)` (o recomputación explícita) se pueblan `modules`, `commit_modules`, `clusters` y `cluster_members`.
3. **Idempotencia**: Reindexar `Full` reemplaza atómicamente los registros de módulos/clusters dentro de la transacción de indexación. Reindexar `Incremental` solo inserta `commit_modules` nuevos (`INSERT OR IGNORE`) y regenera los clusters de los módulos afectados.
