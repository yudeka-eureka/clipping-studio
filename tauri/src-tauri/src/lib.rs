//! Clipping Studio desktop core.
//!
//! `run()` starts the Tauri app. The same binary started with `--mcp` runs the local MCP stdio
//! server instead (see `mcp`), sharing the SQLite database in the app data dir.

pub mod agents;
pub mod commands;
pub mod doctor;
pub mod error;
pub mod events;
pub mod headless;
pub mod mcp;
pub mod media;
pub mod models;
pub mod pipeline;
pub mod publish;
pub mod state;
pub mod storage;
pub mod sys;
pub mod telemetry;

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
            // Clips, thumbnails and branding are served straight from disk via the asset protocol.
            // The static scope covers the default data dir; this also covers a custom one.
            app.asset_protocol_scope().allow_directory(&state.paths.data_dir, true)?;
            let resume = pipeline::recover_interrupted(&state).unwrap_or_else(|err| {
                log::warn!("job recovery failed: {err}");
                Vec::new()
            });
            if let Err(err) = publish::recover_interrupted(&state) {
                log::warn!("publish recovery failed: {err}");
            }
            app.manage(state.clone());
            // Analyses submitted by GUI agents through `--mcp` (another process) start rendering here.
            pipeline::watch_mcp_submissions(state.clone());
            telemetry::spawn(state.clone());
            if !resume.is_empty() {
                log::info!("resuming {} interrupted job(s)", resume.len());
            }
            for job_id in resume {
                pipeline::spawn(state.clone(), job_id, pipeline::RunRequest::Resume);
            }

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
            commands::auth::auth_login,
            commands::auth::auth_register,
            commands::auth::auth_me,
            commands::auth::auth_logout,
            commands::jobs::list_jobs,
            commands::jobs::get_job,
            commands::jobs::create_job,
            commands::jobs::retry_job,
            commands::jobs::rerender_job,
            commands::jobs::cancel_job,
            commands::jobs::delete_job,
            commands::jobs::set_job_pinned,
            commands::jobs::add_clip,
            commands::jobs::update_clip,
            commands::jobs::delete_clip,
            commands::jobs::export_clips,
            commands::jobs::open_job_folder,
            commands::jobs::get_transcript,
            commands::agents::list_agents,
            commands::agents::connect_mcp,
            commands::agents::disconnect_mcp,
            commands::agents::get_prompt_pack,
            commands::agents::submit_manual_analysis,
            commands::publish::buffer_accounts,
            commands::publish::add_buffer_account,
            commands::publish::rename_buffer_account,
            commands::publish::remove_buffer_account,
            commands::publish::buffer_channels,
            commands::publish::get_media_host,
            commands::publish::save_media_host,
            commands::publish::remove_media_host,
            commands::publish::test_media_host,
            commands::publish::publish_clip,
            commands::publish::refresh_publish,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Clipping Studio");
}
