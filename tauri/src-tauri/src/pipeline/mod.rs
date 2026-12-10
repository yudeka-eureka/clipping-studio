//! Job pipeline: import/download → transcribe → analyze → render.
//! Port of `backend/app/pipeline.py`; every stage reports through `JobStore` events.

pub mod analyze;
pub mod prepare;
pub mod render;
pub mod silence;
pub mod source;
pub mod subtitles;
pub mod translate;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::agents::analysis::Analysis;
use crate::error::{AppError, AppResult};
use crate::models::{clip_status, status, Caption, Clip};
use crate::state::AppState;
use tokio_util::sync::CancellationToken;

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
            result = run(&state, &job_id, request, &token) => result,
            _ = token.cancelled() => Err(AppError::Cancelled),
        };
        match result {
            Ok(()) => {}
            // Cancel/delete already updated (or removed) the job.
            Err(AppError::Cancelled) => {}
            Err(err) => fail(&state, &job_id, &err),
        }
    });
}

async fn run(state: &Arc<AppState>, job_id: &str, request: RunRequest, cancel: &CancellationToken) -> AppResult<()> {
    match request {
        RunRequest::Render { clip_ids } => {
            render::render_many(state, job_id, &clip_ids, cancel).await;
            render::finalize(state, job_id)
        }
        RunRequest::Start { local_source } => {
            let _slot = job_slot(state, job_id, cancel).await?;
            process(state, job_id, local_source.as_deref(), cancel).await
        }
        RunRequest::Resume => {
            let _slot = job_slot(state, job_id, cancel).await?;
            resume(state, job_id, cancel).await
        }
    }
}

/// Wait for a free pipeline slot (`max_concurrent_jobs`), showing the job as queued meanwhile.
async fn job_slot(
    state: &AppState,
    job_id: &str,
    cancel: &CancellationToken,
) -> AppResult<tokio::sync::OwnedSemaphorePermit> {
    if let Ok(permit) = state.runtime.job_slots.clone().try_acquire_owned() {
        return Ok(permit);
    }
    state.store.update(job_id, |job| {
        job.status = status::QUEUED.into();
        job.stage = Some("Menunggu giliran antrean…".into());
        Ok(())
    })?;
    state.store.log(job_id, "Masuk antrean.");
    tokio::select! {
        permit = state.runtime.job_slots.clone().acquire_owned() => {
            permit.map_err(|_| AppError::msg("Antrean pemrosesan ditutup."))
        }
        _ = cancel.cancelled() => Err(AppError::Cancelled),
    }
}

/// Source → AI analysis → render.
async fn process(
    state: &Arc<AppState>,
    job_id: &str,
    local_source: Option<&std::path::Path>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let (src, meta) = prepare::prepare(state, job_id, local_source, cancel).await?;
    match analyze::analyze(state, job_id, &src, &meta, cancel).await? {
        analyze::Outcome::Clips(clip_ids) => {
            render::render_many(state, job_id, &clip_ids, cancel).await;
            render::finalize(state, job_id)
        }
        analyze::Outcome::AwaitingMcp => Ok(()),
    }
}

