# Plan de Orquestación (Subagent-Driven Development)

## Disparador Obligatorio
Cada vez que se invoque o ejecute `speckit-plan` o `speckit-tasks` en una feature/spec, **debes incluir obligatoriamente** la sección `## Plan de Orquestación (Subagent-Driven Development)` antes de dar por cerrada la planificación o el desglose.

## Contenido Mínimo Requerido

### 1. Desglose de Subtareas y Subagentes
Listar cada bloque o tarea asignable a un subagente indicando:
- **Subagente / Rol asignado**
- **Objetivo concreto**
- **Archivos / capas involucradas**
- **Criterios de salida**

### 2. Dependencias y Paralelismo
- Especificar qué tareas pueden ejecutarse **en paralelo** (sin colisión de archivos o contratos).
- Especificar qué tareas son **secuenciales / bloqueantes** (ej. esquema de BD y migraciones antes de lógica o UI).

### 3. Puntos de Control y Commits
- Definir qué se verifica al terminar cada subtarea (**tests**, **build**, **revisión de contraste/UI** cuando aplique).
- Indicar en qué puntos exactos se realizan los **commits atómicos**.

### 4. Consolidación Final
- Explicar cómo el orquestador integrará los resultados de cada subagente.
- Definir cómo se validará el cumplimiento completo de la `spec`.