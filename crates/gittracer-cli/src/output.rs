use std::env;
use std::io::{self, IsTerminal, Write};

use gittracer_core::{
    ApplyResult, ChangeType, ConfidenceLevel, CoreError, DiffPreview, ErrorEnvelope,
    EvidenceSource, FileHistoryResult, IndexJobHandle, IndexJobInfo, IndexMode, IndexState,
    IndexStatus, ModuleEvolution, ModuleSource, ModuleSummary, OperationKind, OwnershipSummary,
    PreviewWarningCode, RepoHandle, RepoStatus, RetrievalIndexState, RetrievalResult,
    RetrievalStatus, WorktreeEntryKind,
};
use serde::Serialize;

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
        "  Índice causal: Listo para indexar (ejecuta 'gittracer index')"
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

/// Renders the result of `gittracer status` to `stdout`.
pub fn write_status_success(status: &RepoStatus, json: bool, verbose: bool) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(status).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Estado del repositorio", "1;36", color);
    writeln!(stdout, "{title}: {}", status.name)?;
    writeln!(stdout, "  Identificador: {}", status.repo_id)?;
    writeln!(stdout, "  Rama / HEAD: {}", format_head_summary(status))?;
    writeln!(
        stdout,
        "  Workspace local: {}",
        if status.workspace_initialized {
            "Inicializado"
        } else {
            "No inicializado (ejecuta 'gittracer open' para registrarlo)"
        }
    )?;
    writeln!(
        stdout,
        "  Índice causal: {}",
        index_state_label(status.index_state, color)
    )?;

    if status.worktree.is_clean {
        let clean_label = style("Limpio", "32", color);
        writeln!(stdout, "  Working tree: {clean_label}")?;
    } else {
        let dirty_label = style("Con cambios pendientes", "33", color);
        writeln!(
            stdout,
            "  Working tree: {dirty_label} (staged: {}, modificados: {}, sin rastrear: {})",
            status.worktree.staged, status.worktree.modified, status.worktree.untracked
        )?;
    }

    if verbose {
        writeln!(stdout, "  Diagnóstico técnico:")?;
        writeln!(stdout, "    Raíz canónica: {}", status.canonical_root)?;
        writeln!(stdout, "    Directorio .git: {}", status.git_dir)?;
        writeln!(stdout, "    Directorio de datos: {}", status.data_dir)?;
        writeln!(
            stdout,
            "    Worktree vinculado: {}",
            if status.is_worktree { "sí" } else { "no" }
        )?;
        writeln!(stdout, "    CORE_API_VERSION: {}", status.api_version)?;
        writeln!(stdout, "    Verificado (UTC): {}", status.checked_at_utc)?;
        writeln!(
            stdout,
            "    Flags post-MVP: multimedia={}, ci_diagnostics={}, operator_mode={}",
            status.feature_flags.multimedia,
            status.feature_flags.ci_diagnostics,
            status.feature_flags.operator_mode
        )?;
        if !status.worktree.entries.is_empty() {
            writeln!(stdout, "    Rutas afectadas:")?;
            for entry in &status.worktree.entries {
                writeln!(
                    stdout,
                    "      - [{}] {}",
                    entry_kind_label(entry.status),
                    entry.path
                )?;
            }
        }
    }

    stdout.flush()
}

fn format_head_summary(status: &RepoStatus) -> String {
    if status.is_unborn {
        let branch = status.head_branch.as_deref().unwrap_or("(sin rama)");
        return format!("{branch} (sin commits iniciales / unborn HEAD)");
    }

    let commit_info = match &status.head_commit {
        Some(head) => format!("{} ({})", head.short_hash, head.commit_time_utc),
        None => "sin commit".to_owned(),
    };

    if status.is_detached {
        format!("HEAD separado @ {commit_info}")
    } else {
        let branch = status.head_branch.as_deref().unwrap_or("(desconocida)");
        format!("{branch} @ {commit_info}")
    }
}

const fn entry_kind_label(kind: WorktreeEntryKind) -> &'static str {
    match kind {
        WorktreeEntryKind::Staged => "staged",
        WorktreeEntryKind::Modified => "modificado",
        WorktreeEntryKind::Untracked => "sin rastrear",
        WorktreeEntryKind::Conflicted => "conflicto",
    }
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
    if let CoreError::AmbiguousDate { candidates, .. } = err {
        for cand in candidates {
            let short: String = cand.commit_hash.chars().take(7).collect();
            let _ = writeln!(
                stderr,
                "  - {short} ({}): {}",
                cand.timestamp_utc, cand.message_subject
            );
        }
    }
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

