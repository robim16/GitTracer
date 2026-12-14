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

/// Subcommands supported in Stage 0.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Abre y registra un repositorio Git local preparando su espacio aislado
    Open {
        /// Ruta del repositorio a abrir (por defecto '.')
        #[arg(value_name = "PATH")]
        path: Option<PathBuf>,
    },
    /// Consulta el estado resumido del repositorio, su espacio local y el working tree
    Status,
}
