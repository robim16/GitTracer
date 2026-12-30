# Phase 0 Research & Design Decisions (`SPEC-005`)

**Feature**: `005-hybrid-rag-causal-explain` | **Date**: 2026-12-30

Todas las dudas de alcance, errores y reglas de negocio fueron resueltas previamente con el usuario antes de redactar [spec.md](./spec.md). Este documento consolida las decisiones técnicas internas necesarias para implementar la especificación con cero dependencias adicionales y alineamiento total con `SPEC-001..004`.

---

## 1. Estrategia de Prefiltro Duro y Recuperación Híbrida

- **Decision**: Aplicar un pipeline de dos etapas estrictamente determinista:
  1. **Construcción del conjunto permitido de candidatos (`allowed_commits` y `target_file_ids`)** mediante SQLite aplicando la intersección `AND` de `path` (resuelto en `file_path_history` cuando `follow_renames = true`), `author` (coincidencia insensible a mayúsculas sobre `author_name` o `author_email`) y `[from, to]` (UTC inclusivo).
  2. **Puntuación multi-señal únicamente sobre el conjunto permitido**:
     - `vector`: similitud coseno proveniente de `VectorStore::search` mapeada a `[0.0, 1.0]` (`max(0.0, cosine)`), tomando el mejor score entre `commit_message` y `diff_summary` asociados al commit/archivo (en modo sin vectores esta señal no aplica y se renormalizan las restantes).
     - `structural`: combinación acotada de coincidencia estructural por filtro exacto (`path`/`author`/rango) y coincidencia léxica normalizada por tokens de la query sobre `message_subject`, `message_body`, `path_at_commit` y `diff_summary` truncado.
     - `lineage`: `1.0` cuando el candidato pertenece al `file_id` resuelto por `--path` (o comparte `file_id` en `related_commits`), `0.0` cuando no aplica/no coincide.
     - `temporal`: decaimiento suave basado en proximidad UTC respecto al extremo superior de la ventana `[from, to]` (o respecto al commit más reciente indexado cuando no hay ventana explícita).
- **Rationale**: Garantiza **0% de contaminación cruzada** (RN-04) incluso si un commit de otro archivo tiene similitud vectorial muy alta, y evita `top_k` truncado prematuro que oculte coincidencias válidas al filtrar por un `path` pequeño.
- **Alternatives considered**:
  - *Post-filtrado tras `VectorStore::search(top_k)`*: descartado porque un archivo con pocos commits puede quedar completamente fuera del `top_k` global, produciendo falsos `"no encontrado"`.
  - *Mezcla aditiva sin renormalizar*: descartado porque penalizaría injustamente consultas sin vectores (`no_vectors`) o sin filtro de linaje.

## 2. Renormalización de Pesos y Umbrales de Confianza

- **Decision**:
  - Pesos base por defecto: `SignalWeights { vector: 0.55, structural: 0.25, lineage: 0.15, temporal: 0.05 }`.
  - Si una señal no está activa para la consulta actual (p. ej. `vector` cuando `index_state == no_vectors`, `lineage` cuando no hay `path` ni `file_id` de referencia), su peso pasa a `0.0` y los pesos restantes se dividen por su suma para totalizar `1.0`.
  - Umbrales de confianza:
    - `high`: `top_score >= 0.75` AND (`top.partial_scores.vector >= 0.50` OR `top.partial_scores.structural >= 0.50`) AND índice no está `stale`.
    - `medium`: `0.45 <= top_score < 0.75`, OR (`top_score >= 0.75` AND índice está `stale`).
    - `low`: `items.is_empty()` OR `top_score < 0.45` OR índice `empty` sin evidencia suficiente.
- **Rationale**: Respeta fielmente `RN-01` y `RN-02` aprobadas por el usuario y garantiza transparencia exponiendo `weights_used` en `RetrievalResult`.
- **Alternatives considered**:
  - *Pesos configurables por archivo en v1*: pospuesto; no se requiere en `SPEC-005` y añade superficie innecesaria.

## 3. Verificación Anti-Alucinación y Degradación de Índice

