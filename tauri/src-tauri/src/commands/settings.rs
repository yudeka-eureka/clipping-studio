//! `get_studio_config`, `update_settings`, `doctor`.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use tauri::State;

use crate::doctor::{self, DoctorReport};
use crate::error::AppResult;
use crate::models::ASPECTS;
use crate::state::AppState;
use crate::storage::settings::{AppSettings, WHISPER_LANGUAGES, WHISPER_MODELS};

fn labels(items: &[(&str, &str)]) -> Value {
    Value::Object(items.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>())
}

fn buffer_accounts(state: &AppState) -> AppResult<Vec<Value>> {
    state.db.with(|c| {
        let mut stmt = c.prepare("SELECT id, label FROM buffer_accounts ORDER BY created_at")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)? }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    })
}

/// The web `StudioConfig` shape plus desktop-only fields (`runtime`, `settings`, `paths`, ...).
pub async fn studio_config(state: &AppState) -> AppResult<Value> {
    let settings = state.settings()?;
    let caps = doctor::capabilities(state).await;
    let whisper_downloaded: Map<String, Value> = WHISPER_MODELS
        .iter()
        .map(|(m, _)| (m.to_string(), json!(crate::media::whisper::model_ready(&state.paths.models_dir, m))))
        .collect();
    Ok(json!({
        "runtime": "tauri",
        "app_version": env!("CARGO_PKG_VERSION"),
        "os": doctor::os_name(),
        "arch": std::env::consts::ARCH,
        // Web-compatible fields. Desktop has no BYOK keys: installed agents replace providers.
        "provider": settings.default_agent.clone().unwrap_or_default(),
        "public_mode": false,
        "providers": {},
        "has_key": false,
        "key_hint": "",
        "model": settings.default_agent.as_deref().and_then(|a| settings.model_for(a)).unwrap_or_default(),
        "ffmpeg": caps.ffmpeg,
        "subtitles_supported": caps.subtitles_supported,
        "face_tracking": caps.face_tracking,
        "whisper_model": settings.whisper_model,
        "whisper_models": WHISPER_MODELS.iter().map(|(m, _)| *m).collect::<Vec<_>>(),
        "whisper_model_labels": labels(WHISPER_MODELS),
        "whisper_downloaded": whisper_downloaded,
        "whisper_language": settings.whisper_language,
        "whisper_languages": WHISPER_LANGUAGES.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        "whisper_language_labels": labels(WHISPER_LANGUAGES),
        "subtitle_language": settings.subtitle_language,
        "subtitle_languages": crate::media::languages::subtitle_languages().iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        "aspects": ASPECTS.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
        "max_filesize_mb": 0,
        "max_duration_minutes": 0,
        "job_retention_hours": settings.job_retention_hours,
        "limits": {
            "cooldown_seconds": 0,
            "jobs_per_window": 0,
            "window_seconds": 0,
            "max_concurrent_jobs": settings.max_concurrent_jobs,
            "max_concurrent_renders": settings.max_concurrent_renders,
            "execution_timeout_minutes": settings.execution_timeout_minutes,
            "ai_timeout_minutes": settings.ai_timeout_minutes,
        },
        "media_host": settings.media_host,
        "buffer_accounts": buffer_accounts(state)?,
        "paths": {
            "data_dir": state.paths.data_dir.display().to_string(),
            "jobs_dir": state.paths.jobs_dir.display().to_string(),
            "branding_dir": state.paths.branding_dir.display().to_string(),
            "sep": std::path::MAIN_SEPARATOR.to_string(),
        },
        "settings": settings,
    }))
}

#[tauri::command]
pub async fn get_studio_config(state: State<'_, Arc<AppState>>) -> AppResult<Value> {
    studio_config(&state).await
}

/// Partial update: `{ "default_agent": "claude", "whisper_model": "medium" }`.
#[tauri::command]
pub async fn update_settings(state: State<'_, Arc<AppState>>, patch: Value) -> AppResult<AppSettings> {
    let next = state.settings()?.patched(&patch)?;
    next.save(&state.db)?;
    Ok(next)
}

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> AppResult<AppSettings> {
    state.settings()
}

/// `lang`: the UI language (`id` or `en`) the report's text is written in.
#[tauri::command]
pub async fn doctor(state: State<'_, Arc<AppState>>, lang: Option<String>) -> AppResult<DoctorReport> {
    Ok(doctor::run(&state, doctor::Lang::parse(lang.as_deref())).await)
}
