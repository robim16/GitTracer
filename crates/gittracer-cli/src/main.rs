#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod cli;
mod exit_codes;
mod output;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::error::ErrorKind;
use clap::Parser;
use gittracer_core::{
    apply_partial_revert, apply_restore, explain_query, file_history, index_status, list_modules,
    module_evolution, open_repo, ownership_stats, parse_restore_target, preview_partial_revert,
    preview_restore_file, reindex, repo_status, wait_for_index_job, ApplyOptions, CoreError,
    IndexJobHandle, IndexJobStatus, IndexMode, IndexState, OwnershipTarget, RetrievalFilters,
    RetrievalIndexState, CORE_API_VERSION,
};
use serde::{Deserialize, Serialize};

use crate::cli::{Cli, Commands};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload")]
enum WorkerHandshake {
    Started(IndexJobHandle),
    Failed(CoreError),
}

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
            "Se requiere un subcomando ('open', 'status', 'index', 'history', 'explain', 'module', 'restore' o 'revert-partial'). Ejecuta 'gittracer --help' para más información.",
            cli.json,
        );
        return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
    };

    match command {
        Commands::Open { path } => run_open(path, cli.repo, cli.json, cli.verbose),
        Commands::Status => run_status(cli.repo, cli.json, cli.verbose),
        Commands::Index { full, no_wait } => {
            run_index(cli.repo, full, no_wait, cli.json, cli.verbose)
        }
        Commands::History { path, no_follow } => {
            run_history(cli.repo, &path, !no_follow, cli.json, cli.verbose)
        }
        Commands::Explain {
            query,
            path,
            author,
            from,
            to,
            limit,
        } => run_explain(
            cli.repo,
            &query,
            RetrievalFilters {
                path,
                follow_renames: true,
                author,
                from,
                to,
                limit,
            },
            cli.json,
            cli.verbose,
        ),
        Commands::Restore {
            path,
            to,
            preview,
            apply,
            preview_id,
            message,
            create_branch,
            yes,
        } => run_restore(
            cli.repo,
            &path,
            &to,
            preview,
            apply,
            preview_id,
            ApplyOptions {
                create_branch,
                message,
            },
            yes,
            cli.json,
            cli.verbose,
        ),
        Commands::RevertPartial {
            commit,
            paths,
            preview,
            apply,
            preview_id,
            message,
            create_branch,
            yes,
        } => run_revert_partial(
            cli.repo,
            &commit,
            &paths,
            preview,
            apply,
            preview_id,
            ApplyOptions {
                create_branch,
                message,
            },
            yes,
            cli.json,
            cli.verbose,
        ),
        Commands::Module {
            name,
            list,
            from,
            to,
        } => run_module(cli.repo, name, list, from, to, cli.json, cli.verbose),
        Commands::InternalIndexWorker { full, handshake } => {
            run_internal_worker(cli.repo, full, &handshake)
        }
    }
}

fn run_module(
    repo_flag: Option<PathBuf>,
    name: Option<String>,
    list: bool,
    from: Option<String>,
    to: Option<String>,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));

    if list && name.is_some() {
        output::write_cli_error(
            "CliUsageError",
            "Los argumentos '--list' y '<NAME>' son mutuamente excluyentes.",
            json,
        );
        return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
    }
    if list && (from.is_some() || to.is_some()) {
        output::write_cli_error(
            "CliUsageError",
            "Los flags '--from' y '--to' solo se pueden usar junto con un nombre de módulo '<NAME>'.",
            json,
        );
        return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
    }

    if list {
        return handle_core_result(list_modules(&target), json, |modules| {
            output::write_module_list_success(CORE_API_VERSION, &modules, json, verbose)
        });
    }

    let Some(module_name) = name else {
        output::write_cli_error(
            "CliUsageError",
            "Debes indicar un nombre de módulo '<NAME>' o usar '--list' para listar los disponibles.",
            json,
        );
        return exit_code(exit_codes::EXIT_USAGE_OR_VALIDATION);
    };

    let evolution = match module_evolution(&target, &module_name, from.as_deref(), to.as_deref()) {
        Ok(ev) => ev,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };
    let ownership = match ownership_stats(
        &target,
        OwnershipTarget::Module(module_name),
        from.as_deref(),
        to.as_deref(),
    ) {
        Ok(ow) => ow,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };

    handle_core_result(Ok((evolution, ownership)), json, |(ev, ow)| {
        output::write_module_detail_success(&ev, &ow, json, verbose)
    })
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

fn run_history(
    repo_flag: Option<PathBuf>,
    file_path: &str,
    follow_renames: bool,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));
    handle_core_result(
        file_history(&target, file_path, follow_renames),
        json,
        |result| {
            if result.is_stale {
                output::write_stale_warning();
            }
            output::write_history_success(&result, json, verbose)
        },
    )
}