- **Decision**:
  - Antes de ensamblar cada `Evidence`, se valida contra los registros ya recuperados de SQLite (`commits` y `commit_files`) que `commit_hash`, `path_at_commit` y `file_id` existan realmente en el repositorio.
  - Cuando no existe base SQLite (`open_read_only_if_exists == None`) → `CoreError::NotIndexed`.
  - Cuando la base existe con `0` commits → `RetrievalResult` con `status: IncompleteIndex`, `index_state: Empty`, `confidence: Low`, `items: []`, `message: "índice incompleto: el repositorio aún no contiene commits indexados."`.
  - Cuando la base existe con commits pero `0` embeddings (o esquema `< 4`) → `index_state: NoVectors`, degrada a `structural` + `lineage` + `temporal` con pesos renormalizados; si hay coincidencias insuficientes o vacías responde `status: IncompleteIndex` / `message: "índice incompleto..."`.
  - Cuando `vector_index_meta` existe y no coincide con `(provider_id, model, dims)` solicitados → `CoreError::VectorIndexIncompatible` (sin mezclar espacios).
  - Cuando el índice está `stale` → `index_state: Stale`, `stale_reason: Some(...)`, y `confidence` acotado a `Medium` como máximo.
- **Rationale**: Cumple `RN-03` y todos los escenarios de la User Story 3.

## 4. Parsing ISO-8601 UTC Sin Nuevas Dependencias

- **Decision**: Implementar `parse_iso8601_to_utc(raw: &str) -> Result<String, CoreError>` y `parse_iso8601_to_unix_seconds(raw: &str) -> Result<i64, CoreError>` en `crates/gittracer-core/src/time_utc.rs` usando aritmética entera saturante (`days_from_civil`), aceptando:
  - `YYYY-MM-DD` (interpretado como `00:00:00Z` para `from` o `23:59:59Z` si se especifica en `parse_date_bound_utc(..., end_of_day = true)` para `to`).
  - `YYYY-MM-DDTHH:MM:SSZ`
  - `YYYY-MM-DDTHH:MM:SS+HH:MM` / `YYYY-MM-DDTHH:MM:SS-HH:MM` (normalizado a UTC).
  Rechaza fechas imposibles (p. ej. `2026-02-30`), offsets fuera de rango o formatos sin zona explícita en timestamps completos con `CoreError::InvalidDateRange`.
- **Rationale**: Mantiene el binario liviano, respeta `gittracer-architecture` (sin añadir crates externos innecesarios) y reutiliza `format_unix_seconds_utc` ya probado.
- **Alternatives considered**:
  - *Añadir `chrono` o `time`*: innecesario para el formato estricto que ya maneja `time_utc.rs`.

## 5. Resolución de `related_commits`

- **Decision**: `RelatedTarget` acepta dos variantes tipadas: `Commit { hash }` y `Path { path, follow_renames }`.
  - Para `Commit`: valida hash (`validate_commit_hash`), resuelve en SQLite (`CommitNotFound` si no existe), excluye el propio commit del resultado, y puntúa el resto de commits del repo combinando solapamiento de `file_id`, similitud vectorial del mensaje (si existen vectores) y cercanía temporal UTC.
  - Para `Path`: normaliza ruta (`normalize_repo_relative_path`), resuelve `file_id` en `file_path_history`/`files` (`PathNotFound` si no existe), y puntúa otros commits que comparten ese `file_id` o muestran alta similitud vectorial y cercanía temporal con su evolución.
  - Orden determinista y recorte a `limit` (`1..=50`, default `10`).
- **Rationale**: Cubre ambos casos pedidos en la User Story 4 reutilizando la misma infraestructura de `scoring.rs` y `VectorStore`.

## 6. Alineamiento de Exit Code para `VectorIndexIncompatible`

- **Decision**: Actualizar `crates/gittracer-cli/src/exit_codes.rs` para mapear `CoreError::VectorIndexIncompatible(..)` a `EXIT_NOT_FOUND_OR_UNSUPPORTED` (`2`) en lugar de `1`, alineándolo con lo aprobado en `SPEC-005` (`NotIndexed`, `PathNotFound`, `CommitNotFound` y `VectorIndexIncompatible` retornan `2`).
- **Rationale**: Coherencia exacta con el contrato aprobado en [spec.md](./spec.md) y actualización del unit test existente en `exit_codes.rs`.

## 7. Rendimiento y Complejidad

- **Decision**: Evitar consultas SQL `N+1` por commit/archivo en el engine híbrido:
  - Cargar los commits candidatos filtrados en una sola consulta SQL.
  - Cargar `commit_files` de los candidatos en una sola consulta indexada por `repo_id` (o en lotes acotados).
  - Ejecutar `VectorStore::search` una sola vez para el vector de consulta y cruzar scores en `HashMap` en memoria (`O(C)` lineal sobre candidatos).
- **Rationale**: Garantiza cumplimiento de `SC-006` (`< 1s` en fixtures medianos) sin regresiones `O(n^2)`.
