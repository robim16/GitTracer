# Feature Specification: Store Vectorial Local y Pipeline de Embeddings

**Feature Branch**: `feature/004-vector-store-embeddings-pipeline`

**Spec ID**: `SPEC-004` (`004-vector-store-embeddings-pipeline`)

**Etapa**: Etapa 2 — Knowledge queries + RAG v1 (Semanas 4–6)

**Precondición**: `SPEC-003` Done (`003-file-lineage-rename-tracking`, esquema SQLite `v3`).

**Skills de referencia**: `gittracer`, `gittracer-architecture`, `gittracer-knowledge-layer`, `gittracer-database`, `gittracer-tests`.

**Created**: 2026-12-29

**Status**: Draft (decisiones ADR-01 y ADR-02 cerradas; listo para `/speckit-plan`)

**Input**: Cierre de las decisiones arquitectónicas abiertas de store vectorial principal (`sqlite-vec` vs `LanceDB`) y estrategia de modelo de embeddings por defecto + caché local; definición del contrato `VectorStore`, almacenamiento `embeddings` por repositorio, extracción acotada de `diff_summary` truncado (evitando indexar diffs completos masivos en monorepos y regresiones `O(n²)`), abstracción de proveedor de embeddings desacoplada de vendors (mock determinista offline en tests sin red y envío únicamente de fragmentos mínimos por privacidad), e integración al pipeline de indexación full e incremental.

---

## Valor Causal y Alineación Constitucional

Esta especificación habilita la base semántica del pilar **Pasado** del producto: convierte los mensajes de commit y resúmenes acotados de diffs en representaciones vectoriales persistidas localmente por repositorio, preparando el terreno para la recuperación híbrida multi-granular de `SPEC-005` (`explain_query`). No agrega funcionalidad de cliente Git genérico ni acopla el motor central a ningún proveedor externo de LLM o embeddings.

---

## Decisiones Arquitectónicas Cerradas (ADRs)

### ADR-01 — Store vectorial principal (`sqlite-vec` embebido)

- **Decisión**: Se selecciona **`sqlite-vec` embebido en la misma base SQLite por repositorio** como backend principal de MVP, expuesto exclusivamente detrás del trait `VectorStore` en `gittracer-core`.
- **Justificación**:
  1. Preserva el principio **local-first** de un único archivo/workspace por repositorio bajo el directorio de datos de la aplicación (nunca dentro de `.git`).
  2. Garantiza atomicidad en backups, migraciones forward-only y limpieza al remover un repositorio (`remove_repo_index`).
  3. Evita mantener un proceso o almacén paralelo (`LanceDB`) y dependencias pesadas innecesarias en el MVP.
- **Vía de evolución**: Dado que el acceso queda estrictamente encapsulado detrás del trait `VectorStore`, en Post-MVP (`SPEC-019`) podrá incorporarse un backend alternativo (por ejemplo, `LanceDB`) sin alterar consumidores ni lógica de indexación.

### ADR-02 — Estrategia de modelo de embeddings por defecto y caché local

- **Decisión**:
  1. El motor `gittracer-core` **no acopla un vendor único** y **no exige API key para operar offline ni para pruebas**.
  2. El proveedor se resuelve mediante el trait abstracto `EmbeddingProvider`, configurable por variables de entorno fuera del repositorio (`GITTRACER_EMBEDDING_PROVIDER`, `GITTRACER_EMBEDDING_MODEL`, `GITTRACER_EMBEDDING_DIMS` y credenciales específicas del proveedor en `.env` / secret store).
  3. Para pruebas automatizadas y entornos offline sin proveedor configurado, existe un proveedor determinista local (`deterministic-local`) que produce vectores `f32` normalizados reproducibles entre ejecuciones y plataformas, sin realizar llamadas de red.
  4. **Política de caché local**: Toda generación de embedding se indexa/cachea por clave compuesta `(content_hash, provider_id, model, dims)` (donde `content_hash` es el hash `SHA-256` del texto normalizado), evitando recalcular vectores idénticos durante reindexaciones o entre commits con resúmenes equivalentes, y sin introducir TTL arbitrarios en el MVP (la invalidación se rige por cambios de contenido/modelo/dimensiones y la limpieza está ligada a `remove_repo_index`).