fn run_explain(
    repo_flag: Option<PathBuf>,
    query: &str,
    filters: RetrievalFilters,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));
    handle_core_result(
        explain_query(&target, query, Some(&filters)),
        json,
        |result| {
            if result.index_state == RetrievalIndexState::Stale {
                output::write_stale_warning();
            }
            output::write_explain_success(&result, json, verbose)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn run_restore(
    repo_flag: Option<PathBuf>,
    file_path: &str,
    to: &str,
    preview_flag: bool,
    apply_flag: bool,
    preview_id: Option<String>,
    options: ApplyOptions,
    _yes_flag: bool,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));

    // `--preview` is default; `--yes` alone never skips preview or mutates.
    if apply_flag && !preview_flag {
        if let Some(pid) = preview_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return handle_core_result(apply_restore(&target, pid, &options), json, |result| {
                output::write_apply_result(&result, json, verbose)
            });
        }

        // `--apply` without `--preview-id`: print preview without mutating and exit with code 3.
        let restore_target = match parse_restore_target(to) {
            Ok(parsed) => parsed,
            Err(err) => {
                output::write_core_error(&err, json);
                return exit_code(exit_codes::exit_code_for_core_error(&err));
            }
        };
        return match preview_restore_file(&target, file_path, &restore_target) {
            Ok(preview) => {
                let _ = output::write_diff_preview(&preview, json, verbose);
                output::write_cli_error(
                    "PreviewRequired",
                    &format!(
                        "Se requiere '--preview-id {}' junto a '--apply'. No se modificó el repositorio.",
                        preview.preview_id
                    ),
                    json,
                );
                exit_code(exit_codes::EXIT_PREVIEW_REQUIRED_OR_REJECTED)
            }
            Err(err) => {
                output::write_core_error(&err, json);
                exit_code(exit_codes::exit_code_for_core_error(&err))
            }
        };
    }

    let restore_target = match parse_restore_target(to) {
        Ok(parsed) => parsed,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };
    handle_core_result(
        preview_restore_file(&target, file_path, &restore_target),
        json,
        |preview| output::write_diff_preview(&preview, json, verbose),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_revert_partial(
    repo_flag: Option<PathBuf>,
    commit: &str,
    paths: &[String],
    preview_flag: bool,
    apply_flag: bool,
    preview_id: Option<String>,
    options: ApplyOptions,
    _yes_flag: bool,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));

    // `--preview` is default; `--yes` alone never skips preview or mutates.
    if apply_flag && !preview_flag {
        if let Some(pid) = preview_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return handle_core_result(
                apply_partial_revert(&target, pid, &options),
                json,
                |result| output::write_apply_result(&result, json, verbose),
            );
        }

        // `--apply` without `--preview-id`: print preview without mutating and exit with code 3.
        return match preview_partial_revert(&target, commit, paths) {
            Ok(preview) => {
                let _ = output::write_diff_preview(&preview, json, verbose);
                output::write_cli_error(
                    "PreviewRequired",
                    &format!(
                        "Se requiere '--preview-id {}' junto a '--apply'. No se modificó el repositorio.",
                        preview.preview_id
                    ),
                    json,
                );
                exit_code(exit_codes::EXIT_PREVIEW_REQUIRED_OR_REJECTED)
            }
            Err(err) => {
                output::write_core_error(&err, json);
                exit_code(exit_codes::exit_code_for_core_error(&err))
            }
        };
    }

    handle_core_result(
        preview_partial_revert(&target, commit, paths),
        json,
        |preview| output::write_diff_preview(&preview, json, verbose),
    )
}

fn run_index(
    repo_flag: Option<PathBuf>,
    full: bool,
    no_wait: bool,
    json: bool,
    verbose: bool,
) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));

    let effective_mode = match resolve_effective_index_mode(&target, full) {
        Ok(mode) => mode,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };

    if no_wait {
        return run_index_no_wait(&target, effective_mode == IndexMode::Full, json, verbose);
    }

    let handle = match reindex(&target, effective_mode) {
        Ok(handle) => handle,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };

    let finished = match wait_for_index_job(&target, &handle.job.job_id, None) {
        Ok(info) => info,
        Err(err) => {
            output::write_core_error(&err, json);
            return exit_code(exit_codes::exit_code_for_core_error(&err));
        }
    };

    if finished.status != IndexJobStatus::Completed {
        let message = finished
            .error
            .unwrap_or_else(|| "El trabajo de indexación falló antes de completarse.".to_owned());
        let err = CoreError::IoError {
            operation: "index_job".to_owned(),
            message,
        };
        output::write_core_error(&err, json);
        return exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO);
    }

    handle_core_result(index_status(&target), json, |status| {
        output::write_index_success(&finished, &status, json, verbose)
    })
}

