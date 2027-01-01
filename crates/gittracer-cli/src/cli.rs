use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// First-class command-line interface for gitTracer.
#[derive(Debug, Parser)]
#[command(
    name = "gittracer",
    about = "Capa de conocimiento causal y acciones seguras sobre repositorios Git locales",
    disable_version_flag = true
)]
pub struct Cli {
    /// Muestra la versión de la CLI y del contrato Core API
    #[arg(short = 'V', long = "version", global = true)]
    pub version: bool,

    /// Ruta al repositorio Git objetivo (por defecto '.')
    #[arg(long = "repo", global = true, value_name = "PATH")]
    pub repo: Option<PathBuf>,

    /// Emite la salida o errores en formato JSON estructurado
    #[arg(long = "json", global = true)]
    pub json: bool,

    /// Incluye diagnóstico técnico extendido en la salida humana
    #[arg(long = "verbose", global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Subcommands supported in Stage 0 and Stage 1.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Abre y registra un repositorio Git local preparando su espacio aislado
    Open {
        /// Ruta del repositorio a abrir (por defecto '.')
        #[arg(value_name = "PATH")]
        path: Option<PathBuf>,
    },
    /// Consulta el estado resumido del repositorio, su índice y el working tree
    Status,
    /// Indexa el historial de commits y archivos del repositorio en SQLite local
    Index {
        /// Fuerza reindexación completa desde cero (requerido si el índice está stale)
        #[arg(long = "full")]
        full: bool,
        /// Inicia la indexación en segundo plano y retorna el identificador del trabajo sin esperar
        #[arg(long = "no-wait")]
        no_wait: bool,
    },
    /// Muestra la evolución cronológica de un archivo siguiendo renames por defecto
    History {
        /// Ruta relativa al repositorio del archivo a consultar
        #[arg(value_name = "PATH")]
        path: String,
        /// Desactiva el seguimiento de renames (solo coincidencias exactas de ruta)
        #[arg(long = "no-follow")]
        no_follow: bool,
    },
    /// Ejecuta una consulta causal híbrida basada en evidencia verificable del índice local
    Explain {
        /// Pregunta o consulta en lenguaje natural
        #[arg(value_name = "QUERY")]
        query: String,
        /// Filtra por ruta relativa al repositorio (sigue renames por defecto vía file_id)
        #[arg(long = "path", value_name = "PATH")]
        path: Option<String>,
        /// Filtra por nombre o correo de autor (insensible a mayúsculas)
        #[arg(long = "author", value_name = "AUTHOR")]
        author: Option<String>,
        /// Fecha/hora inicial inclusiva en UTC o con zona explícita (ISO-8601)
        #[arg(long = "from", value_name = "ISO_UTC")]
        from: Option<String>,
        /// Fecha/hora final inclusiva en UTC o con zona explícita (ISO-8601)
        #[arg(long = "to", value_name = "ISO_UTC")]
        to: Option<String>,
        /// Cantidad máxima de evidencias a mostrar (1..=50, por defecto 10)
        #[arg(long = "limit", value_name = "N")]
        limit: Option<usize>,
    },
    /// Previsualiza o aplica la restauración selectiva de un archivo siguiendo renames
    Restore {
        /// Ruta relativa al repositorio del archivo a restaurar
        #[arg(value_name = "PATH")]
        path: String,
        /// Commit hash o fecha ISO-8601 UTC objetivo (YYYY-MM-DD o timestamp con zona)
        #[arg(long = "to", value_name = "DATE|COMMIT")]
        to: String,
        /// Solo genera y muestra el preview sin modificar el repositorio (comportamiento por defecto)
        #[arg(long = "preview")]
        preview: bool,
        /// Aplica un preview vigente identificado por --preview-id
        #[arg(long = "apply")]
        apply: bool,
        /// Identificador del preview vigente generado previamente
        #[arg(long = "preview-id", value_name = "ID")]
        preview_id: Option<String>,
        /// Motivo adicional para registrar en el mensaje de commit generado
        #[arg(long = "message", value_name = "TEXTO")]
        message: Option<String>,
        /// Crea una rama nueva con el commit resultante en lugar de avanzar HEAD
        #[arg(long = "create-branch", value_name = "RAMA")]
        create_branch: Option<String>,
        /// Reservado para flujos explícitos; nunca salta el preview de mutaciones por defecto
        #[arg(long = "yes")]
        yes: bool,
    },
    /// Previsualiza o aplica una reversión parcial de un commit acotada a rutas explícitas
    #[command(name = "revert-partial")]
    RevertPartial {
        /// Commit hash (completo o prefijo) a revertir parcialmente
        #[arg(value_name = "COMMIT")]
        commit: String,
        /// Rutas relativas separadas por coma (p. ej. src/a.rs,src/b.rs)
        #[arg(
            long = "paths",
            value_name = "P1,P2",
            value_delimiter = ',',
            required = true
        )]
        paths: Vec<String>,
        /// Solo genera y muestra el preview sin modificar el repositorio (comportamiento por defecto)
        #[arg(long = "preview")]
        preview: bool,
        /// Aplica un preview vigente identificado por --preview-id
        #[arg(long = "apply")]
        apply: bool,
        /// Identificador del preview vigente generado previamente
        #[arg(long = "preview-id", value_name = "ID")]
        preview_id: Option<String>,
        /// Motivo adicional para registrar en el mensaje de commit generado
        #[arg(long = "message", value_name = "TEXTO")]
        message: Option<String>,
        /// Crea una rama nueva con el commit resultante en lugar de avanzar HEAD
        #[arg(long = "create-branch", value_name = "RAMA")]
        create_branch: Option<String>,
        /// Reservado para flujos explícitos; nunca salta el preview de mutaciones por defecto
        #[arg(long = "yes")]
        yes: bool,
    },
    /// Muestra la evolución, ownership y clusters básicos de un módulo o lista los módulos disponibles
    Module {
        /// Nombre del módulo (ej. crates/auth, docs o root). Omitir cuando se usa --list
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// Lista todos los módulos detectados o configurados en el índice local
        #[arg(long = "list")]
        list: bool,
        /// Fecha/hora inicial inclusiva en UTC o con zona explícita (ISO-8601)
        #[arg(long = "from", value_name = "ISO_UTC")]
        from: Option<String>,
        /// Fecha/hora final inclusiva en UTC o con zona explícita (ISO-8601)
        #[arg(long = "to", value_name = "ISO_UTC")]
        to: Option<String>,
    },
    /// Internal detached worker used by `gittracer index --no-wait`
    #[command(name = "__index-worker", hide = true)]
    InternalIndexWorker {
        #[arg(long = "full")]
        full: bool,
        #[arg(long = "handshake", value_name = "FILE")]
        handshake: PathBuf,
    },
}
