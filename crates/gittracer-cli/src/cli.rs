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
    /// Internal detached worker used by `gittracer index --no-wait`
    #[command(name = "__index-worker", hide = true)]
    InternalIndexWorker {
        #[arg(long = "full")]
        full: bool,
        #[arg(long = "handshake", value_name = "FILE")]
        handshake: PathBuf,
    },
}
