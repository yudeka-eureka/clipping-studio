//! Settings → Agen AI: scan installed agents, connect GUI apps over MCP, and the optional
//! (off by default) manual prompt-pack for web chat surfaces.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tauri::State;

use crate::agents::scanner::{self, ScanReport};
use crate::agents::{analysis, staging, AgentId};
use crate::commands::auth::require_auth;
use crate::error::{AppError, AppResult};
use crate::mcp::register::{self, McpTarget, ServerCommand};
use crate::models::{status, Job};
use crate::pipeline;
use crate::state::AppState;

async fn rescan(state: &AppState) -> AppResult<ScanReport> {
    let mut report = scanner::scan(&state.paths.data_dir).await;
    scanner::refresh_mcp(&mut report, &state.db);
    state.set_agents(report.clone());
    let mut settings = state.settings()?;
    settings.last_agent_scan = Some(report.scanned_at);
    // First scan: pick a ready CLI agent as the default so new projects work without a visit
    // to Settings.
    if settings.default_agent.is_none() {
        settings.default_agent = report
            .agents
            .iter()
            .find(|a| a.status == crate::agents::AgentStatus::Ready && a.verified)
            .map(|a| a.id.as_str().to_string());
    }
    settings.save(&state.db)?;
    Ok(report)
}

/// Cached scan unless `refresh` (MCP registration status is always re-read: it is cheap).
#[tauri::command]
pub async fn list_agents(state: State<'_, Arc<AppState>>, refresh: Option<bool>) -> AppResult<ScanReport> {
    match state.cached_agents() {
        Some(mut report) if !refresh.unwrap_or(false) => {
            scanner::refresh_mcp(&mut report, &state.db);
            Ok(report)
        }
        _ => rescan(&state).await,
    }
}

async fn set_mcp(state: &AppState, target: &str, connect: bool) -> AppResult<ScanReport> {
    let target = McpTarget::parse(target)?;
    let server = ServerCommand::current(&state.paths.data_dir)?;
    let agy_bin: Option<PathBuf> = match target {
        McpTarget::Antigravity => scanner::find_binary(AgentId::Agy.spec()),
        _ => None,
    };
    register::apply(target, connect.then_some(&server), agy_bin.as_deref()).await?;
    let mut report = match state.cached_agents() {
        Some(report) => report,
        None => scanner::scan(&state.paths.data_dir).await,
    };
    report.mcp_server = Some(server);
    scanner::refresh_mcp(&mut report, &state.db);
    state.set_agents(report.clone());
    Ok(report)
}

#[tauri::command]
pub async fn connect_mcp(state: State<'_, Arc<AppState>>, target: String) -> AppResult<ScanReport> {
    set_mcp(&state, &target, true).await
}

#[tauri::command]
pub async fn disconnect_mcp(state: State<'_, Arc<AppState>>, target: String) -> AppResult<ScanReport> {
    set_mcp(&state, &target, false).await
}

#[derive(Debug, Serialize)]
pub struct PromptPack {
    /// Prompt + metadata + transcript, ready to paste into a chat.
    pub prompt: String,
    pub schema: Value,
}

fn manual_mode_job(state: &AppState, job_id: &str) -> AppResult<Job> {
    if !state.settings()?.manual_prompt_pack {
        return Err(AppError::Invalid(
            "Ekspor prompt manual sedang nonaktif. Aktifkan di Pengaturan → Lanjutan.".into(),
        ));
    }
    let job = state.store.get(job_id)?;
    if job.status != status::AWAITING_MCP {
        return Err(AppError::Conflict("Proyek ini tidak sedang menunggu analisis.".into()));
    }
    Ok(job)
}

#[tauri::command]
pub async fn get_prompt_pack(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<PromptPack> {
    let job = manual_mode_job(&state, &job_id)?;
    let ctx = staging::load(&state.paths.job_dir(&job.id)?, job.meta.as_ref().map(|m| m.duration).unwrap_or(0.0))?;
    let mut prompt = ctx.prompt.clone();
    if ctx.has_transcript {
        let transcript = std::fs::read_to_string(ctx.file(staging::TRANSCRIPT_FILE)).unwrap_or_default();
        prompt.push_str("\n\n## transcript.txt\n");
        prompt.push_str(&transcript);
    }
    prompt.push_str("\n\n## schema.json\n");
    prompt.push_str(&serde_json::to_string_pretty(&analysis::schema(false))?);
    Ok(PromptPack { prompt, schema: analysis::schema(false) })
}

/// Paste the JSON a web chat returned. Same validation and render path as MCP submissions.
#[tauri::command]
pub async fn submit_manual_analysis(state: State<'_, Arc<AppState>>, job_id: String, text: String) -> AppResult<Job> {
    require_auth(&state, "mengirim hasil analisis")?;
    let job = manual_mode_job(&state, &job_id)?;
    let value = analysis::extract_json(&text)
        .ok_or_else(|| AppError::Invalid("Tidak menemukan JSON berisi `summary` dan `clips` di teks itu.".into()))?;
    let duration = job.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
    let result = analysis::validate(&value, duration, &job.options).map_err(AppError::Invalid)?;
    let clip_ids = pipeline::apply_analysis(&state, &job.id, &result)?;
    state.store.log(&job.id, format!("Analisis manual diterima: {} klip.", clip_ids.len()));
    pipeline::spawn(state.inner().clone(), job.id.clone(), pipeline::RunRequest::Render { clip_ids });
    state.store.get(&job.id)
}
