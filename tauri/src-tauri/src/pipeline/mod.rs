//! Job pipeline: import/download → transcribe → analyze → render.
//! Port of `backend/app/pipeline.py`; every stage reports through `JobStore` events.

pub mod silence;
pub mod source;
pub mod subtitles;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::agents::analysis::Analysis;
use crate::error::{AppError, AppResult};
use crate::models::{clip_status, status, Caption, Clip};
use crate::state::AppState;

/// How often the app checks for analyses submitted by GUI agents through the MCP server.
const MCP_POLL: Duration = Duration::from_secs(2);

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
/// user sees a Retry button instead of a progress bar that never moves. Jobs waiting for a GUI
/// agent over MCP are not running, so they keep waiting.
pub fn recover_interrupted(state: &AppState) -> AppResult<usize> {
    let interrupted: Vec<String> = state
        .store
        .list()?
        .into_iter()
        .filter(|j| j.status != status::AWAITING_MCP || j.has_busy_clips())
        .filter(|j| !status::is_finished(&j.status) || j.has_busy_clips())
        .map(|j| j.id)
        .collect();
    for job_id in &interrupted {
        fail(state, job_id, &AppError::msg("Proses terhenti karena aplikasi ditutup. Klik Coba Lagi untuk melanjutkan."));
    }
    Ok(interrupted.len())
}

/// Store an agent's analysis on the job: summary + one queued clip per suggestion (manual clips
/// already on the job stay). Returns the ids of the new clips, ready to render.
pub fn apply_analysis(state: &AppState, job_id: &str, analysis: &Analysis) -> AppResult<Vec<String>> {
    let mut new_ids = Vec::new();
    state.store.update(job_id, |job| {
        job.summary = Some(analysis.summary.clone()).filter(|s| !s.is_empty());
        for s in &analysis.clips {
            let mut clip = Clip::new(s.start, s.end, s.title.clone());
            clip.hook = s.hook.clone();
            clip.reason = s.reason.clone();
            clip.score = s.score;
            clip.hashtags = s.hashtags.clone();
            clip.ai_captions =
                s.captions.iter().map(|c| Caption { start: c.start, end: c.end, text: c.text.clone() }).collect();
            new_ids.push(clip.id.clone());
            job.clips.push(clip);
        }
        job.status = status::RENDERING.into();
        job.stage = Some("Menunggu antrean...".into());
        job.error = None;
        Ok(())
    })?;
    Ok(new_ids)
}

/// Pick up analyses that GUI agents submitted through `clipping-studio --mcp` (a separate process
/// sharing the SQLite database) and start rendering them.
pub fn watch_mcp_submissions(state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(MCP_POLL).await;
            if let Err(err) = take_mcp_submissions(&state) {
                log::warn!("MCP submissions: {err}");
            }
        }
    });
}

/// One polling pass; returns the jobs that started rendering.
pub fn take_mcp_submissions(state: &Arc<AppState>) -> AppResult<Vec<String>> {
    let ids = state.db.with(|c| crate::storage::jobs::jobs_with_ai_output(c, status::AWAITING_MCP))?;
    let mut started = Vec::new();
    for job_id in ids {
        let Some(raw) = state.db.with(|c| crate::storage::jobs::take_ai_output(c, &job_id))? else { continue };
        let job = state.store.get(&job_id)?;
        let duration = job.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
        // The MCP server validated it already; check again in case the row was edited by hand.
        match crate::agents::analysis::validate(&raw, duration, &job.options) {
            Ok(analysis) => {
                let clip_ids = apply_analysis(state, &job_id, &analysis)?;
                state.store.log(&job_id, format!("Merender {} klip dari analisis MCP.", clip_ids.len()));
                spawn(state.clone(), job_id.clone(), RunRequest::Render { clip_ids });
                started.push(job_id);
            }
            Err(problem) => {
                state.store.log(&job_id, format!("Analisis MCP ditolak: {problem}"));
            }
        }
    }
    Ok(started)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::analysis::ClipSuggestion;
    use crate::events::NoopEvents;
    use crate::models::{Meta, SourceType};

    fn state() -> Arc<AppState> {
        let dir = std::env::temp_dir().join(format!("cs-pipe-{}", uuid::Uuid::new_v4()));
        AppState::new(dir, Arc::new(NoopEvents)).unwrap()
    }

    #[test]
    fn analysis_becomes_queued_clips() {
        let state = state();
        let job = state.store.create("A", SourceType::Upload, None, Default::default()).unwrap();
        let analysis = Analysis {
            summary: "Ringkas".into(),
            clips: vec![ClipSuggestion {
                title: "Klip".into(),
                start: 1.0,
                end: 31.0,
                hook: "h".into(),
                reason: "r".into(),
                score: Some(90),
                hashtags: vec!["#a".into()],
                captions: vec![],
            }],
        };
        let ids = apply_analysis(&state, &job.id, &analysis).unwrap();
        let job = state.store.get(&job.id).unwrap();
        assert_eq!(job.status, status::RENDERING);
        assert_eq!(job.summary.as_deref(), Some("Ringkas"));
        assert_eq!(job.clips.len(), 1);
        assert_eq!(job.clips[0].id, ids[0]);
        assert_eq!(job.clips[0].status, clip_status::QUEUED);
        assert_eq!(job.clips[0].score, Some(90));
    }

    #[test]
    fn startup_recovery_keeps_jobs_waiting_for_mcp() {
        let state = state();
        let waiting = state.store.create("W", SourceType::Upload, None, Default::default()).unwrap();
        let running = state.store.create("R", SourceType::Upload, None, Default::default()).unwrap();
        state
            .store
            .update(&waiting.id, |j| {
                j.status = status::AWAITING_MCP.into();
                j.meta = Some(Meta { duration: 60.0, width: 1, height: 1, fps: 30.0, has_audio: true });
                Ok(())
            })
            .unwrap();
        state.store.update(&running.id, |j| {
            j.status = status::TRANSCRIBING.into();
            Ok(())
        })
        .unwrap();
        assert_eq!(recover_interrupted(&state).unwrap(), 1);
        assert_eq!(state.store.get(&waiting.id).unwrap().status, status::AWAITING_MCP);
        assert_eq!(state.store.get(&running.id).unwrap().status, status::ERROR);
    }

    #[test]
    fn rejected_mcp_payload_is_logged_and_consumed() {
        let state = state();
        let job = state.store.create("M", SourceType::Upload, None, Default::default()).unwrap();
        state
            .store
            .update(&job.id, |j| {
                j.status = status::AWAITING_MCP.into();
                j.meta = Some(Meta { duration: 60.0, width: 1, height: 1, fps: 30.0, has_audio: true });
                Ok(())
            })
            .unwrap();
        let bad = serde_json::json!({ "summary": "s", "clips": [{ "title": "x", "start": 90, "end": 99 }] });
        state.db.with(|c| crate::storage::jobs::set_ai_output(c, &job.id, Some(&bad))).unwrap();
        assert!(take_mcp_submissions(&state).unwrap().is_empty());
        let job = state.store.get(&job.id).unwrap();
        assert_eq!(job.status, status::AWAITING_MCP);
        assert!(job.logs.iter().any(|l| l.line.contains("ditolak")));
        assert!(state.db.with(|c| crate::storage::jobs::jobs_with_ai_output(c, status::AWAITING_MCP)).unwrap().is_empty());
    }
}