---

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Extracción acotada de `diff_summary` truncado (Priority: P1)

Como usuario de gitTracer que indexa un repositorio real (incluyendo archivos binarios, generados o cambios extensos), quiero que el pipeline extraiga y persista un resumen compacto y determinista (`diff_summary`) por archivo modificado sin almacenar ni incrustar diffs completos masivos, para mantener un índice rápido, acotado en disco y libre de degradaciones `O(n²)`.

**Why this priority**: Es prerequisito directo de privacidad, almacenamiento y rendimiento antes de generar cualquier embedding.

**Independent Test**: Indexar un repositorio fixture que incluya cambios de texto normales, un archivo binario y un diff de texto que exceda el límite configurado; verificar que `commit_files.diff_summary` contiene resúmenes truncados dentro del tope, metadato compacto para el binario y ninguna copia del contenido completo.

**Acceptance Scenarios**:

1. **Given** un commit que modifica un archivo de texto dentro del límite, **When** se ejecuta la indexación, **Then** `commit_files.diff_summary` guarda un resumen acotado con ruta, tipo de cambio y cabeceras/fragmentos representativos.
2. **Given** un commit que agrega o modifica un archivo binario, **When** se ejecuta la indexación, **Then** se omite el contenido binario y `diff_summary` registra únicamente un marcador compacto de archivo binario (sin bytes crudos).
3. **Given** un commit con un diff gigante que supera el límite por archivo o por commit, **When** se ejecuta la indexación, **Then** el resumen se trunca de forma determinista respetando ambos topes y marcando explícitamente que fue truncado.

---

### User Story 2 - Abstracción de proveedor de embeddings y generación determinista offline (Priority: P1)

Como desarrollador o usuario en entorno offline/CI, quiero ejecutar la indexación vectorial usando un contrato de proveedor desacoplado (`EmbeddingProvider`) con un proveedor determinista offline por defecto para pruebas, sin depender de acceso a red ni filtrar secretos o blobs completos.

**Why this priority**: Garantiza el principio local-first, independencia de vendors, privacidad y pruebas reproducibles sin red.

**Independent Test**: Ejecutar la indexación vectorial sobre `simple-linear` y `with-renames` usando el proveedor mock determinista; repetir la ejecución y comprobar vectores bit-a-bit idénticos, cero tráfico de red y persistencia correcta en el store vectorial.

**Acceptance Scenarios**:

1. **Given** dos ejecuciones independientes sobre el mismo repositorio con el proveedor determinista offline, **When** se generan los embeddings de mensajes y `diff_summary`, **Then** los vectores generados y normalizados son idénticos en ambas ejecuciones.
2. **Given** un commit con mensaje y archivos modificados, **When** el pipeline solicita embeddings al proveedor, **Then** únicamente recibe fragmentos acotados (mensaje de commit y `diff_summary` truncado), nunca blobs completos ni la base SQLite.
3. **Given** un entorno donde se solicita explícitamente un proveedor externo sin API key o configuración válida, **When** se invoca la indexación vectorial, **Then** el sistema retorna un error tipado (`EmbeddingProviderNotConfigured`) con mensaje en español sin exponer valores sensibles.

---

### User Story 3 - Persistencia vectorial por repositorio e indexación incremental idempotente (Priority: P1)

Como usuario cuyo repositorio crece con nuevos commits, quiero que la indexación incremental genere y persista únicamente los embeddings de los commits/resúmenes nuevos o modificados (reutilizando caché local cuando el contenido no cambió), y que ante una interrupción o fallo parcial pueda reanudarse sin duplicar registros ni corromper el índice relacional.

**Why this priority**: Asegura rendimiento escalable, resiliencia ante cortes/cuotas y consistencia de datos en `gittracer-core`.

**Independent Test**: Indexar `simple-linear` completo, agregar un commit nuevo y reejecutar en modo incremental; verificar que solo el nuevo commit genera nuevos embeddings, que los previos se reutilizan sin duplicados y que simular un fallo en mitad del proceso permite completar los faltantes en el siguiente intento.

**Acceptance Scenarios**:

1. **Given** un repositorio ya indexado con vectores al día, **When** se agrega un commit y se ejecuta indexación incremental, **Then** solo se calculan y persisten los embeddings del commit nuevo, sin duplicar entradas existentes.
2. **Given** una interrupción o fallo transitorio del proveedor de embeddings durante un job, **When** termina el intento, **Then** las tablas relacionales (`commits`, `files`, `commit_files`, `file_path_history`) quedan íntegras y el siguiente `reindex` retoma únicamente los objetos sin embedding vigente.
3. **Given** un repositorio removido mediante `remove_repo_index`, **When** se ejecuta la limpieza, **Then** se eliminan también sus vectores y entradas de caché asociadas al repositorio.

---

### User Story 4 - Protección ante cambio de modelo o dimensiones (Priority: P2)

Como usuario que cambia de proveedor, modelo o dimensionalidad de embeddings, quiero que gitTracer detecte la incompatibilidad respecto a los vectores ya persistidos y me impida mezclar silenciosamente espacios vectoriales distintos, preservando el índice relacional hasta reconstruir los vectores.

**Why this priority**: Evita corrupción semántica silenciosa en futuras consultas RAG (`SPEC-005`).

**Independent Test**: Indexar un repositorio con `model = A, dims = 64` y luego ejecutar una operación vectorial configurada con `model = B` o `dims = 128`; verificar que se detecta la incompatibilidad (`VectorIndexIncompatible` / `EmbeddingDimensionMismatch`) y que los commits relacionales permanecen intactos.

**Acceptance Scenarios**:

1. **Given** un índice con vectores generados con un modelo o dimensión previos, **When** se solicita una operación vectorial con un proveedor/modelo/dimensión diferente sin reconstruir, **Then** el sistema rechaza mezclar vectores y reporta un error tipado en español indicando que se requiere reconstrucción vectorial.
2. **Given** un proveedor que devuelve un vector con longitud distinta a `dims` esperada, **When** el pipeline valida la respuesta, **Then** descarta el lote afectado y retorna `EmbeddingDimensionMismatch`.

---

### User Story 5 - Migración forward-only y verificación de rendimiento mediano (Priority: P2)

Como usuario que actualiza gitTracer desde `SPEC-003` (esquema `v3`), quiero que la base SQLite se actualice de forma segura hacia `v4` conservando mi historial y linaje previos, y que la indexación vectorial de un repositorio mediano complete en tiempo lineal razonable sin regresiones `O(n²)`.

**Why this priority**: Protege datos existentes y cumple el requisito constitucional de migraciones probadas y rendimiento acotado.

**Independent Test**: Abrir una base de datos `v3` con datos reales de `with-renames`, aplicar la migración a `v4` y validar que todos los registros previos siguen accesibles; ejecutar un benchmark/test acotado sobre un fixture mediano (ej. ~200–300 commits) confirmando escalamiento aproximadamente lineal.

**Acceptance Scenarios**:

1. **Given** una base de datos SQLite existente en versión `v3`, **When** se abre con la nueva versión de `gittracer-core`, **Then** se migra de forma atómica a `v4` creando las estructuras vectoriales y de caché sin perder commits, archivos ni historial de renames.
2. **Given** un repositorio fixture mediano determinista, **When** se ejecuta indexación full con proveedor determinista offline, **Then** el tiempo y el número de invocaciones de diff/embedding crecen de forma lineal respecto al número de commits/archivos modificados (sin recorridos `O(n²)`).

---

## Casos Borde y Comportamientos Límite

