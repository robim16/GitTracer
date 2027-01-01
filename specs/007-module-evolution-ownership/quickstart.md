# Quickstart de Validación — `SPEC-007` (`007-module-evolution-ownership`)

Guía reproducible para validar de extremo a extremo la Etapa 4 sobre el fixture determinista `multi-module`.

## Prerrequisitos

- Rust toolchain instalado (`cargo test`, `cargo clippy`, `cargo fmt`).
- Python 3 (solo para regenerar el fixture determinista `fixtures/repos/multi-module` si hiciera falta).

## 1. Generar o verificar el fixture `multi-module`

```powershell
python fixtures/repos/generate_multi_module.py
```

Verifica que existan `fixtures/repos/multi-module/` y `fixtures/repos/multi-module.manifest.json`.

## 2. Ejecutar suite de pruebas y quality gates

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 3. Smoke test CLI sobre `multi-module`

```powershell
cargo build -p gittracer-cli

# Indexar el fixture multi-module
.\target\debug\gittracer.exe index --full --repo fixtures/repos/multi-module

# Listar módulos (humano y JSON)
.\target\debug\gittracer.exe module --list --repo fixtures/repos/multi-module
.\target\debug\gittracer.exe module --list --repo fixtures/repos/multi-module --json

# Evolución y ownership de un módulo de segundo nivel (crates/auth)
.\target\debug\gittracer.exe module crates/auth --repo fixtures/repos/multi-module
.\target\debug\gittracer.exe module crates/auth --repo fixtures/repos/multi-module --json

# Módulo reservado root
.\target\debug\gittracer.exe module root --repo fixtures/repos/multi-module

# Rango temporal sin actividad (exit code 0)
.\target\debug\gittracer.exe module crates/auth --from 2030-01-01 --to 2030-12-31 --repo fixtures/repos/multi-module

# Errores esperados (exit codes 2 y 1)
.\target\debug\gittracer.exe module no-existe --repo fixtures/repos/multi-module   # exit 2
.\target\debug\gittracer.exe module crates/auth --from 2027-12-31 --to 2027-01-01 --repo fixtures/repos/multi-module  # exit 1
```

## 4. Validación de criterio Done

- `list_modules()` devuelve `root`, `docs` y los sub-módulos bajo `crates/` de forma determinista.
- Los commits cross-module aparecen en todos sus módulos con `cross_module = true`.
- `ownership_score` suma `100.0` (± `0.01`) en módulos con actividad y consolida emails con distinta capitalización.
- Doble reindex incremental mantiene conteos idénticos sin duplicados.
- La migración SQLite `v5 -> v6` conserva íntegramente datos previos.
