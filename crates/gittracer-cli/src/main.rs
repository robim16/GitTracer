#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod cli;
mod exit_codes;
mod output;

use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::Parser;
use gittracer_core::{open_repo, repo_status, CORE_API_VERSION};

use crate::cli::{Cli, Commands};

fn main() -> ExitCode {
    let json_requested = env::args_os().any(|arg| arg == "--json");

    let cli = match Cli::try_parse() {
        Ok(parsed) => parsed,
        Err(err) => return handle_clap_error(&err, json_requested),
    };

    if cli.version {
        let mut stdout = io::stdout().lock();
        let _ = writeln!(
            stdout,
            "gittracer {} (CORE_API_VERSION {})",
            env!("CARGO_PKG_VERSION"),
            CORE_API_VERSION
        );
        return exit_code(exit_codes::EXIT_OK);
    }

    let Some(command) = cli.command else {
        output::write_cli_error(
            "CliUsageError",
            "Se requiere un subcomando ('open' o 'status'). Ejecuta 'gittracer --help' para más información.",
            cli.json,
        );
        return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
    };

    match command {
        Commands::Open { path } => run_open(path, cli.repo, cli.json, cli.verbose),
        Commands::Status => run_status(cli.repo, cli.json, cli.verbose),
    }
}

fn run_open(
    positional: Option<PathBuf>,
    repo_flag: Option<PathBuf>,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = match resolve_open_target(positional, repo_flag) {
        Ok(path) => path,
        Err(message) => {
            output::write_cli_error("CliUsageError", &message, json);
            return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
        }
    };

    handle_core_result(open_repo(&target), json, |handle| {
        output::write_open_success(&handle, json, verbose)
    })
}

fn run_status(repo_flag: Option<PathBuf>, json: bool, verbose: bool) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));
    handle_core_result(repo_status(&target), json, |status| {
        output::write_status_success(&status, json, verbose)
    })
}

fn handle_core_result<T, F>(
    result: Result<T, gittracer_core::CoreError>,
    json: bool,
    render: F,
) -> ExitCode
where
    F: FnOnce(T) -> io::Result<()>,
{
    match result {
        Ok(payload) => match render(payload) {
            Ok(()) => exit_code(exit_codes::EXIT_OK),
            Err(io_err) => {
                output::write_cli_error(
                    "IoError",
                    &format!("Error al escribir salida de terminal: {io_err}"),
                    json,
                );
                exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO)
            }
        },
        Err(err) => {
            output::write_core_error(&err, json);
            exit_code(exit_codes::exit_code_for_core_error(&err))
        }
    }
}

fn resolve_open_target(
    positional: Option<PathBuf>,
    repo_flag: Option<PathBuf>,
) -> Result<PathBuf, String> {
    match (positional, repo_flag) {
        (Some(pos), Some(flag)) => {
            if paths_equivalent(&pos, &flag) {
                Ok(pos)
            } else {
                Err(format!(
                    "Conflicto de argumentos: no puedes pasar simultáneamente '{}' y '--repo {}'.",
                    pos.display(),
                    flag.display()
                ))
            }
        }
        (Some(pos), None) => Ok(pos),
        (None, Some(flag)) => Ok(flag),
        (None, None) => Ok(PathBuf::from(".")),
    }
}

fn paths_equivalent(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn handle_clap_error(err: &clap::Error, json_requested: bool) -> ExitCode {
    match err.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            let mut stdout = io::stdout().lock();
            let _ = write!(stdout, "{err}");
            exit_code(exit_codes::EXIT_OK)
        }
        _ => {
            let msg = err.to_string();
            let first_line = msg.lines().next().unwrap_or("Argumentos de CLI inválidos.");
            let cleaned = first_line.strip_prefix("error: ").unwrap_or(first_line);
            output::write_cli_error("CliUsageError", cleaned, json_requested);
            exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION)
        }
    }
}

fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(10))
}