1. **Archivos binarios y no-UTF8**: Se omiten de la extracción textual de diffs; `diff_summary` registra un marcador compacto (ej. tipo de cambio, ruta y marca de binario) sin intentar decodificar ni enviar bytes binarios al proveedor.
2. **Diffs gigantes o archivos generados/lockfiles**: El extractor trunca deterministamente a topes fijos (por defecto: máx. **4 KB / ~100 líneas por archivo** y máx. **16 KB por commit**), priorizando rutas y cabeceras de hunk (`@@`). Nunca se lee ni almacena el diff completo ilimitado en memoria ni en SQLite.
3. **Commit vacío o sin cambios textuales (ej. solo permisos o merge sin delta)**: Se genera embedding del mensaje de commit (si no está vacío) y no se falla por ausencia de `diff_summary`.
4. **Mensaje de commit vacío o solo espacios**: Se omite la llamada de embedding para `commit_message` sin generar vectores vacíos ni `NaN`.
5. **Cambio de proveedor, modelo o dimensiones (`dims`)**: Se bloquea la mezcla silenciosa de vectores incompatibles; se conserva el índice relacional (`commits`, `files`, `commit_files`, `file_path_history`) y se exige reconstrucción vectorial explícita para el nuevo espacio vectorial.
6. **Entorno offline, falta de API key o error de cuota/rate limit**: La fase relacional (commits, renames, `diff_summary` truncado) finaliza correctamente; la fase vectorial queda en estado parcial/pendiente con conteo exacto de objetos pendientes y advertencia estructurada, permitiendo reanudar en el siguiente `reindex`.
7. **Reindex parcial interrumpido (crash o cancelación)**: Las escrituras se realizan por lotes (*batches*) transaccionales con upserts idempotentes por `(object_type, object_key, model)`; al reiniciar, solo se procesan los elementos ausentes o con `content_hash` modificado.
8. **Vectores con valores no finitos (`NaN` / `Inf`) o norma cero**: Se validan antes de persistir; cualquier vector inválido se rechaza como `EmbeddingProviderError` o `EmbeddingDimensionMismatch` según corresponda.

---

## Reglas de Negocio e Invariantes

1. **Local-first y privacidad estricta**:
   - El store vectorial (`sqlite-vec`) y la caché local residen exclusivamente dentro del archivo/workspace del repositorio bajo el directorio de datos de la aplicación (nunca dentro de `.git`).
   - Queda **PROHIBIDO** enviar el repositorio completo, blobs de archivo íntegros o la base SQLite a proveedores externos. Únicamente se envían **mensajes de commit** y **`diff_summary` truncados** dentro de los límites establecidos.
   - Las API keys y credenciales se leen únicamente desde variables de entorno (`.env` excluido de Git o secret store futuro); nunca se persisten en SQLite ni aparecen en logs o errores.
2. **Desacoplamiento de vendors**:
   - `gittracer-core` define los traits `VectorStore` y `EmbeddingProvider` sin acoplarse a un vendor específico ni incluir código de transporte HTTP/prompts de LLM en la lógica del índice.
3. **Política de caché e invalidación**:
   - Clave de caché/idempotencia: `(content_hash, provider_id, model, dims)` con `content_hash = SHA-256(normalized_text)`.
   - Si cambia el texto fuente, el modelo o las dimensiones, la entrada previa no se reutiliza y se invalida/actualiza según la política del índice.
   - Al invocar `remove_repo_index`, se eliminan también el store vectorial y todas las entradas de caché pertenecientes a ese repositorio.
4. **Determinismo en pruebas offline**:
   - Toda la suite automática (`cargo test`) se ejecuta sin acceso a red externa utilizando el proveedor determinista offline (`deterministic-local`), produciendo resultados idénticos entre ejecuciones.
   - Cualquier smoke test contra un proveedor real queda estrictamente opcional/manual y desactivado en CI por defecto.
5. **No bloqueo y Atomicidad**:
   - Las operaciones pesadas de mantenimiento (`VACUUM`, `ANALYZE`) no se ejecutan en el hot path de apertura ni de indexación incremental.
   - La escritura de metadatos y vectores se agrupa en transacciones por lotes sin mantener `panic` a través de límites públicos/IPC.
6. **Compatibilidad e Idempotencia**:
   - Reindexar un commit ya vectorizado con idéntico `content_hash`, `provider_id`, `model` y `dims` es una operación no-op que no duplica filas en `embeddings` ni en el índice vectorial.

---

## Errores Esperados y Manejo de Fallos

Todos los errores mantienen códigos estables en inglés (`CoreError`), serialización JSON compatible con `ErrorEnvelope`, cero `panic` y mensajes claros en **español** sin filtrar secretos:

