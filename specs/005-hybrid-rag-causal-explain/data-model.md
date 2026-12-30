# Data Model & Contracts (`SPEC-005`)

**Feature**: `005-hybrid-rag-causal-explain` | **Date**: 2026-12-30

`SPEC-005` **no introduce nuevas tablas SQLite ni migración v5**. Reutiliza íntegramente el esquema v4 consolidado en `SPEC-002..004`:
- `repositories`
- `commits` (`repo_id`, `hash`, `author_name`, `author_email`, `authored_at`, `message_subject`, `message_body`, `parent_hashes_json`, `is_merge`)
- `files` (`file_id`, `repo_id`, `current_path`, `first_seen_commit`, `last_seen_commit`, `is_deleted`)
- `commit_files` (`commit_hash`, `file_id`, `path_at_commit`, `old_path_at_commit`, `change_type`, `diff_summary`)
- `file_path_history` (`repo_id`, `file_id`, `path`, `start_commit`, `end_commit`)
- `index_jobs`
- `vector_index_meta`, `embeddings`, `embedding_cache`

A continuación se definen las entidades de dominio en memoria y contratos JSON serializables en `crates/gittracer-core/src/model.rs`.

---

## 1. Constantes de Recuperación

| Constante | Valor | Propósito |
|---|---|---|
| `DEFAULT_RETRIEVAL_LIMIT` | `10` | Cantidad máxima por defecto de resultados si no se pasa `limit`. |
| `MAX_RETRIEVAL_LIMIT` | `50` | Límite duro superior aceptado para `limit`. |
| `MAX_QUERY_LEN_BYTES` | `1024` | Longitud máxima permitida para `natural_language`. |
| `DEFAULT_WEIGHT_VECTOR` | `0.55` | Peso base de similitud vectorial. |
| `DEFAULT_WEIGHT_STRUCTURAL` | `0.25` | Peso base de coincidencia estructural/léxica. |
| `DEFAULT_WEIGHT_LINEAGE` | `0.15` | Peso base de linaje (`file_id`). |
| `DEFAULT_WEIGHT_TEMPORAL` | `0.05` | Peso base de señal temporal UTC. |
| `CONFIDENCE_HIGH_THRESHOLD` | `0.75` | Umbral mínimo de `score` para `confidence: high`. |
| `CONFIDENCE_MEDIUM_THRESHOLD` | `0.45` | Umbral mínimo de `score` para `confidence: medium`. |
| `STRONG_SIGNAL_THRESHOLD` | `0.50` | Mínimo en señal `vector` o `structural` requerido para `high`. |

---