#[derive(Serialize)]
struct IndexCommandJsonOutput<'a> {
    api_version: &'a str,
    repo_id: &'a str,
    job: &'a IndexJobInfo,
    index_status: &'a IndexStatus,
}

/// Renders the completed result of `gittracer index` to `stdout`.
pub fn write_index_success(
    job: &IndexJobInfo,
    status: &IndexStatus,
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let payload = IndexCommandJsonOutput {
            api_version: &status.api_version,
            repo_id: &status.repo_id,
            job,
            index_status: status,
        };
        let serialized = serde_json::to_string_pretty(&payload).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Indexación completada", "1;32", color);
    writeln!(stdout, "{title}: {}", status.repo_id)?;
    writeln!(
        stdout,
        "  Modo: {}",
        match job.mode {
            IndexMode::Full => "Completo",
            IndexMode::Incremental => "Incremental",
        }
    )?;
    writeln!(stdout, "  Trabajo: {}", job.job_id)?;
    writeln!(stdout, "  Commits procesados: {}", job.processed_commits)?;
    writeln!(
        stdout,
        "  Total en índice: {} commits, {} archivos",
        status.indexed_commits_count, status.indexed_files_count
    )?;
    writeln!(
        stdout,
        "  Último commit indexado: {}",
        status
            .last_indexed_commit
            .as_deref()
            .unwrap_or("(repositorio vacío sin commits)")
    )?;

    if verbose {
        writeln!(stdout, "  Diagnóstico técnico:")?;
        writeln!(stdout, "    Base SQLite: {}", status.db_path)?;
        writeln!(
            stdout,
            "    Versión de esquema: v{}",
            status.schema_version.unwrap_or(0)
        )?;
        writeln!(stdout, "    Inicio (UTC): {}", job.started_at_utc)?;
        if let Some(ref finished) = job.finished_at_utc {
            writeln!(stdout, "    Fin (UTC): {finished}")?;
        }
    }

    stdout.flush()
}

/// Renders the non-blocking handle returned by `gittracer index --no-wait` to `stdout`.
pub fn write_index_async_started(
    handle: &IndexJobHandle,
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(handle).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Indexación iniciada en segundo plano", "1;36", color);
    writeln!(stdout, "{title}: {}", handle.repo_id)?;
    writeln!(stdout, "  Trabajo: {}", handle.job.job_id)?;
    writeln!(
        stdout,
        "  Modo: {}",
        match handle.job.mode {
            IndexMode::Full => "Completo",
            IndexMode::Incremental => "Incremental",
        }
    )?;
    writeln!(stdout, "  Estado: En ejecución (running)")?;

    if verbose {
        writeln!(stdout, "  Diagnóstico técnico:")?;
        writeln!(stdout, "    CORE_API_VERSION: {}", handle.api_version)?;
        writeln!(stdout, "    Inicio (UTC): {}", handle.job.started_at_utc)?;
    }

    stdout.flush()
}

fn index_state_label(state: IndexState, color: bool) -> String {
    match state {
        IndexState::NotIndexed => "Sin indexar (ejecuta 'gittracer index' para indexar)".to_owned(),
        IndexState::Indexed => style("Indexado al día", "32", color),
        IndexState::Behind => style(
            "Pendiente de actualización (ejecuta 'gittracer index')",
            "33",
            color,
        ),
        IndexState::Stale => style(
            "Inconsistente / stale (ejecuta 'gittracer index --full')",
            "31",
            color,
        ),
        IndexState::Indexing => style("Indexación en curso", "36", color),
    }
}

/// Emits a non-blocking warning in Spanish to `stderr` when query data comes from a `stale` index.
pub fn write_stale_warning() {
    let mut stderr = io::stderr().lock();
    let color = should_use_color(stderr.is_terminal());
    let prefix = style("Advertencia", "1;33", color);
    let _ = writeln!(
        stderr,
        "{prefix}: el índice está desactualizado (stale). Ejecuta 'gittracer index --full' para actualizarlo."
    );
    let _ = stderr.flush();
}

