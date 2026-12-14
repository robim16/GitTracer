use std::env;
use std::io::{self, IsTerminal, Write};

use gittracer_core::{CoreError, ErrorEnvelope, RepoHandle};

/// Determines whether ANSI color formatting is allowed on the given output stream.
#[must_use]
pub fn should_use_color(is_tty: bool) -> bool {
    if !is_tty {
        return false;
    }
    match env::var_os("NO_COLOR") {
        Some(value) => value.to_string_lossy().is_empty(),
        None => true,
    }
}

/// Renders the result of `gittracer open` to `stdout`.
pub fn write_open_success(handle: &RepoHandle, json: bool, verbose: bool) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(handle).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Repositorio abierto en gitTracer", "1;32", color);
    writeln!(stdout, "{title}: {}", handle.name)?;
    writeln!(stdout, "  Identificador: {}", handle.repo_id)?;
    writeln!(stdout, "  Raíz: {}", handle.canonical_root)?;
    writeln!(
        stdout,
        "  Tipo: {}",
        if handle.is_worktree {
            "Worktree vinculado"
        } else {
            "Repositorio local"
        }
    )?;
    writeln!(stdout, "  Workspace local: Inicializado")?;
    writeln!(
        stdout,
        "  Índice causal: Sin indexar (habilitado en Etapa 1)"
    )?;

    if verbose {
        writeln!(stdout, "  Diagnóstico técnico:")?;
        writeln!(stdout, "    Directorio .git: {}", handle.git_dir)?;
        writeln!(stdout, "    Directorio de datos: {}", handle.data_dir)?;
        writeln!(stdout, "    CORE_API_VERSION: {}", handle.api_version)?;
        writeln!(stdout, "    Abierto (UTC): {}", handle.opened_at_utc)?;
        writeln!(
            stdout,
            "    Flags post-MVP: multimedia={}, ci_diagnostics={}, operator_mode={}",
            handle.feature_flags.multimedia,
            handle.feature_flags.ci_diagnostics,
            handle.feature_flags.operator_mode
        )?;
    }

    stdout.flush()
}

/// Writes a typed [`CoreError`] to `stderr` (never `stdout`), respecting `--json` and `NO_COLOR`.
pub fn write_core_error(err: &CoreError, json: bool) {
    if json {
        let envelope = err.to_envelope();
        write_error_envelope(&envelope);
        return;
    }

    let mut stderr = io::stderr().lock();
    let color = should_use_color(stderr.is_terminal());
    let prefix = style("Error", "1;31", color);
    let _ = writeln!(stderr, "{prefix} [{}]: {}", err.code(), err);
    let _ = stderr.flush();
}

/// Writes a CLI usage/validation error to `stderr` (never `stdout`).
pub fn write_cli_error(code: &str, message: &str, json: bool) {
    if json {
        let envelope = ErrorEnvelope::new(code, message, None);
        write_error_envelope(&envelope);
        return;
    }

    let mut stderr = io::stderr().lock();
    let color = should_use_color(stderr.is_terminal());
    let prefix = style("Error", "1;31", color);
    let _ = writeln!(stderr, "{prefix} [{code}]: {message}");
    let _ = stderr.flush();
}

fn write_error_envelope(envelope: &ErrorEnvelope) {
    let mut stderr = io::stderr().lock();
    if let Ok(serialized) = serde_json::to_string(envelope) {
        let _ = writeln!(stderr, "{serialized}");
        let _ = stderr.flush();
    }
}

fn style(text: &str, ansi_code: &str, use_color: bool) -> String {
    if use_color {
        format!("\x1b[{ansi_code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}
