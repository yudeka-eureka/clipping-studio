//! Buffer accounts, the video host and posting clips (Settings → Publikasi and the clip studio).
//! Keys and secrets go straight to the OS keychain; nothing secret is ever returned.

use std::sync::Arc;

use serde_json::{json, Value};
use tauri::State;

use crate::commands::auth::require_auth;
use crate::error::AppResult;
use crate::models::Job;
use crate::publish::{self, buffer, mediahost, PublishRequest};
use crate::state::AppState;

#[tauri::command]
pub fn buffer_accounts(state: State<'_, Arc<AppState>>) -> AppResult<Value> {
    Ok(json!({ "accounts": buffer::accounts(&state)? }))
}

#[tauri::command]
pub async fn add_buffer_account(state: State<'_, Arc<AppState>>, label: String, api_key: String) -> AppResult<Value> {
    let added = buffer::add_account(&state, &label, &api_key).await?;
    Ok(json!({ "added": added, "accounts": buffer::accounts(&state)? }))
}

#[tauri::command]
pub fn rename_buffer_account(state: State<'_, Arc<AppState>>, account_id: String, label: String) -> AppResult<Value> {
    buffer::rename_account(&state, &account_id, &label)?;
    Ok(json!({ "accounts": buffer::accounts(&state)? }))
}

#[tauri::command]
pub fn remove_buffer_account(state: State<'_, Arc<AppState>>, account_id: String) -> AppResult<Value> {
    buffer::remove_account(&state, &account_id)?;
    Ok(json!({ "accounts": buffer::accounts(&state)? }))
}

#[tauri::command]
pub async fn buffer_channels(
    state: State<'_, Arc<AppState>>,
    refresh: Option<bool>,
    account_id: Option<String>,
) -> AppResult<Value> {
    let (channels, errors) =
        buffer::channels_and_errors(&state, refresh.unwrap_or(false), account_id.as_deref()).await?;
    Ok(json!({ "channels": channels, "errors": errors, "accounts": buffer::accounts(&state)? }))
}

#[tauri::command]
pub fn get_media_host(state: State<'_, Arc<AppState>>) -> AppResult<Value> {
    mediahost::public_view(&state)
}

#[tauri::command]
pub fn save_media_host(
    state: State<'_, Arc<AppState>>,
    provider: String,
    credentials: mediahost::Creds,
) -> AppResult<Value> {
    mediahost::save(&state, &provider, &credentials)?;
    mediahost::public_view(&state)
}

#[tauri::command]
pub fn remove_media_host(state: State<'_, Arc<AppState>>, provider: String) -> AppResult<Value> {
    mediahost::remove(&state, &provider)?;
    mediahost::public_view(&state)
}

/// Tests the stored credentials of `provider`.
#[tauri::command]
pub async fn test_media_host(state: State<'_, Arc<AppState>>, provider: String) -> AppResult<Value> {
    let creds = mediahost::load(&state, &provider)?;
    let message = mediahost::check(&state.http, &provider, &creds).await?;
    Ok(json!({ "ok": true, "message": message }))
}

#[tauri::command]
pub async fn publish_clip(
    state: State<'_, Arc<AppState>>,
    job_id: String,
    clip_id: String,
    body: PublishRequest,
) -> AppResult<Job> {
    require_auth(&state, "memposting klip")?;
    publish::start(&state, &job_id, &clip_id, body).await
}

#[tauri::command]
pub async fn refresh_publish(state: State<'_, Arc<AppState>>, job_id: String, clip_id: String) -> AppResult<Job> {
    publish::refresh(&state, &job_id, &clip_id).await
}