/// Renders the result of `gittracer history <path>` to `stdout`.
pub fn write_history_success(
    result: &FileHistoryResult,
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(result).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Historial de", "1;36", color);
    writeln!(stdout, "{title}: {}", result.resolved_current_path)?;
    writeln!(stdout, "Archivo ID:   {}", result.file_id)?;

    let status_text = if result.is_deleted {
        style("eliminado", "31", color)
    } else {
        style("activo", "32", color)
    };
    let follow_text = if result.follow_renames { "sí" } else { "no" };
    writeln!(
        stdout,
        "Estado:       {status_text} ({} eventos, seguimiento de renames: {follow_text})",
        result.total_entries
    )?;

    if result.requested_path != result.resolved_current_path {
        writeln!(stdout, "Ruta pedida:  {}", result.requested_path)?;
    }
    if result.has_multiple_lineages_for_path {
        writeln!(
            stdout,
            "Nota:         existen múltiples linajes históricos para esta ruta (se muestra el más reciente)."
        )?;
    }
    writeln!(stdout)?;

    for entry in &result.entries {
        let short_hash: String = entry.commit_hash.chars().take(7).collect();
        let badge = change_type_badge(entry.change_type, color);
        writeln!(
            stdout,
            "  {badge} {}  {}  {} ({} <{}>)",
            entry.authored_at,
            short_hash,
            entry.message_subject,
            entry.author_name,
            entry.author_email
        )?;
        if entry.change_type == ChangeType::Rename {
            let old_p = entry.old_path_at_commit.as_deref().unwrap_or("?");
            writeln!(
                stdout,
                "           rename: {old_p} -> {}",
                entry.path_at_commit
            )?;
        }
    }

    if verbose {
        writeln!(stdout)?;
        writeln!(stdout, "Diagnóstico técnico:")?;
        writeln!(stdout, "  CORE_API_VERSION: {}", result.api_version)?;
        writeln!(stdout, "  Repositorio ID:   {}", result.repo_id)?;
        writeln!(
            stdout,
            "  Índice stale:     {}",
            if result.is_stale { "sí" } else { "no" }
        )?;
    }

    stdout.flush()
}

fn change_type_badge(change_type: ChangeType, color: bool) -> String {
    match change_type {
        ChangeType::Add => style("[add]   ", "32", color),
        ChangeType::Mod => style("[mod]   ", "34", color),
        ChangeType::Del => style("[del]   ", "31", color),
        ChangeType::Rename => style("[rename]", "1;35", color),
    }
}

/// Renders the result of `gittracer explain <query>` to `stdout`.
pub fn write_explain_success(
    result: &RetrievalResult,
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(result).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let conf_label = match result.confidence {
        ConfidenceLevel::Low => style("baja", "33", color),
        ConfidenceLevel::Medium => style("media", "36", color),
        ConfidenceLevel::High => style("alta", "32", color),
    };
    let status_label = match result.status {
        RetrievalStatus::Ok => "ok",
        RetrievalStatus::NotFound => "no encontrado",
        RetrievalStatus::IncompleteIndex => "índice incompleto",
    };
    let index_label = match result.index_state {
        RetrievalIndexState::Fresh => "fresh",
        RetrievalIndexState::Stale => "stale",
        RetrievalIndexState::Empty => "empty",
        RetrievalIndexState::NoVectors => "no_vectors",
    };

    writeln!(
        stdout,
        "Confianza: {conf_label} | Estado: {status_label} | Índice: {index_label}"
    )?;

    if result.items.is_empty() {
        writeln!(stdout, "{}", result.message)?;
        if verbose {
            write_explain_verbose_footer(&mut stdout, result)?;
        }
        return stdout.flush();
    }

    writeln!(stdout)?;
    for (idx, item) in result.items.iter().enumerate() {
        let short_hash: String = item.commit_hash.chars().take(7).collect();
        let source_label = match item.source {
            EvidenceSource::Vector => "vector",
            EvidenceSource::Structure => "structure",
            EvidenceSource::Hybrid => "hybrid",
        };
        let path_part = match item.path_at_commit.as_deref() {
            Some(path) => format!(" | ruta: {path}"),
            None => String::new(),
        };
        writeln!(
            stdout,
            "{}. [{}] {}  {} ({}){path_part} | score: {:.3} ({source_label})",
            idx + 1,
            short_hash,
            item.commit_time,
            item.author_name,
            item.author_email,
            item.score
        )?;
        for line in item.fragment.lines() {
            writeln!(stdout, "   {line}")?;
        }
        if verbose {
            writeln!(
                stdout,
                "   scores parciales: vector={:.3}, structural={:.3}, lineage={:.3}, temporal={:.3}",
                item.partial_scores.vector,
                item.partial_scores.structural,
                item.partial_scores.lineage,
                item.partial_scores.temporal
            )?;
            if let Some(ref fid) = item.file_id {
                writeln!(stdout, "   file_id: {fid}")?;
            }
        }
    }

    if verbose {
        write_explain_verbose_footer(&mut stdout, result)?;
    }

    stdout.flush()
}

