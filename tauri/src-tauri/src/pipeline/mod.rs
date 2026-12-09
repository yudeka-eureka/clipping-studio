//! Job pipeline: import/download → transcribe → analyze → render.
//! Port of `backend/app/pipeline.py`; every stage reports through `JobStore` events.

pub mod silence;
pub mod source;
pub mod subtitles;

use std::path::PathBuf;
use std::sync::Arc;

use crate::error::{AppError, AppResult};
use crate::models::{clip_status, status};
use crate::state::AppState;

/// What a spawned pipeline task should do.
#[derive(Debug, Clone)]
pub enum RunRequest {
    /// A new job: import a local file by path, or download the job's `source_url`.
    Start { local_source: Option<PathBuf> },
    /// Retry: continue from the last finished stage.
    Resume,
    /// Render these clips (all when empty) with the job's current options.
    Render { clip_ids: Vec<String> },
}

/// Run `request` for the job in the background. Failures end up on the job (`status = error`).
pub fn spawn(state: Arc<AppState>, job_id: String, request: RunRequest) {
    tauri::async_runtime::spawn(async move {
        let token = state.runtime.token(&job_id);
        let result = tokio::select! {
            result = run(&state, &job_id, request) => result,
            _ = token.cancelled() => Err(AppError::Cancelled),
        };
        if let Err(err) = result {
            fail(&state, &job_id, &err);
        }
    });
}

async fn run(state: &Arc<AppState>, job_id: &str, request: RunRequest) -> AppResult<()> {
    if let RunRequest::Start { local_source: Some(path) } = &request {
        source::import_local(state, job_id, path).await?;
    }
    Err(AppError::msg(
        "Pipeline pemrosesan Rust belum tersedia di build ini. Video sudah tersimpan di folder proyek.",
    ))
}

/// Mark the job (and any clip still waiting) as failed, keeping finished clips intact.
pub fn fail(state: &AppState, job_id: &str, err: &AppError) {
    let message = err.to_string();
    state.store.log(job_id, format!("❌ {message}"));
    let result = state.store.update(job_id, |job| {
        job.status = status::ERROR.into();
        job.stage = Some("Gagal".into());
        job.error = Some(message.clone());
        for clip in job.clips.iter_mut().filter(|c| clip_status::is_busy(&c.status)) {
            clip.status = clip_status::ERROR.into();
            clip.error = Some(message.clone());
            clip.stage = Some("Gagal".into());
        }
        Ok(())
    });
    if let Err(update_err) = result {
        // The job may have been deleted while it ran.
        log::warn!("could not mark {job_id} as failed: {update_err}");
    }
}

/// Jobs that were running when the app quit cannot continue on their own: mark them failed so the
/// user sees a Retry button instead of a progress bar that never moves.
pub fn recover_interrupted(state: &AppState) -> AppResult<usize> {
    let interrupted: Vec<String> = state
        .store
        .list()?
        .into_iter()
        .filter(|j| !status::is_finished(&j.status) || j.has_busy_clips())
        .map(|j| j.id)
        .collect();
    for job_id in &interrupted {
        fail(state, job_id, &AppError::msg("Proses terhenti karena aplikasi ditutup. Klik Coba Lagi untuk melanjutkan."));
    }
    Ok(interrupted.len())
}
