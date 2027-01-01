#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod commands;

/// Builds and runs the Tauri 2 desktop application with pure IPC handlers.
pub fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::open_repo,
            commands::repo_status,
            commands::index_status,
            commands::start_reindex,
            commands::get_index_job,
            commands::remove_repo_index,
            commands::list_indexed_files,
            commands::file_history,
            commands::commit_summary,
            commands::commit_diff,
            commands::list_modules,
            commands::module_evolution,
            commands::ownership_stats,
        ])
        .run(tauri::generate_context!())
}
