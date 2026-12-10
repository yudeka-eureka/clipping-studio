//! Projects (jobs) and clips: the Tauri counterpart of the web `/api/jobs/*` endpoints, with the
//! same validation and status rules (see `backend/app/main.py`).

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::commands::auth::require_auth;
use crate::error::{AppError, AppResult};
use crate::media::{languages, whisper};
use crate::models::{clip_status, is_known_aspect, status, Caption, Clip, Job, JobOptions, SourceType, LAYOUTS};
use crate::pipeline::{self, analyze, source, subtitles, RunRequest};
use crate::state::AppState;
use crate::storage::settings::AppSettings;

const MAX_URL_LEN: usize = 2048;

#[derive(Debug, Deserialize)]
pub struct CreateJobInput {
    /// Local video picked by path (file dialog / drag-drop): imported without an upload.
    pub source_path: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub options: Value,
}

#[derive(Debug, Deserialize)]
pub struct RerenderInput {
    pub aspect: String,
    pub layout: String,
    #[serde(default = "yes")]
    pub subtitles: bool,
    #[serde(default = "yes")]
    pub remove_silence: bool,
    #[serde(default = "yes")]
    pub show_title: bool,
    pub logo_id: Option<String>,
    pub intro_id: Option<String>,
    pub outro_id: Option<String>,
    pub channels: Option<Vec<String>>,
    /// Only these clips (all when missing or empty).
    pub target_clip_ids: Option<Vec<String>>,
    /// New trim points applied in the same step (so a trim + format change is one render).
    pub clip_ranges: Option<std::collections::HashMap<String, RangeInput>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RangeInput {
    pub start: f64,
    pub end: f64,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct ClipInput {
    pub start: f64,
    pub end: f64,
    pub title: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ClipPatch {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub title: Option<String>,
    pub hook: Option<String>,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub fn validate_url(raw: &str) -> AppResult<String> {
    let url = raw.trim();
    let invalid = || AppError::Invalid("Link tidak valid. Gunakan alamat http:// atau https://.".into());
    if url.is_empty() || url.len() > MAX_URL_LEN {
        return Err(invalid());
    }
    let parsed = reqwest::Url::parse(url).map_err(|_| invalid())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().unwrap_or("").is_empty() {
        return Err(invalid());
    }
    Ok(url.to_string())
}

/// Request options → stored options: web clamping plus desktop defaults (agent, model, retention).
pub fn job_options(raw: Value, settings: &AppSettings) -> AppResult<JobOptions> {
    let raw = if raw.is_null() { json!({}) } else { raw };
    let mut options: JobOptions = serde_json::from_value(raw)
        .map_err(|e| AppError::Invalid(format!("Opsi proyek tidak valid: {e}")))?;
    options = options.normalized();
    if options.agent.as_deref().map_or(true, |a| a.trim().is_empty()) {
        options.agent = settings.default_agent.clone();
    }
    if let Some(agent) = options.agent.as_deref() {
        if agent != "mcp" && crate::agents::AgentId::parse(agent).is_none() {
            return Err(AppError::Invalid(format!("Agen AI tidak dikenal: {agent}")));
        }
    }
    if options.model.as_deref().map_or(true, |m| m.trim().is_empty()) {
        options.model = options.agent.as_deref().and_then(|a| settings.model_for(a));
    }
    if options.analysis_mode.is_none() {
        options.analysis_mode = Some(settings.analysis_mode.clone());
    }
    // Record the languages on the project, so changing Settings later does not change how an
    // existing project is transcribed or subtitled.
    if options.language.is_none() {
        options.language = Some(settings.whisper_language.clone());
    }
    if options.subtitle_language.is_none() {
        options.subtitle_language = Some(settings.subtitle_language.clone());
    }
    options.retention_hours = (settings.job_retention_hours > 0).then_some(settings.job_retention_hours);
    Ok(options)
}

fn check_range(job: &Job, start: f64, end: f64) -> AppResult<()> {
    let duration = job
        .meta
        .as_ref()
        .map(|m| m.duration)
        .filter(|d| *d > 0.0)
        .ok_or_else(|| AppError::Invalid("Video sumber belum siap.".into()))?;
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end > duration + 0.5 || end - start < 1.0 {
        return Err(AppError::Invalid(
            "Rentang waktu tidak valid (minimal 1 detik, di dalam durasi video).".into(),
        ));
    }
    Ok(())
}

fn queue_clip(clip: &mut Clip) {
    clip.status = clip_status::QUEUED.into();
    clip.stage = Some("Menunggu antrean...".into());
    clip.progress = 0.0;
    clip.error = None;
}

#[tauri::command]
pub async fn list_jobs(state: State<'_, Arc<AppState>>) -> AppResult<Vec<Job>> {
    state.store.list()
}

#[tauri::command]
pub async fn get_job(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<Job> {
    state.store.get(&job_id)
}

#[tauri::command]
pub async fn create_job(state: State<'_, Arc<AppState>>, input: CreateJobInput) -> AppResult<Job> {
    require_auth(&state, "membuat proyek")?;
    let options = job_options(input.options, &state.settings()?)?;
    let local = input.source_path.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from);
    let url = input.url.as_deref().map(str::trim).filter(|u| !u.is_empty());

    let (job, local_source) = match (local, url) {
        (Some(path), _) => {
            let name = source::validate_local(&path)?;
            (state.store.create(&name, SourceType::Upload, None, options)?, Some(path))
        }
        (None, Some(url)) => {
            let url = validate_url(url)?;
            (state.store.create(&url, SourceType::Url, Some(url.clone()), options)?, None)
        }
        (None, None) => {
            return Err(AppError::Invalid("Pilih file video atau masukkan link yang valid.".into()))
        }
    };
    pipeline::spawn(state.inner().clone(), job.id.clone(), RunRequest::Start { local_source });
    Ok(job)
}

#[tauri::command]
pub async fn retry_job(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<Job> {
    require_auth(&state, "mengulang proyek")?;
    let job = state.store.get(&job_id)?;
    if !status::is_finished(&job.status) || job.has_busy_clips() {
        return Err(AppError::Conflict("Proyek masih berjalan atau sedang merender.".into()));
    }
    let dir = state.paths.job_dir(&job_id)?;
    let all_rendered = !job.clips.is_empty()
        && job.clips.iter().all(|c| {
            c.status == clip_status::READY && c.file.as_ref().is_some_and(|f| dir.join(f).is_file())
        });
    if job.status == status::DONE && all_rendered {
        return Err(AppError::Invalid(
            "Semua klip sudah selesai dirender. Gunakan Render Ulang untuk mengubah format.".into(),
        ));
    }
    let job = state.store.update(&job_id, |job| {
        job.status = status::QUEUED.into();
        job.error = None;
        job.progress = 0.0;
        job.stage = Some("Melanjutkan dari tahap terakhir…".into());
        Ok(())
    })?;
    pipeline::spawn(state.inner().clone(), job_id, RunRequest::Resume);
    Ok(job)
}

#[tauri::command]
pub async fn rerender_job(
    state: State<'_, Arc<AppState>>,
    job_id: String,
    body: RerenderInput,
) -> AppResult<Job> {
    require_auth(&state, "merender ulang klip")?;
    if !is_known_aspect(&body.aspect) || !LAYOUTS.contains(&body.layout.as_str()) {
        return Err(AppError::Invalid("Opsi tidak valid.".into()));
    }
    let targets: Vec<String> = body.target_clip_ids.clone().unwrap_or_default();
    let mut queued = Vec::new();
    let job = state.store.update(&job_id, |job| {
        if job.meta.is_none() {
            return Err(AppError::Invalid("Video sumber belum siap.".into()));
        }
        if job.has_busy_clips() {
            return Err(AppError::Conflict("Tunggu sampai semua klip selesai dirender.".into()));
        }
        for (clip_id, range) in body.clip_ranges.iter().flatten() {
            if !targets.is_empty() && !targets.contains(clip_id) {
                continue;
            }
            check_range(job, range.start, range.end)?;
            if let Some(clip) = job.clip_mut(clip_id) {
                clip.start = round2(range.start);
                clip.end = round2(range.end);
            }
        }
        let o = &mut job.options;
        o.aspect = body.aspect.clone();
        o.layout = body.layout.clone();
        o.subtitles = body.subtitles;
        o.remove_silence = body.remove_silence;
        o.show_title = body.show_title;
        o.logo_id = body.logo_id.clone();
        o.intro_id = body.intro_id.clone();
        o.outro_id = body.outro_id.clone();
        if let Some(channels) = &body.channels {
            o.channels = channels.iter().take(20).cloned().collect();
        }
        for clip in job.clips.iter_mut().filter(|c| targets.is_empty() || targets.contains(&c.id)) {
            queue_clip(clip);
            queued.push(clip.id.clone());
        }
        if queued.is_empty() {
            return Err(AppError::Invalid("Tidak ada klip untuk dirender.".into()));
        }
        // A job that is still analyzing (or waiting for MCP) keeps its status; the render
        // finalizer only closes jobs in the render phase.
        if status::is_finished(&job.status) {
            job.status = status::RENDERING.into();
            job.error = None;
            job.stage = Some("Menunggu antrean...".into());
        }
        Ok(())
    })?;
    pipeline::spawn(state.inner().clone(), job_id, RunRequest::Render { clip_ids: queued });
    Ok(job)
}

#[tauri::command]
pub async fn cancel_job(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<Job> {
    state.runtime.cancel(&job_id);
    state.store.update(&job_id, |job| {
        if !status::is_finished(&job.status) || job.has_busy_clips() {
            job.status = status::ERROR.into();
            job.stage = Some("Dibatalkan".into());
            job.error = Some("Dibatalkan oleh pengguna.".into());
            for clip in job.clips.iter_mut().filter(|c| clip_status::is_busy(&c.status)) {
                clip.status = clip_status::ERROR.into();
                clip.error = Some("Dibatalkan oleh pengguna.".into());
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn delete_job(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<Value> {
    let running = state.store.get(&job_id).map(|j| !status::is_finished(&j.status) || j.has_busy_clips())?;
    state.runtime.cancel(&job_id);
    if running {
        // Let killed ffmpeg/yt-dlp processes release their files (Windows refuses to delete open files).
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    state.store.delete(&job_id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn set_job_pinned(state: State<'_, Arc<AppState>>, job_id: String, pinned: bool) -> AppResult<Job> {
    state.store.update(&job_id, |job| {
        job.is_pinned = pinned;
        Ok(())
    })
}

#[tauri::command]
pub async fn add_clip(state: State<'_, Arc<AppState>>, job_id: String, body: ClipInput) -> AppResult<Clip> {
    require_auth(&state, "merender klip")?;
    let mut created = None;
    state.store.update(&job_id, |job| {
        check_range(job, body.start, body.end)?;
        let title = body
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| format!("Klip manual {}", job.clips.len() + 1));
        let clip = Clip::new(round2(body.start), round2(body.end), title.trim());
        created = Some(clip.clone());
        job.clips.push(clip);
        job.status = status::RENDERING.into();
        Ok(())
    })?;
    let clip = created.ok_or_else(|| AppError::msg("Klip gagal dibuat."))?;
    pipeline::spawn(state.inner().clone(), job_id, RunRequest::Render { clip_ids: vec![clip.id.clone()] });
    Ok(clip)
}

/// Range or title changes re-render the clip (the title is burned in); a hook-only edit does not.
#[tauri::command]
pub async fn update_clip(
    state: State<'_, Arc<AppState>>,
    job_id: String,
    clip_id: String,
    body: ClipPatch,
) -> AppResult<Clip> {
    let rerender = body.start.is_some() || body.end.is_some() || body.title.is_some();
    if rerender {
        require_auth(&state, "merender klip")?;
    }
    let mut updated = None;
    state.store.update(&job_id, |job| {
        let (start, end) = {
            let clip = job.clip(&clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan".into()))?;
            if clip_status::is_busy(&clip.status) {
                return Err(AppError::Conflict("Klip sedang dirender.".into()));
            }
            (body.start.unwrap_or(clip.start), body.end.unwrap_or(clip.end))
        };
        if body.start.is_some() || body.end.is_some() {
            check_range(job, start, end)?;
        }
        let clip = job.clip_mut(&clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan".into()))?;
        clip.start = round2(start);
        clip.end = round2(end);
        if let Some(title) = body.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            clip.title = title.to_string();
        }
        if let Some(hook) = &body.hook {
            clip.hook = hook.trim().to_string();
        }
        if rerender {
            queue_clip(clip);
        }
        updated = Some(clip.clone());
        if rerender {
            job.status = status::RENDERING.into();
        }
        Ok(())
    })?;
    if rerender {
        pipeline::spawn(state.inner().clone(), job_id, RunRequest::Render { clip_ids: vec![clip_id] });
    }
    updated.ok_or_else(|| AppError::msg("Klip gagal diperbarui."))
}

#[tauri::command]
pub async fn delete_clip(state: State<'_, Arc<AppState>>, job_id: String, clip_id: String) -> AppResult<Value> {
    state.store.update(&job_id, |job| {
        let clip = job.clip(&clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan".into()))?;
        if clip_status::is_busy(&clip.status) {
            return Err(AppError::Conflict("Klip sedang dirender.".into()));
        }
        for rel in [&clip.file, &clip.srt, &clip.vtt].into_iter().flatten() {
            if let Ok(path) = state.paths.job_file(&job.id, rel) {
                let _ = std::fs::remove_file(path);
            }
        }
        job.clips.retain(|c| c.id != clip_id);
        Ok(())
    })?;
    Ok(json!({ "ok": true }))
}

/// Zip every ready clip (MP4 + SRT) into `dest` (chosen with the save dialog). Returns `dest`.
#[tauri::command]
pub async fn export_clips(state: State<'_, Arc<AppState>>, job_id: String, dest: String) -> AppResult<String> {
    let job = state.store.get(&job_id)?;
    let mut files = Vec::new();
    for clip in job.clips.iter().filter(|c| c.status == clip_status::READY) {
        for rel in [&clip.file, &clip.srt].into_iter().flatten() {
            let path = state.paths.job_file(&job_id, rel)?;
            if path.is_file() {
                files.push(path);
            }
        }
    }
    if files.is_empty() {
        return Err(AppError::Invalid("Belum ada klip yang siap diunduh".into()));
    }
    let dest_path = PathBuf::from(dest.trim());
    if dest_path.as_os_str().is_empty() {
        return Err(AppError::Invalid("Pilih lokasi file ZIP.".into()));
    }
    let out = dest_path.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let partial = out.with_extension("zip.part");
        let result = (|| -> AppResult<()> {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&partial)?);
            for path in &files {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("clip");
                // MP4 is already compressed; deflating it only burns CPU.
                let method = if name.ends_with(".mp4") {
                    zip::CompressionMethod::Stored
                } else {
                    zip::CompressionMethod::Deflated
                };
                let options = zip::write::SimpleFileOptions::default().compression_method(method).large_file(true);
                zip.start_file(name, options).map_err(|e| AppError::msg(format!("ZIP: {e}")))?;
                std::io::copy(&mut std::fs::File::open(path)?, &mut zip)?;
            }
            zip.finish().map_err(|e| AppError::msg(format!("ZIP: {e}")))?.flush()?;
            Ok(())
        })();
        match result {
            Ok(()) => Ok(std::fs::rename(&partial, &out)?),
            Err(err) => {
                let _ = std::fs::remove_file(&partial);
                Err(err)
            }
        }
    })
    .await
    .map_err(|e| AppError::msg(format!("Ekspor gagal: {e}")))??;
    Ok(dest_path.display().to_string())
}

/// The whole-video transcript whisper made for the AI, as readable lines.
#[derive(Debug, Serialize)]
pub struct TranscriptView {
    /// Spoken language: what whisper detected, else what the project asked for.
    pub language: Option<String>,
    /// English name of `language` ("Japanese"), for when the UI has no name for the code.
    pub language_name: Option<&'static str>,
    pub model: String,
    pub words: usize,
    pub lines: Vec<Caption>,
}

pub fn transcript_view(path: &std::path::Path) -> Option<TranscriptView> {
    let (key, transcript) = whisper::read_cache(path)?;
    let language = transcript.language.clone().or_else(|| (key.lang != "auto").then(|| key.lang.clone()));
    Some(TranscriptView {
        language_name: language.as_deref().and_then(languages::name),
        language,
        model: key.model,
        words: transcript.words.len(),
        lines: subtitles::transcript_lines(&transcript.words, &transcript.segments),
    })
}

/// `None` until whisper has finished, and for projects analysed without a transcript (no
/// speech, or an agent that watched the video while whisper was missing).
#[tauri::command]
pub async fn get_transcript(state: State<'_, Arc<AppState>>, job_id: String) -> AppResult<Option<TranscriptView>> {
    state.store.get(&job_id)?;
    let path = state.paths.job_dir(&job_id)?.join(analyze::SOURCE_WORDS);
    Ok(transcript_view(&path))
}

/// Open the project folder, or reveal one of its files (`relative`, e.g. a clip) in the file manager.
#[tauri::command]
pub async fn open_job_folder(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    job_id: String,
    relative: Option<String>,
) -> AppResult<()> {
    let opener = app.opener();
    match relative.filter(|r| !r.is_empty()) {
        Some(rel) => {
            let path = state.paths.job_file(&job_id, &rel)?;
            opener.reveal_item_in_dir(path).map_err(|e| AppError::msg(e.to_string()))
        }
        None => {
            let dir = state.paths.job_dir(&job_id)?;
            if !dir.is_dir() {
                return Err(AppError::NotFound("Folder proyek tidak ditemukan.".into()));
            }
            opener
                .open_path(dir.display().to_string(), None::<&str>)
                .map_err(|e| AppError::msg(e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_must_be_http() {
        assert_eq!(validate_url(" https://youtu.be/abc ").unwrap(), "https://youtu.be/abc");
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("not a url").is_err());
        assert!(validate_url("").is_err());
    }

    #[test]
    fn unknown_agents_are_rejected() {
        let settings = AppSettings::default();
        assert!(job_options(json!({ "agent": "chatgpt-web" }), &settings).is_err());
        assert_eq!(job_options(json!({ "agent": "mcp" }), &settings).unwrap().agent.as_deref(), Some("mcp"));
        assert_eq!(job_options(json!({ "agent": "agy" }), &settings).unwrap().agent.as_deref(), Some("agy"));
    }

    #[test]
    fn options_get_desktop_defaults_and_ignore_web_only_fields() {
        let settings = AppSettings {
            default_agent: Some("claude".into()),
            agent_models: [("claude".to_string(), "sonnet".to_string())].into_iter().collect(),
            job_retention_hours: 0,
            ..AppSettings::default()
        };
        let raw = json!({ "num_clips": 40, "aspect": "9:16", "virality_threshold": 80,
                          "custom_dimensions": { "width": 1080, "height": 1920 } });
        let o = job_options(raw, &settings).unwrap();
        assert_eq!(o.num_clips, 15);
        assert_eq!(o.agent.as_deref(), Some("claude"));
        assert_eq!(o.model.as_deref(), Some("sonnet"));
        assert_eq!(o.analysis_mode.as_deref(), Some("video"));
        assert_eq!(o.retention_hours, None, "0 = keep forever");

        let explicit = job_options(json!({ "agent": "agy", "model": "gemini-3-pro" }), &settings).unwrap();
        assert_eq!(explicit.agent.as_deref(), Some("agy"));
        assert_eq!(explicit.model.as_deref(), Some("gemini-3-pro"));
        assert!(job_options(Value::Null, &settings).is_ok());
        assert!(job_options(json!({ "num_clips": "many" }), &settings).is_err());
    }

    #[test]
    fn projects_record_their_languages() {
        let settings = AppSettings { whisper_language: "id".into(), subtitle_language: "en".into(), ..AppSettings::default() };
        // Not chosen: the Settings defaults are written into the project.
        let o = job_options(json!({}), &settings).unwrap();
        assert_eq!((o.language.as_deref(), o.subtitle_language.as_deref()), (Some("id"), Some("en")));
        // Chosen on the Studio page; "" = subtitles in the spoken language.
        let o = job_options(json!({ "language": "ja", "subtitle_language": "" }), &settings).unwrap();
        assert_eq!((o.language.as_deref(), o.subtitle_language.as_deref()), (Some("ja"), Some("")));
        assert_eq!((o.spoken_language("id"), o.subtitle_language("en")), ("ja".to_string(), String::new()));
        // Unknown codes fall back to Settings instead of failing; subtitles are never "auto".
        let o = job_options(json!({ "language": "klingon", "subtitle_language": "auto" }), &settings).unwrap();
        assert_eq!((o.language.as_deref(), o.subtitle_language.as_deref()), (Some("id"), Some("en")));
        // Projects stored before the option existed use whatever Settings says now.
        let old: JobOptions = serde_json::from_value(json!({ "num_clips": 3 })).unwrap();
        assert_eq!((old.spoken_language("auto"), old.subtitle_language("")), ("auto".to_string(), String::new()));
    }

    #[test]
    fn transcript_is_read_from_the_whisper_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(analyze::SOURCE_WORDS);
        assert!(transcript_view(&path).is_none(), "no transcript yet");
        let words = ["Halo", "semuanya."].iter().enumerate()
            .map(|(i, w)| crate::models::Word { start: i as f64 * 0.4, end: i as f64 * 0.4 + 0.3, word: w.to_string() })
            .collect::<Vec<_>>();
        let key = whisper::CacheKey::new(0.0, 60.0, "small", "auto");
        let t = whisper::Transcript { words: words.clone(), language: Some("id".into()), segments: vec![0] };
        whisper::write_cache(&path, &key, &t).unwrap();
        let view = transcript_view(&path).unwrap();
        assert_eq!((view.language.as_deref(), view.language_name), (Some("id"), Some("Indonesian")));
        assert_eq!((view.model.as_str(), view.words), ("small", 2));
        assert_eq!(view.lines.len(), 1);
        assert_eq!(view.lines[0].text, "Halo semuanya.");
        // A transcript made with a fixed language and no detection reports that language.
        let key = whisper::CacheKey::new(0.0, 60.0, "small", "ja");
        whisper::write_cache(&path, &key, &whisper::Transcript { words, ..Default::default() }).unwrap();
        assert_eq!(transcript_view(&path).unwrap().language.as_deref(), Some("ja"));
    }

    /// Real whisper on the first minute of `CLIPPING_WHISPER_AUDIO`, through the same cache file
    /// and view the project page reads.
    #[tokio::test]
    #[ignore = "runs whisper-cli; set CLIPPING_WHISPER_CLI, _MODEL, _AUDIO (and _LANGUAGE)"]
    async fn live_transcript() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let dir = tempfile::tempdir().unwrap();
        let w = whisper::Whisper {
            cli: env("CLIPPING_WHISPER_CLI").into(),
            ffmpeg: which::which("ffmpeg").unwrap(),
            model: env("CLIPPING_WHISPER_MODEL").into(),
            model_name: "small".into(),
            language: std::env::var("CLIPPING_WHISPER_LANGUAGE").unwrap_or_else(|_| "auto".into()),
            translate: false,
        };
        let audio = env("CLIPPING_WHISPER_AUDIO");
        let cancel = tokio_util::sync::CancellationToken::new();
        let transcript =
            w.transcribe(std::path::Path::new(&audio), (0.0, 60.0), "", dir.path(), &|_| {}, &cancel).await.unwrap();
        let path = dir.path().join(analyze::SOURCE_WORDS);
        whisper::write_cache(&path, &whisper::CacheKey::new(0.0, 60.0, "small", &w.language), &transcript).unwrap();
        let view = transcript_view(&path).unwrap();
        eprintln!("{} ({:?}), {} words", view.language.as_deref().unwrap_or("?"), view.language_name, view.words);
        for l in &view.lines {
            eprintln!("[{:6.2} → {:6.2}] {}", l.start, l.end, l.text);
        }
        assert!(view.words > 20 && !view.lines.is_empty());
        assert!(view.lines.windows(2).all(|p| p[0].start <= p[1].start), "lines in time order");
        assert!(view.lines.iter().all(|l| crate::media::languages::text_width(&l.text) <= 128));
    }

    #[test]
    fn clip_ranges_follow_web_rules() {
        let mut job: Job = serde_json::from_value(json!({
            "id": "x", "name": "n", "source_type": "upload", "source_url": null, "source": null,
            "thumbnail": null, "status": "done", "stage": null, "progress": 1.0, "error": null,
            "meta": null, "summary": null, "options": {}, "clips": [], "logs": [], "usage": [],
            "created_at": 0.0, "updated_at": 0.0, "retention_hours": null, "is_pinned": false,
            "ai_agent_id": null, "ai_model": null, "requeued_count": 0
        }))
        .unwrap();
        assert!(check_range(&job, 0.0, 5.0).unwrap_err().to_string().contains("belum siap"));
        job.meta = Some(crate::models::Meta { duration: 60.0, ..Default::default() });
        assert!(check_range(&job, 10.0, 20.0).is_ok());
        assert!(check_range(&job, 10.0, 10.5).is_err(), "shorter than 1s");
        assert!(check_range(&job, -1.0, 5.0).is_err());
        assert!(check_range(&job, 50.0, 60.4).is_ok(), "0.5s tolerance at the end");
        assert!(check_range(&job, 50.0, 61.0).is_err());
    }
}