/// Retry / recovery: continue from the furthest stage that finished (port of `resume_or_retry`).
async fn resume(state: &Arc<AppState>, job_id: &str, cancel: &CancellationToken) -> AppResult<()> {
    let job = state.store.get(job_id)?;
    match prepare::infer_resume_stage(state, &job) {
        prepare::ResumeStage::Render => {
            let dir = state.paths.job_dir(job_id)?;
            let pending: Vec<String> = job
                .clips
                .iter()
                .filter(|c| c.status != clip_status::READY || !c.file.as_ref().is_some_and(|f| dir.join(f).is_file()))
                .map(|c| c.id.clone())
                .collect();
            state.store.log(job_id, format!("🔄 Melanjutkan render {} klip yang belum selesai.", pending.len()));
            state.store.update(job_id, |job| {
                job.status = status::RENDERING.into();
                job.error = None;
                job.stage = Some("Melanjutkan render klip…".into());
                for clip in job.clips.iter_mut().filter(|c| pending.contains(&c.id)) {
                    clip.status = clip_status::QUEUED.into();
                    clip.stage = Some("Menunggu antrean...".into());
                    clip.error = None;
                    clip.progress = 0.0;
                }
                Ok(())
            })?;
            render::render_many(state, job_id, &pending, cancel).await;
            analyze::cleanup(state, job_id);
            render::finalize(state, job_id)
        }
        prepare::ResumeStage::Analyze => {
            state.store.log(job_id, "🔄 Melanjutkan dari tahap analisis AI (video sumber sudah tersedia).");
            process(state, job_id, None, cancel).await
        }
        prepare::ResumeStage::Probe => {
            state.store.log(job_id, "🔄 Melanjutkan dari tahap pemeriksaan video.");
            process(state, job_id, None, cancel).await
        }
        prepare::ResumeStage::Download => {
            state.store.log(job_id, "🔄 Mengulang pengunduhan video.");
            process(state, job_id, None, cancel).await
        }
        prepare::ResumeStage::Missing => Err(prepare::missing_source_error()),
    }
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

/// Jobs that were running when the app quit continue automatically from their last finished
/// stage (port of the web `recover_interrupted_jobs`). Returns the ids to resume; jobs whose
/// uploaded source is gone are marked failed instead. Jobs waiting for a GUI agent over MCP are
/// not running, so they keep waiting.
pub fn recover_interrupted(state: &AppState) -> AppResult<Vec<String>> {
    let interrupted: Vec<_> = state
        .store
        .list()?
        .into_iter()
        .filter(|j| j.status != status::AWAITING_MCP || j.has_busy_clips())
        .filter(|j| !status::is_finished(&j.status) || j.has_busy_clips())
        .collect();
    let mut resume = Vec::new();
    for job in interrupted {
        if prepare::infer_resume_stage(state, &job) == prepare::ResumeStage::Missing {
            fail(state, &job.id, &AppError::msg("File sumber hilang saat aplikasi ditutup. Pilih ulang video Anda."));
            continue;
        }
        state.store.update(&job.id, |job| {
            if job.status != status::DONE {
                job.status = status::QUEUED.into();
                job.error = None;
                job.stage = Some("Melanjutkan otomatis setelah aplikasi dibuka…".into());
            }
            for clip in job.clips.iter_mut().filter(|c| clip_status::is_busy(&c.status)) {
                clip.status = clip_status::QUEUED.into();
                clip.stage = Some("Menunggu antrean...".into());
                clip.progress = 0.0;
            }
            Ok(())
        })?;
        state.store.log(&job.id, "🔄 Aplikasi dibuka lagi: proses dilanjutkan dari tahap terakhir.");
        resume.push(job.id);
    }
    Ok(resume)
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
                analyze::cleanup(state, &job_id);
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
    use crate::models::{Meta, SourceType};

    fn state() -> crate::state::testing::TestState {
        crate::state::testing::test_state()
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
        // The running upload has no source on disk, so it cannot continue: it is marked failed.
        assert!(recover_interrupted(&state).unwrap().is_empty());
        assert_eq!(state.store.get(&waiting.id).unwrap().status, status::AWAITING_MCP);
        assert_eq!(state.store.get(&running.id).unwrap().status, status::ERROR);
    }

    #[test]
    fn startup_recovery_resumes_jobs_with_a_source() {
        let state = state();
        let job = state.store.create("R", SourceType::Upload, None, Default::default()).unwrap();
        std::fs::write(state.paths.job_file(&job.id, "source.mp4").unwrap(), b"video").unwrap();
        state
            .store
            .update(&job.id, |j| {
                j.status = status::RENDERING.into();
                j.source = Some("source.mp4".into());
                j.meta = Some(Meta { duration: 60.0, width: 1, height: 1, fps: 30.0, has_audio: true });
                let mut clip = Clip::new(1.0, 20.0, "c");
                clip.status = clip_status::RENDERING.into();
                j.clips.push(clip);
                Ok(())
            })
            .unwrap();
        assert_eq!(recover_interrupted(&state).unwrap(), vec![job.id.clone()]);
        let job = state.store.get(&job.id).unwrap();
        assert_eq!(job.status, status::QUEUED);
        assert_eq!(job.clips[0].status, clip_status::QUEUED);
        assert_eq!(prepare::infer_resume_stage(&state, &job), prepare::ResumeStage::Render);
    }

    /// The whole pipeline with real tools and a real agent, in a temporary data folder:
    /// CLIPPING_LIVE_PIPELINE_VIDEO=talk.webm CLIPPING_LIVE_PIPELINE_AGENT=claude CLIPPING_LIVE_PIPELINE_MODEL=haiku
    /// CLIPPING_LIVE_WHISPER_MODEL_FILE=ggml-small.bin CLIPPING_STUDIO_WHISPER_CLI=... CLIPPING_STUDIO_FACETRACK=...
    /// [CLIPPING_LIVE_PIPELINE_OUT=dir] cargo test live_pipeline -- --ignored --nocapture
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_pipeline() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
        let state = state();
        let video = std::path::PathBuf::from(env("CLIPPING_LIVE_PIPELINE_VIDEO"));
        let model_dst = crate::media::whisper::model_path(&state.paths.models_dir, "small");
        std::fs::hard_link(env("CLIPPING_LIVE_WHISPER_MODEL_FILE"), &model_dst)
            .or_else(|_| std::fs::copy(env("CLIPPING_LIVE_WHISPER_MODEL_FILE"), &model_dst).map(|_| ()))
            .unwrap();
        let opts = crate::models::JobOptions {
            agent: Some(env("CLIPPING_LIVE_PIPELINE_AGENT")),
            model: std::env::var("CLIPPING_LIVE_PIPELINE_MODEL").ok(),
            analysis_mode: Some("keyframes".into()),
            num_clips: 1,
            min_len: 15,
            max_len: 30,
            layout: "face".into(),
            logo_id: Some(String::new()),
            intro_id: Some(String::new()),
            outro_id: Some(String::new()),
            ..Default::default()
        }
        .normalized();
        let job = state.store.create("live", SourceType::Upload, None, opts).unwrap();
        let cancel = CancellationToken::new();
        let started = std::time::Instant::now();
        let result = process(&state, &job.id, Some(&video), &cancel).await;
        let job = state.store.get(&job.id).unwrap();
        for l in &job.logs {
            eprintln!("  {}", l.line);
        }
        eprintln!("took {:.0}s", started.elapsed().as_secs_f64());
        result.unwrap();
        assert_eq!(job.status, status::DONE, "{:?}", job.error);
        let clip = &job.clips[0];
        assert_eq!(clip.status, clip_status::READY, "{:?}", clip.error);
        eprintln!("clip {:.1}-{:.1} \"{}\" → {:?}s, {} caption lines", clip.start, clip.end, clip.title, clip.duration_out, clip.captions.len());
        assert!(!clip.captions.is_empty());
        if let Ok(out) = std::env::var("CLIPPING_LIVE_PIPELINE_OUT") {
            let src = state.paths.job_file(&job.id, clip.file.as_deref().unwrap()).unwrap();
            std::fs::create_dir_all(&out).unwrap();
            std::fs::copy(&src, std::path::Path::new(&out).join("live_clip.mp4")).unwrap();
        }
    }

    // ---------- end to end with the real ffmpeg (skipped when it is not installed) ----------

    fn ffmpeg_or_skip(state: &AppState) -> Option<std::path::PathBuf> {
        let found = state.tools.path(crate::sys::tools::Tool::Ffmpeg);
        if found.is_none() {
            eprintln!("ffmpeg not installed: skipping");
        }
        found
    }

    /// 12 s 1280x720 test video; the tone (if any) pauses at 3-5 s and 8-10 s.
    fn make_video(ffmpeg: &std::path::Path, dst: &std::path::Path, audio: bool) {
        let mut cmd = std::process::Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=12"]);
        if audio {
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                "aevalsrc='0.5*sin(2*PI*440*t)*(lt(t,3)+gte(t,5)*lt(t,8)+gte(t,10))':s=48000:d=12",
                "-c:a",
                "aac",
            ]);
        }
        cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-shortest"]).arg(dst);
        assert!(cmd.status().unwrap().success(), "could not make the test video");
    }

    fn suggestion(start: f64, end: f64) -> ClipSuggestion {
        ClipSuggestion {
            title: "Momen uji".into(),
            start,
            end,
            hook: "h".into(),
            reason: "r".into(),
            score: Some(80),
            hashtags: vec![],
            captions: vec![crate::agents::analysis::CaptionLine { start: start + 0.5, end: start + 2.0, text: "halo semua".into() }],
        }
    }

    #[tokio::test]
    async fn imports_probes_and_renders_a_clip() {
        let state = state();
        let Some(ffmpeg) = ffmpeg_or_skip(&state) else { return };
        let tmp = tempfile::tempdir().unwrap();
        let video = tmp.path().join("Uji Klip.mp4");
        make_video(&ffmpeg, &video, true);
        let opts = crate::models::JobOptions {
            layout: "crop".into(),
            subtitles: false,
            remove_silence: true,
            show_title: true,
            logo_id: Some(String::new()),
            intro_id: Some(String::new()),
            outro_id: Some(String::new()),
            ..Default::default()
        };
        let job = state.store.create("Uji Klip.mp4", SourceType::Upload, None, opts).unwrap();
        let cancel = CancellationToken::new();
        let (src, meta) = prepare::prepare(&state, &job.id, Some(&video), &cancel).await.unwrap();
        assert!(src.ends_with("source.mp4"));
        assert_eq!((meta.width, meta.height, meta.has_audio), (1280, 720, true));
        assert!((meta.duration - 12.0).abs() < 0.2, "duration {}", meta.duration);
        let job = state.store.get(&job.id).unwrap();
        assert_eq!(job.thumbnail.as_deref(), Some("thumbnail.png"));
        assert!(state.paths.job_file(&job.id, "thumbnail.png").unwrap().is_file());

        let analysis = Analysis { summary: "s".into(), clips: vec![suggestion(1.0, 11.0)] };
        let ids = apply_analysis(&state, &job.id, &analysis).unwrap();
        render::render_many(&state, &job.id, &ids, &cancel).await;
        render::finalize(&state, &job.id).unwrap();

        let job = state.store.get(&job.id).unwrap();
        let clip = &job.clips[0];
        assert_eq!(clip.status, clip_status::READY, "clip error: {:?}", clip.error);
        assert_eq!(job.status, status::DONE);
        let out = state.paths.job_file(&job.id, clip.file.as_deref().unwrap()).unwrap();
        let rendered = crate::media::ffmpeg::probe(&ffmpeg, None, &out, &cancel).await.unwrap();
        assert_eq!((rendered.width, rendered.height), (1080, 1920));
        // Two ~2 s pauses inside 1-11 s are cut (with a little padding kept).
        let d = clip.duration_out.unwrap();
        assert!(d > 5.0 && d < 8.0, "duration_out {d}");
        assert!((rendered.duration - d).abs() < 0.3, "file {} vs {d}", rendered.duration);
        assert_eq!(clip.version, 1);
        assert!(job.logs.iter().any(|l| l.line.contains("jeda dibuang")));
    }

    #[tokio::test]
    async fn mcp_job_waits_then_renders_the_submission() {
        let state = state();
        let Some(ffmpeg) = ffmpeg_or_skip(&state) else { return };
        let tmp = tempfile::tempdir().unwrap();
        let video = tmp.path().join("silent.mp4");
        make_video(&ffmpeg, &video, false);
        let opts = crate::models::JobOptions {
            agent: Some("mcp".into()),
            layout: "blur".into(),
            aspect: "1:1".into(),
            show_title: false,
            ..Default::default()
        };
        let job = state.store.create("silent.mp4", SourceType::Upload, None, opts).unwrap();
        let cancel = CancellationToken::new();
        process(&state, &job.id, Some(&video), &cancel).await.unwrap();

        let waiting = state.store.get(&job.id).unwrap();
        assert_eq!(waiting.status, status::AWAITING_MCP);
        assert_eq!(waiting.ai_agent_id.as_deref(), Some("mcp"));
        let ai_input = state.paths.job_dir(&job.id).unwrap().join("ai_input");
        assert!(ai_input.join("prompt.md").is_file());
        assert!(ai_input.join("frames").join("f_001.jpg").is_file());

        let submission = serde_json::json!({ "summary": "ringkas", "clips": [
            { "title": "Bagian awal", "start": 0.5, "end": 6.5, "score": 70 } ] });
        state.db.with(|c| crate::storage::jobs::set_ai_output(c, &job.id, Some(&submission))).unwrap();
        assert_eq!(take_mcp_submissions(&state).unwrap(), vec![job.id.clone()]);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let done = loop {
            let j = state.store.get(&job.id).unwrap();
            if status::is_finished(&j.status) && !j.has_busy_clips() {
                break j;
            }
            assert!(std::time::Instant::now() < deadline, "render did not finish: {:?}", j.stage);
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        };
        assert_eq!(done.status, status::DONE, "error: {:?}", done.error);
        assert_eq!(done.clips[0].status, clip_status::READY);
        assert!(!state.paths.job_dir(&job.id).unwrap().join("frames").exists(), "temporary frames removed");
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