fn write_explain_verbose_footer(
    stdout: &mut impl Write,
    result: &RetrievalResult,
) -> io::Result<()> {
    writeln!(stdout)?;
    writeln!(stdout, "Diagnóstico técnico:")?;
    writeln!(stdout, "  CORE_API_VERSION: {}", result.api_version)?;
    writeln!(stdout, "  Repositorio ID:   {}", result.repo_id)?;
    writeln!(stdout, "  Candidatos:       {}", result.total_candidates)?;
    writeln!(
        stdout,
        "  Pesos aplicados:  vector={:.3}, structural={:.3}, lineage={:.3}, temporal={:.3}",
        result.weights_used.vector,
        result.weights_used.structural,
        result.weights_used.lineage,
        result.weights_used.temporal
    )?;
    if let Some(reason) = result.stale_reason {
        writeln!(stdout, "  Motivo stale:     {reason:?}")?;
    }
    Ok(())
}

/// Renders a read-only [`DiffPreview`] to `stdout` in Spanish or JSON.
pub fn write_diff_preview(preview: &DiffPreview, json: bool, verbose: bool) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(preview).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let op_label = match preview.operation_kind {
        OperationKind::Restore => "restauración selectiva",
        OperationKind::PartialRevert => "reversión parcial",
    };
    let title = style(&format!("Preview de {op_label}"), "1;36", color);
    writeln!(stdout, "{title}")?;
    writeln!(stdout, "  Preview-ID:  {}", preview.preview_id)?;
    writeln!(stdout, "  Expira (UTC): {}", preview.expires_at_utc)?;
    writeln!(
        stdout,
        "  Objetivo:    {} ({})",
        preview.target_spec,
        &preview.target_commit_hash[..7.min(preview.target_commit_hash.len())]
    )?;
    writeln!(
        stdout,
        "  Resumen:     {} archivo(s), +{} / -{} línea(s){}",
        preview.stats.files_affected,
        preview.stats.additions,
        preview.stats.deletions,
        if preview.stats.has_conflicts {
            " [CON CONFLICTOS]"
        } else {
            ""
        }
    )?;

    if !preview.warnings.is_empty() {
        writeln!(stdout, "  Advertencias:")?;
        for warning in &preview.warnings {
            let code_label = warning_code_label(warning.code);
            let warn_tag = style(code_label, "33", color);
            writeln!(stdout, "    - [{warn_tag}] {}", warning.message)?;
        }
    }

    for file in &preview.files {
        writeln!(stdout)?;
        let header = match file.historical_path.as_deref() {
            Some(old) => format!("Archivo: {} (linaje desde {old})", file.current_path),
            None => format!("Archivo: {}", file.current_path),
        };
        writeln!(stdout, "  {}", style(&header, "1", color))?;
        if file.has_conflict {
            writeln!(
                stdout,
                "    {}",
                style(
                    "CONFLICTO detectado en reverse-patch en memoria (apply abortará sin escribir marcadores).",
                    "1;31",
                    color
                )
            )?;
        } else if file.unified_diff.is_empty() {
            writeln!(stdout, "    (sin cambios efectivos)")?;
        } else {
            for line in file.unified_diff.lines() {
                writeln!(stdout, "    {line}")?;
            }
        }
    }

    writeln!(stdout)?;
    let apply_cmd = match preview.operation_kind {
        OperationKind::Restore => "restore",
        OperationKind::PartialRevert => "revert-partial",
    };
    writeln!(
        stdout,
        "No se modificó el repositorio. Para aplicar ejecuta 'gittracer {apply_cmd} ... --apply --preview-id {}'",
        preview.preview_id
    )?;

    if verbose {
        writeln!(stdout)?;
        writeln!(stdout, "Diagnóstico técnico:")?;
        writeln!(stdout, "  CORE_API_VERSION: {}", preview.api_version)?;
        writeln!(stdout, "  Repositorio ID:   {}", preview.repo_id)?;
        writeln!(stdout, "  HEAD snapshot:    {}", preview.head_commit_hash)?;
        writeln!(stdout, "  Creado (UTC):     {}", preview.created_at_utc)?;
    }

    stdout.flush()
}

