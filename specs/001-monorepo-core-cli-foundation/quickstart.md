# Quickstart & Validation Guide: SPEC-001 (Etapa 0)

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

---

## 1. Requisitos Previos

- **Rust Toolchain**: `rustc` + `cargo` estables (`1.100.1` verificado), incluyendo `clippy` y `rustfmt`.
- **Herramientas nativas Windows (MSVC)**: Visual Studio Build Tools C++ y `cmake` disponibles en `PATH` para compilar `vendored-libgit2`.
- **Python 3**: Para ejecutar el generador determinista del fixture `simple-linear` en pruebas manuales.
- **Sin conexión a internet requerida** en tiempo de ejecución ni en pruebas automatizadas.

---

## 2. Materializar el Fixture Determinista `simple-linear`

Desde la raíz del repositorio:

```powershell
python fixtures/repos/generate_simple_linear.py
```

Resultado esperado:
- Se crea (o regenera limpiamente) `fixtures/repos/simple-linear/` con rama `main`, 3 commits lineales deterministas y working tree limpio.
- `git status` del repositorio padre `GitTracer` permanece limpio porque `fixtures/repos/simple-linear/` está excluido en `.gitignore`.

---

## 3. Compuerta de CI Local (Validación Completa)

Ejecutar en secuencia desde la raíz del monorepo:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

Resultado esperado:
- Formato sin diferencias (`0` diffs).
- Linter `clippy` sin advertencias ni errores.
- 100% de pruebas unitarias, de contrato Core API, de integración real contra `git2` en disco y de CLI (`stdout`, `stderr`, `--json`, `NO_COLOR`, códigos `0/1/2/10`) en verde.
- Compilación de producción limpia generando `target/release/gittracer.exe` (o `gittracer` en Unix).

---

## 4. Smoke Test Manual de la CLI

Aislar los datos locales en un directorio temporal usando `GITTRACER_DATA_DIR` y ejecutar el binario compilado (`cargo build --release -p gittracer-cli`):

```powershell
$env:GITTRACER_DATA_DIR = "$env:TEMP\gittracer-smoke"
$bin = ".\target\release\gittracer.exe"   # ./target/release/gittracer en Linux/macOS

# 1. Consultar estado antes de abrir (solo lectura)
& $bin status --repo fixtures/repos/simple-linear --json

# 2. Abrir y registrar el repositorio
& $bin open fixtures/repos/simple-linear

# 3. Consultar estado humano detallado (--verbose) y sin color (NO_COLOR=1)
$env:NO_COLOR = "1"
& $bin status --repo fixtures/repos/simple-linear --verbose

# 4. Validar caso de error RepoNotFound (exit code 2, stdout vacío, stderr con JSON)
& $bin status --repo $env:TEMP --json
$LASTEXITCODE
```

Verificación esperada:
- Paso 1 retorna exit code `0` con `"workspace_initialized": false` y `"index_state": "not_indexed"`.
- Paso 2 retorna exit code `0` y crea `<GITTRACER_DATA_DIR>/repos/simple-linear-<hash>/repo-meta.json` sin crear archivos dentro de `fixtures/repos/simple-linear/.git`.
- Paso 3 retorna exit code `0` en español, sin secuencias ANSI, mostrando `"Inicializado"` y `feature_flags` desactivadas.
- Paso 4 retorna exit code `2` con `stdout` vacío y JSON de error `RepoNotFound` en `stderr`.