| Código (`CoreError`) | Cuándo ocurre | Comportamiento / Fallback |
|---|---|---|
| `EmbeddingProviderNotConfigured` | Se solicita generación de embeddings con un proveedor externo sin API key o configuración requerida. | No corrompe el índice relacional; reporta las variables requeridas (sin exponer valores) y deja embeddings pendientes. |
| `EmbeddingDimensionMismatch` | El proveedor devuelve vectores con longitud distinta a `dims` esperada o contiene dimensiones inconsistentes. | Rechaza el lote afectado, no persiste vectores inválidos y mantiene intacto el índice previo. |
| `EmbeddingProviderError` | Fallo de red, timeout, cuota/rate limit, respuesta malformada o vector con valores no finitos (`NaN`/`Inf`). | Indica si es reintentable; conserva el progreso de lotes previos y la fase relacional completa; no incluye secretos ni claves en el mensaje. |
| `VectorStoreError` | Fallo al inicializar, escribir, borrar o consultar el backend vectorial (`sqlite-vec`). | Aborta únicamente la transacción del lote actual sin corromper las tablas relacionales de historial. |
| `VectorIndexIncompatible` | El índice vectorial existente fue construido con otro `provider_id`, `model` o `dims` distintos a la configuración actual. | Bloquea la mezcla silenciosa de vectores; indica al usuario que se requiere reconstrucción vectorial explícita. |

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: El sistema **DEBE** cerrar formalmente ADR-01 seleccionando `sqlite-vec` embebido en la base SQLite por repositorio, encapsulado detrás del trait público `VectorStore` en `gittracer-core`.
- **FR-002**: El sistema **DEBE** cerrar formalmente ADR-02 definiendo la abstracción `EmbeddingProvider` desacoplada de vendors, el modo `deterministic-local` offline para tests/entornos sin red y la caché local indexada por `(content_hash, provider_id, model, dims)`.
- **FR-003**: El extractor de diffs **DEBE** poblar `commit_files.diff_summary` con un resumen truncado determinista (tope por archivo: máx. 4 KB / ~100 líneas; tope por commit: máx. 16 KB), omitiendo contenido de archivos binarios y marcando explícitamente cuando exista truncado.
- **FR-004**: El trait `VectorStore` **DEBE** soportar como mínimo: inicialización de esquema/colección, consulta de metadatos del índice vectorial (`provider_id`, `model`, `dims`), upsert idempotente en lotes, búsqueda de vecinos más cercanos por similitud (retornando `object_type`, `object_key`, `score`), borrado por clave/repositorio y verificación de compatibilidad dimensional.
- **FR-005**: El trait `EmbeddingProvider` **DEBE** exponer metadatos (`provider_id`, `model`, `dims`) y generación en lotes (`embed_batch(&[&str]) -> Result<Vec<Vec<f32>>, CoreError>`), validando dimensiones y finitud de cada vector devuelto.
- **FR-006**: El esquema SQLite **DEBE** evolucionar mediante migración forward-only de `v3` a `v4` añadiendo:
  - tabla `embeddings` (metadatos y referencia/clave vectorial, `object_type` en `commit_message|diff_summary|module_blob`, `object_key`, `content_hash`, `provider_id`, `model`, `dims`, `created_at`);
  - tabla de metadatos/caché local de embeddings por `(content_hash, provider_id, model, dims)`;
  - almacenamiento vectorial `sqlite-vec` vinculado por `id` / `object_key`.
- **FR-007**: El pipeline de indexación (`full` e `incremental`) **DEBE** integrar la generación de `diff_summary` truncado y la vectorización por lotes de forma idempotente, actualizando `index_jobs` con progreso y estado sin bloquear ni corromper las tablas relacionales ante fallos parciales del proveedor.
- **FR-008**: Si el proveedor de embeddings falla o no está configurado durante un job de indexación, el sistema **DEBE** completar y confirmar la indexación relacional y registrar el estado/conteo de embeddings pendientes junto con la advertencia o error estructurado correspondiente.
- **FR-009**: El sistema **DEBE** detectar incompatibilidades de `(provider_id, model, dims)` frente al índice vectorial persistido y retornar `VectorIndexIncompatible` impidiendo mezclar vectores de espacios distintos.
- **FR-010**: La operación `remove_repo_index` **DEBE** limpiar tanto las tablas relacionales como los vectores `sqlite-vec` y entradas de caché asociadas al repositorio.
- **FR-011**: El sistema **DEBE** incluir una suite de pruebas automatizadas sin red: unit tests (truncado de diffs, binarios, hash/caché, validaciones dimensionales, determinismo del mock), tests de integración en disco temporal con `git2` + SQLite + `sqlite-vec` real (`simple-linear`, `with-renames`, `merge-commit`), test de migración `v3 → v4`, test de interrupción/reanudación parcial y verificación de rendimiento sobre un fixture mediano sin regresiones `O(n²)`.