fn resolve_effective_index_mode(target: &Path, full: bool) -> Result<IndexMode, CoreError> {
    if full {
        return Ok(IndexMode::Full);
    }

    let status = index_status(target)?;
    match status.index_state {
        IndexState::NotIndexed => Ok(IndexMode::Full),
        IndexState::Indexed | IndexState::Behind => Ok(IndexMode::Incremental),
        IndexState::Stale => Err(CoreError::StaleIndexRequiresFull {
            repo_id: status.repo_id,
            reason: "el historial cambió o perdió objetos respecto al último índice".to_owned(),
        }),
        IndexState::Indexing => {
            let job_id = status
                .active_job
                .map(|job| job.job_id)
                .unwrap_or_else(|| "activo".to_owned());
            Err(CoreError::IndexJobInProgress {
                repo_id: status.repo_id,
                job_id,
            })
        }
    }
}

fn run_index_no_wait(target: &Path, full: bool, json: bool, verbose: bool) -> ExitCode {
    let exe = match env::current_exe() {
        Ok(path) => path,
        Err(err) => {
            let core_err = CoreError::IoError {
                operation: "resolve_current_exe".to_owned(),
                message: err.to_string(),
            };
            output::write_core_error(&core_err, json);
            return exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO);
        }
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let handshake_path = env::temp_dir().join(format!(
        "gittracer-idx-handshake-{}-{nonce}.json",
        std::process::id()
    ));

    let mut cmd = Command::new(exe);
    cmd.arg("--repo")
        .arg(target)
        .arg("__index-worker")
        .arg("--handshake")
        .arg(&handshake_path);
    if full {
        cmd.arg("--full");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let core_err = CoreError::IoError {
                operation: "spawn_background_worker".to_owned(),
                message: err.to_string(),
            };
            output::write_core_error(&core_err, json);
            return exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO);
        }
    };

    let deadline = Instant::now() + Duration::from_secs(10);
    let parsed_handshake = loop {
        if let Ok(bytes) = fs::read(&handshake_path) {
            if !bytes.is_empty() {
                if let Ok(parsed) = serde_json::from_slice::<WorkerHandshake>(&bytes) {
                    break Ok(parsed);
                }
            }
        }
        if let Ok(Some(_)) = child.try_wait() {
            break Err(CoreError::IoError {
                operation: "wait_worker_handshake".to_owned(),
                message: "El worker en segundo plano terminó antes de registrar el trabajo."
                    .to_owned(),
            });
        }
        if Instant::now() >= deadline {
            break Err(CoreError::IoError {
                operation: "wait_worker_handshake".to_owned(),
                message: "Tiempo de espera agotado al iniciar el worker de indexación.".to_owned(),
            });
        }
        thread::sleep(Duration::from_millis(10));
    };

    let _ = fs::remove_file(&handshake_path);

    match parsed_handshake {
        Ok(WorkerHandshake::Started(handle)) => handle_core_result(Ok(handle), json, |h| {
            output::write_index_async_started(&h, json, verbose)
        }),
        Ok(WorkerHandshake::Failed(err)) | Err(err) => {
            output::write_core_error(&err, json);
            exit_code(exit_codes::exit_code_for_core_error(&err))
        }
    }
}

fn run_internal_worker(repo_flag: Option<PathBuf>, full: bool, handshake_path: &Path) -> ExitCode {
    let target = repo_flag.unwrap_or_else(|| PathBuf::from("."));
    let mode = if full {
        IndexMode::Full
    } else {
        match resolve_effective_index_mode(&target, false) {
            Ok(resolved) => resolved,
            Err(err) => {
                write_worker_handshake(handshake_path, &WorkerHandshake::Failed(err));
                return exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO);
            }
        }
    };

    match reindex(&target, mode) {
        Ok(handle) => {
            let job_id = handle.job.job_id.clone();
            write_worker_handshake(handshake_path, &WorkerHandshake::Started(handle));
            match wait_for_index_job(&target, &job_id, None) {
                Ok(info) if info.status == IndexJobStatus::Completed => {
                    exit_code(exit_codes::EXIT_OK)
                }
                _ => exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO),
            }
        }
        Err(err) => {
            write_worker_handshake(handshake_path, &WorkerHandshake::Failed(err));
            exit_code(exit_codes::EXIT_INTERNAL_CORE_OR_IO)
        }
    }
}

fn write_worker_handshake(path: &Path, payload: &WorkerHandshake) {
    if let Ok(bytes) = serde_json::to_vec(payload) {
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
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
