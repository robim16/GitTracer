# Fixtures de Repositorios — gitTracer

Este directorio contiene los generadores deterministas y manifiestos de verificación para los repositorios Git de prueba utilizados en `SPEC-001` y etapas posteriores.

> **Higiene de Git**: Las carpetas materializadas con `.git` interno (como `fixtures/repos/simple-linear/`) están excluidas en el `.gitignore` raíz para evitar repositorios Git anidados; los scripts generadores y manifiestos (`*.py`, `*.manifest.json`) sí se versionan.

## `simple-linear` (`SPEC-001`)

Repositorio lineal de un solo archivo (`notes.txt`) con 3 commits secuenciales sobre la rama `main`, autoría fija (`GitTracer Fixture <fixture@gittracer.dev>`), marcas UTC deterministas y working tree limpio.

### Regenerar y verificar determinismo

```powershell
python fixtures/repos/generate_simple_linear.py --verify
```