/// Renders an [`ApplyResult`] to `stdout` in Spanish or JSON.
pub fn write_apply_result(result: &ApplyResult, json: bool, verbose: bool) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let serialized = serde_json::to_string_pretty(result).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let op_label = match result.operation_kind {
        OperationKind::Restore => "Restauración selectiva aplicada",
        OperationKind::PartialRevert => "Reversión parcial aplicada",
    };
    let title = style(op_label, "1;32", color);
    writeln!(stdout, "{title}")?;
    writeln!(stdout, "  Commit:      {}", result.commit_hash)?;
    writeln!(
        stdout,
        "  Rama:        {}{}",
        result.branch_name,
        if result.created_branch {
            " (nueva rama)"
        } else {
            ""
        }
    )?;
    writeln!(stdout, "  Rutas:       {}", result.applied_paths.join(", "))?;
    writeln!(stdout, "  Preview-ID:  {}", result.preview_id)?;

    if verbose {
        writeln!(stdout)?;
        writeln!(stdout, "Mensaje de commit:")?;
        for line in result.commit_message.lines() {
            writeln!(stdout, "  {line}")?;
        }
    }

    stdout.flush()
}

#[derive(Serialize)]
struct ModuleListJsonOutput<'a> {
    api_version: &'a str,
    modules: &'a [ModuleSummary],
}

#[derive(Serialize)]
struct ModuleDetailJsonOutput<'a> {
    api_version: &'a str,
    evolution: &'a ModuleEvolution,
    ownership: &'a OwnershipSummary,
}

/// Renders `gittracer module --list` to `stdout`.
pub fn write_module_list_success(
    api_version: &str,
    modules: &[ModuleSummary],
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let payload = ModuleListJsonOutput {
            api_version,
            modules,
        };
        let serialized = serde_json::to_string_pretty(&payload).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Módulos indexados", "1;36", color);
    writeln!(stdout, "{title} ({})", modules.len())?;

    if modules.is_empty() {
        writeln!(stdout, "  No hay módulos registrados en el índice local.")?;
        return stdout.flush();
    }

    for m in modules {
        let source_label = module_source_label(m.source);
        let prefix_display = if m.path_prefix.is_empty() {
            "(raíz)".to_owned()
        } else {
            m.path_prefix.clone()
        };
        writeln!(
            stdout,
            "  - {} [{}] | prefijo: {prefix_display} | commits: {} | archivos: {}",
            m.name, source_label, m.commit_count, m.file_count
        )?;
        if verbose {
            writeln!(
                stdout,
                "      module_id: {} | is_root: {}",
                m.module_id, m.is_root
            )?;
        }
    }

    stdout.flush()
}