## 2. Enums de Dominio

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalStatus {
    Ok,
    NotFound,
    IncompleteIndex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalIndexState {
    Fresh,
    Stale,
    Empty,
    NoVectors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceGranularity {
    Commit,
    CommitFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    Vector,
    Structure,
    Hybrid,
}
```

---

## 3. Estructuras de Entrada

### `RetrievalFilters`

| Campo | Tipo | Default | Reglas de validación |
|---|---|---|---|
| `path` | `Option<String>` | `None` | Si existe, normalizado con `normalize_repo_relative_path` y resuelto en `file_path_history`/`files` (`PathNotFound` si no existe). |
| `follow_renames` | `bool` | `true` | Cuando `true`, expande `path` al conjunto completo de rutas del mismo `file_id`. |
| `author` | `Option<String>` | `None` | Trim; si queda vacío se ignora o valida; coincidencia case-insensitive substring en `author_name` o `author_email`. |
| `from` | `Option<String>` | `None` | ISO-8601 UTC (`YYYY-MM-DD`, `...Z` o `±HH:MM`); `InvalidDateRange` si mal formada. |
| `to` | `Option<String>` | `None` | ISO-8601 UTC; si ambas existen se exige `from <= to` (`InvalidDateRange`). |
| `limit` | `Option<usize>` | `Some(10)` | Debe estar en `1..=50` si se especifica. |

### `RelatedTarget`

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RelatedTarget {
    Commit { hash: String },
    Path { path: String, #[serde(default = "default_true")] follow_renames: bool },
}
```

---

## 4. Estructuras de Salida

### `PartialScores` y `SignalWeights`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartialScores {
    pub vector: f64,      // [0.0, 1.0]
    pub structural: f64,  // [0.0, 1.0]
    pub lineage: f64,     // [0.0, 1.0]
    pub temporal: f64,    // [0.0, 1.0]
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SignalWeights {
    pub vector: f64,
    pub structural: f64,
    pub lineage: f64,
    pub temporal: f64,
}
```

**Invariante**: La suma de `weights_used` en un `RetrievalResult` es `1.0` (tolerancia flotante `1e-6`), excepto cuando no hay señales evaluables (`items` vacío por índice `empty`), en cuyo caso puede reflejar los pesos normalizados base.

### `Evidence`

| Campo | Tipo | Notas |
|---|---|---|
| `commit_hash` | `String` | Hash completo de 40 caracteres verificado en SQLite. |
| `commit_time` | `String` | Timestamp ISO-8601 UTC del commit. |
| `author_name` | `String` | Nombre real del autor en SQLite. |
| `author_email` | `String` | Correo real del autor en SQLite. |
| `is_merge` | `bool` | Indica si el commit es un merge. |
| `path_at_commit` | `Option<String>` | Ruta normalizada en ese commit (presente en `CommitFile` o cuando existe archivo coincidente). |
| `file_id` | `Option<String>` | Identificador estable de linaje en `files`. |
| `granularity` | `EvidenceGranularity` | `commit` o `commit_file`. |
| `source` | `EvidenceSource` | `vector`, `structure` o `hybrid` según señales activas con score `> 0`. |
| `fragment` | `String` | Texto real acotado del mensaje de commit o `diff_summary` truncado. |
| `score` | `f64` | Puntuación combinada en `[0.0, 1.0]`. |
| `partial_scores` | `PartialScores` | Desglose por señal. |

### `RetrievalResult`

| Campo | Tipo | Notas |
|---|---|---|
| `api_version` | `String` | Estampado con `CORE_API_VERSION`. |
| `repo_id` | `String` | ID determinista del repositorio. |
| `query` | `String` | Consulta normalizada (trimmed). |
| `items` | `Vec<Evidence>` | Ordenadas por `score DESC`, desempate determinista. |
| `confidence` | `ConfidenceLevel` | `low \| medium \| high`. |
| `status` | `RetrievalStatus` | `ok \| not_found \| incomplete_index`. |
| `message` | `String` | Mensaje en español (`"no encontrado"`, `"índice incompleto"`, etc.). |
| `index_state` | `RetrievalIndexState` | `fresh \| stale \| empty \| no_vectors`. |
| `stale_reason` | `Option<StaleReason>` | Presente si `index_state == stale`. |
| `weights_used` | `SignalWeights` | Pesos aplicados tras renormalización. |
| `total_candidates` | `usize` | Candidatos evaluados antes de aplicar `limit`. |

### `RelatedCommit`

| Campo | Tipo | Notas |
|---|---|---|
| `commit_hash` | `String` | Hash completo de 40 caracteres verificado en SQLite. |
| `commit_time` | `String` | Timestamp ISO-8601 UTC. |
| `author_name` | `String` | Nombre real del autor. |
| `author_email` | `String` | Correo real del autor. |
| `message_subject` | `String` | Asunto real del commit. |
| `shared_file_ids` | `Vec<String>` | `file_id`s compartidos con el target (ordenados). |
| `score` | `f64` | Puntuación de relación en `[0.0, 1.0]`. |
| `partial_scores` | `PartialScores` | Desglose de señales de relación. |
| `reasons` | `Vec<String>` | Etiquetas breves en español de por qué se relaciona (p. ej. `"mismo linaje de archivo"`, `"similitud semántica"`, `"cercanía temporal"`). |

---

## 5. Nuevas Variantes en `CoreError`

- `CoreError::InvalidQuery { reason: String }` — query vacía, solo espacios o supera `MAX_QUERY_LEN_BYTES` (CLI exit `1`).
- `CoreError::InvalidDateRange { from: Option<String>, to: Option<String>, reason: String }` — fecha mal formada o `from > to` (CLI exit `1`).