### Key Entities

- **`VectorStore` (contrato/trait)**: Frontera de almacenamiento y búsqueda de similitud vectorial por repositorio (implementación MVP: `sqlite-vec` embebido).
- **`EmbeddingProvider` (contrato/trait)**: Abstracción independiente de vendor para transformar fragmentos textuales acotados en vectores `f32` normalizados.
- **`EmbeddingRecord` (`embeddings`)**: Metadato persistido por elemento vectorizado (`id`, `repo_id`, `object_type`, `object_key`, `content_hash`, `provider_id`, `model`, `dims`, `created_at`).
- **`EmbeddingCacheEntry`**: Entrada de caché local que evita recomputar vectores idénticos para la tupla `(content_hash, provider_id, model, dims)`.
- **`DiffSummary`**: Resumen acotado y sanitizado de los cambios de un archivo dentro de un commit (sin binarios ni diffs completos masivos).
- **`VectorIndexMeta`**: Registro del espacio vectorial activo en el repositorio (`provider_id`, `model`, `dims`) usado para detectar incompatibilidades.

---

## Fuera de Alcance *(Scope Boundaries)*

Queda explícitamente **FUERA** de `SPEC-004`:

- Motor de consultas en lenguaje natural (`explain_query`), `related_commits`, fusión híbrida multi-granular y CLI `gittracer explain` (corresponde a `SPEC-005`).
- Prompts de LLM, llamadas generativas de razonamiento causal y capa agéntica TypeScript (`SPEC-010`).
- Interfaz gráfica de usuario (Tauri / Svelte 5, `SPEC-008` / `SPEC-009`).
- Servidor MCP y tools externas (`SPEC-011`).
- Regresión selectiva, `partial_revert` o mutaciones del working tree (`SPEC-006`).
- Heurística y evolución de módulos (`SPEC-007`).
- Integración de `LanceDB` como backend alternativo (evaluación reservada para Post-MVP, `SPEC-019`).
- Side-channel multimedia (`SPEC-016`), diagnóstico de CI (`SPEC-017`) y Modo Operador (`SPEC-018`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% de los commits con texto indexados en `simple-linear`, `with-renames` y `merge-commit` generan sus embeddings deterministas de manera offline sin realizar ninguna llamada de red ni duplicar registros en ejecuciones repetidas.
- **SC-002**: 100% de los `diff_summary` persistidos respetan los límites máximos de truncado (4 KB por archivo / 16 KB por commit) y ningún archivo binario aporta bytes crudos al texto ni al proveedor de embeddings.
- **SC-003**: Un reindex incremental tras agregar un único commit nuevo solo genera embeddings para ese commit (0 recomputaciones de commits previos con `content_hash` sin cambios).
- **SC-004**: Un cambio de `provider_id`, `model` o `dims` se detecta en el 100% de los casos con error tipado (`VectorIndexIncompatible` / `EmbeddingDimensionMismatch`) sin corromper ni borrar los datos relacionales existentes.
- **SC-005**: La migración automática desde un índice SQLite `v3` real hacia `v4` preserva el 100% de las filas de `commits`, `files`, `commit_files` y `file_path_history`.
- **SC-006**: La indexación completa con embeddings deterministas sobre un fixture mediano (~200–300 commits) finaliza en tiempo consistente sin degradaciones cuadráticas (`O(n²)`) y la suite completa `cargo test`, `cargo clippy` y `cargo fmt --check` pasa en verde.

---

## Assumptions

- Las constantes de truncado por defecto (4 KB / ~100 líneas por archivo y 16 KB por commit) son configurables internamente y suficientes para capturar la semántica causal sin inflar el índice ni exceder límites de contexto.
- La implementación de `sqlite-vec` a seleccionar en `/speckit-plan` deberá respetar `#![forbid(unsafe_code)]` en `gittracer-core` y funcionar de forma portable en Windows, macOS y Linux junto con `rusqlite 0.32 (bundled)` sin requerir herramientas externas en runtime.
- La generación de embeddings de `module_blob` se deja soportada en el enum/contrato `object_type` para `SPEC-007`, pero `SPEC-004` únicamente puebla `commit_message` y `diff_summary`.