/// Renders `gittracer module <name>` (evolution, ownership, and basic clusters) to `stdout`.
pub fn write_module_detail_success(
    evolution: &ModuleEvolution,
    ownership: &OwnershipSummary,
    json: bool,
    verbose: bool,
) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if json {
        let payload = ModuleDetailJsonOutput {
            api_version: &evolution.api_version,
            evolution,
            ownership,
        };
        let serialized = serde_json::to_string_pretty(&payload).map_err(io::Error::other)?;
        writeln!(stdout, "{serialized}")?;
        return stdout.flush();
    }

    let color = should_use_color(stdout.is_terminal());
    let title = style("Módulo", "1;36", color);
    let prefix_display = if evolution.module.path_prefix.is_empty() {
        "(raíz)".to_owned()
    } else {
        evolution.module.path_prefix.clone()
    };
    writeln!(stdout, "{title}: {}", evolution.module.name)?;
    writeln!(
        stdout,
        "  ID: {} | Origen: {} | Prefijo: {prefix_display}",
        evolution.module.module_id,
        module_source_label(evolution.module.source)
    )?;

    if evolution.from_utc.is_some() || evolution.to_utc.is_some() {
        writeln!(
            stdout,
            "  Rango UTC: {} .. {}",
            evolution.from_utc.as_deref().unwrap_or("*"),
            evolution.to_utc.as_deref().unwrap_or("*")
        )?;
    }

    writeln!(
        stdout,
        "  Métricas: {} commit(s) ({} cross-module), {} archivo(s) único(s), {} autor(es) único(s)",
        evolution.commit_count,
        evolution.cross_module_commit_count,
        evolution.unique_file_count,
        evolution.unique_author_count
    )?;

    if evolution.commits.is_empty() {
        writeln!(stdout)?;
        writeln!(stdout, "Sin commits en el rango temporal consultado.")?;
        return stdout.flush();
    }

    writeln!(stdout)?;
    writeln!(stdout, "{}", style("Ownership objetivo:", "1", color))?;
    for author in &ownership.authors {
        writeln!(
            stdout,
            "  - {} <{}> | commits: {} ({:.2}%) | archivos: {} ({:.2}%) | score: {:.2}%",
            author.display_name,
            author.author_email,
            author.unique_commits,
            author.commit_share_pct,
            author.files_touched,
            author.file_touch_share_pct,
            author.ownership_score
        )?;
    }

    writeln!(stdout)?;
    writeln!(stdout, "{}", style("Evolución de commits:", "1", color))?;
    for commit in &evolution.commits {
        let short_hash: String = commit.hash.chars().take(7).collect();
        let cross_tag = if commit.cross_module {
            let tag = style(
                &format!("[cross-module: {}]", commit.touched_modules.join(", ")),
                "33",
                color,
            );
            format!(" {tag}")
        } else {
            String::new()
        };
        writeln!(
            stdout,
            "  - {short_hash} {} {} <{}> — {}{cross_tag}",
            commit.authored_at_utc, commit.author_name, commit.author_email, commit.message_subject
        )?;
        if verbose && !commit.files_in_module.is_empty() {
            writeln!(
                stdout,
                "      archivos: {}",
                commit.files_in_module.join(", ")
            )?;
        }
    }

    if !evolution.clusters.is_empty() {
        writeln!(stdout)?;
        writeln!(
            stdout,
            "{}",
            style("Clusters básicos relacionados:", "1", color)
        )?;
        for cluster in &evolution.clusters {
            let short_hashes: Vec<String> = cluster
                .commit_hashes
                .iter()
                .map(|h| h.chars().take(7).collect())
                .collect();
            writeln!(
                stdout,
                "  - {} [ventana {}d]: {} ({})",
                cluster.label,
                cluster.window_days,
                short_hashes.join(", "),
                cluster.cluster_id
            )?;
        }
    }

    if verbose {
        writeln!(stdout)?;
        writeln!(stdout, "Diagnóstico técnico:")?;
        writeln!(stdout, "  CORE_API_VERSION: {}", evolution.api_version)?;
        writeln!(
            stdout,
            "  Total toques archivo: {}",
            ownership.total_file_touches
        )?;
    }

    stdout.flush()
}

const fn module_source_label(source: ModuleSource) -> &'static str {
    match source {
        ModuleSource::Explicit => "explícito",
        ModuleSource::Heuristic => "heurístico",
        ModuleSource::Root => "raíz",
    }
}

const fn warning_code_label(code: PreviewWarningCode) -> &'static str {
    match code {
        PreviewWarningCode::DirtyWorktree => "DirtyWorktree",
        PreviewWarningCode::RenameDetected => "RenameDetected",
        PreviewWarningCode::RelatedTestsLikely => "RelatedTestsLikely",
        PreviewWarningCode::ConflictDetected => "ConflictDetected",
        PreviewWarningCode::NoChanges => "NoChanges",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::should_use_color;

    static NO_COLOR_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn no_color_env_controls_ansi_when_tty_is_true() {
        let _guard = NO_COLOR_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let prev = std::env::var_os("NO_COLOR");

        assert!(!should_use_color(false));

        std::env::set_var("NO_COLOR", "1");
        assert!(!should_use_color(true));

        std::env::set_var("NO_COLOR", "");
        assert!(should_use_color(true));

        std::env::remove_var("NO_COLOR");
        assert!(should_use_color(true));

        match prev {
            Some(v) => std::env::set_var("NO_COLOR", v),
            None => std::env::remove_var("NO_COLOR"),
        }
    }
}
