//! `#[tauri::command]` entry points. Each module stays thin: validate input, call into
//! storage / pipeline / agents, return JSON the frontend already understands.

pub mod settings;
