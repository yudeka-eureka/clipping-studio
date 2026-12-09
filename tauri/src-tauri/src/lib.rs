//! Clipping Studio desktop core.
//!
//! `run()` starts the Tauri app. The same binary started with `--mcp` runs the local MCP stdio
//! server instead (see `mcp`), sharing the SQLite database in the app data dir.

pub mod commands;
pub mod doctor;
pub mod error;
pub mod events;
pub mod headless;
pub mod models;
pub mod state;
pub mod storage;
pub mod sys;

use std::sync::Arc;

use tauri::Manager;

use crate::events::TauriEvents;
use crate::state::AppState;

/// `--doctor`, `--version`, `--mcp`: run without a window. `None` means start the GUI.
pub fn run_headless(args: &[String]) -> Option<i32> {
    headless::run(args)
}

pub fn run() {
    sys::env_path::warm_up();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .level_for("tao", log::LevelFilter::Warn)
                .level_for("wry", log::LevelFilter::Warn)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = match std::env::var_os("CLIPPING_STUDIO_DATA_DIR") {
                Some(dir) => dir.into(),
                None => app.path().app_data_dir()?,
            };
            let state = AppState::new(data_dir, Arc::new(TauriEvents(app.handle().clone())))
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            log::info!("data dir: {}", state.paths.data_dir.display());
            app.manage(state.clone());

            // Probe slow capabilities (facetrack sidecar start-up) off the UI thread.
            tauri::async_runtime::spawn(async move {
                let caps = doctor::capabilities(&state).await;
                log::info!("capabilities: {caps:?}");
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_studio_config,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::doctor,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Clipping Studio");
}
