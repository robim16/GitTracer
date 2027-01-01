#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

fn main() {
    if let Err(err) = gittracer_tauri_lib::run() {
        eprintln!("Error fatal al iniciar gitTracer Desktop: {err}");
        std::process::exit(1);
    }
}
