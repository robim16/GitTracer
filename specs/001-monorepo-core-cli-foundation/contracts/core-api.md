# Contract: Core API (`gittracer-core`) — SPEC-001

**Version**: `CORE_API_VERSION = "0.1.0"` (SemVer)  
**Crate**: `crates/gittracer-core`  
**Layer Rule**: Consumido por `gittracer-cli` (y futuras capas UI/MCP). No depende de CLI, UI, MCP, HTTP ni LLM.

---

## 1. Constantes y Configuración Base

### `CORE_API_VERSION`
- Tipo público: `&'static str` = `"0.1.0"`.
- Política: cambios breaking en tipos, errores o semántica pública incrementan `MAJOR` y se documentan en el changelog del crate.

### `FeatureFlags`
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureFlags {
    pub multimedia: bool,     // false por defecto
    pub ci_diagnostics: bool, // false por defecto
    pub operator_mode: bool,  // false por defecto
}
```
- `FeatureFlags::default()` inicializa los tres campos en `false`.
- En Etapa 0 no existen setters ni activación operativa de estas capacidades.

---

## 2. Operaciones Públicas (Etapa 0)

### `open_repo(path: &Path) -> Result<RepoHandle, CoreError>`
- **Propósito**: Descubre, valida y abre un repositorio Git local mediante `libgit2` (sin shell-out), resuelve su espacio aislado bajo `app_data_dir` y persiste/actualiza atómicamente `repo-meta.json` fuera de `.git`.
- **Precondiciones**:
  - `path` debe apuntar a un directorio existente y legible en disco (o subdirectorio dentro de un repositorio Git válido).
- **Postcondiciones**:
  - Retorna `RepoHandle` con `api_version == CORE_API_VERSION`, `canonical_root`, `git_dir`, `is_worktree`, `repo_id`, `data_dir`, `opened_at_utc` y `feature_flags`.
  - No crea ni modifica archivos dentro de `.git` ni en el working tree.
  - Idempotente: llamadas sucesivas reutilizan el mismo `data_dir` y conservan `created_at_utc` en `repo-meta.json`.

### `repo_status(path: &Path) -> Result<RepoStatus, CoreError>`
- **Propósito**: Inspecciona de forma estrictamente solo lectura el estado Git y de preparación local del repositorio.
- **Precondiciones**:
  - `path` apunta a un directorio existente dentro de un repositorio Git válido no-bare.
- **Postcondiciones**:
  - Retorna `RepoStatus` con:
    - `workspace_initialized`: `true` si `<data_dir>/repo-meta.json` existe y es legible/válido; `false` si no existe.
    - `index_state`: `IndexState::NotIndexed` (`"not_indexed"`).
    - `head_branch`, `is_unborn`, `is_detached`, `head_commit` (`None` si `is_unborn == true`).
    - `worktree`: `WorktreeSummary` con conteos y lista `entries` ordenada lexicográficamente por `(path, status)`, con rutas normalizadas relativas a `canonical_root` usando `/`.
    - `checked_at_utc`: marca temporal UTC ISO-8601 (`...Z`).
  - Nunca crea directorios ni archivos en `app_data_dir`, `.git` o el working tree.

---

## 3. Errores Tipados (`CoreError`)

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "code", content = "details")]
pub enum CoreError {
    InvalidPath { path: String, reason: String },
    RepoNotFound { path: String },
    BareRepositoryUnsupported { path: String },
    PermissionDenied { path: String, operation: String },
    IoError { operation: String, message: String },
    GitError { code: i32, klass: i32, message: String },
}
```

### Garantías de Frontera e IPC
1. **Cero `panic` en fronteras públicas**: Ninguna entrada malformada, symlink roto, `.git` dañado, archivo no UTF-8 o error de permisos puede desencadenar `panic!`.
2. **Envoltura JSON serializable (`ErrorEnvelope`)**:
   - `CoreError` provee un método `to_envelope() -> ErrorEnvelope` que expone `api_version`, `error.code` (identificador estable en inglés), `error.message` (mensaje claro en español) y `error.details` opcional.
3. **Invariantes de rutas y fechas**:
   - Toda ruta interna de archivo dentro de `WorktreeEntry.path` usa separadores `/` sin `./` ni `..`.
   - Toda marca temporal usa formato UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`).
