//! Stage 1: get the source video into the job folder (import or download), read its metadata
//! and make the gallery cover (port of `pipeline.prepare_source` / `ensure_thumbnail`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::media::{ffmpeg, ytdlp};
use crate::models::{status, Job, Meta, SourceType};
use crate::pipeline::source;
use crate::state::AppState;
use crate::sys::tools::Tool;

/// Where a retried or recovered job can pick up again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeStage {
    /// Source and clip suggestions exist: only render what is not finished.
    Render,
    /// Source and metadata exist: run the AI step again.
    Analyze,
    /// The source file exists but was never probed.
    Probe,
    /// Download the link again.
    Download,
    /// Nothing to continue from (uploaded file gone).
    Missing,
}

/// The job's source file on disk, if any (by recorded name, then any finished `source.*`).
pub fn find_existing_source(state: &AppState, job: &Job) -> Option<PathBuf> {
    let dir = state.paths.job_dir(&job.id).ok()?;
    if let Some(name) = &job.source {
        let p = dir.join(name);
        if p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Some(p);
        }
    }
    source::existing_source(state, &job.id).or_else(|| ytdlp::find_source(&dir))
}

pub fn infer_resume_stage(state: &AppState, job: &Job) -> ResumeStage {
    let src = find_existing_source(state, job);
    let has_meta = job.meta.as_ref().is_some_and(|m| m.duration > 0.0);
    match (src, has_meta) {
        (Some(_), true) if !job.clips.is_empty() => ResumeStage::Render,
        (Some(_), true) => ResumeStage::Analyze,
        (Some(_), false) => ResumeStage::Probe,
        (None, _) if job.source_type == SourceType::Url && job.source_url.is_some() => ResumeStage::Download,
        (None, _) => ResumeStage::Missing,
    }
}

pub fn missing_source_error() -> AppError {
    AppError::msg("File video sumber tidak lagi tersedia di disk. Pilih ulang video Anda.")
}

/// Import/download (when needed), probe, and make the cover. Returns the source and its metadata.
pub async fn prepare(
    state: &Arc<AppState>,
    job_id: &str,
    local_source: Option<&Path>,
    cancel: &CancellationToken,
) -> AppResult<(PathBuf, Meta)> {
    let job = state.store.get(job_id)?;
    let src = match (local_source, find_existing_source(state, &job)) {
        (Some(path), _) => source::import_local(state, job_id, path).await?,
        (None, Some(existing)) => existing,
        (None, None) => match job.source_url.as_deref() {
            Some(url) if job.source_type == SourceType::Url => download(state, job_id, url, cancel).await?,
            _ => return Err(missing_source_error()),
        },
    };
    let ffmpeg_bin = state.tools.require(Tool::Ffmpeg)?;

    let job = state.store.get(job_id)?;
    let meta = match job.meta.clone().filter(|m| m.duration > 0.0 && local_source.is_none()) {
        Some(meta) => meta,
        None => {
            state.store.update(job_id, |job| {
                job.status = status::PREPARING.into();
                job.stage = Some("Memeriksa video…".into());
                Ok(())
            })?;
            let meta = ffmpeg::probe(&ffmpeg_bin, state.tools.path(Tool::Ffprobe).as_deref(), &src, cancel).await?;
            if meta.width == 0 || meta.height == 0 {
                return Err(AppError::msg("File ini tidak punya trek video, jadi tidak bisa dijadikan klip."));
            }
            let file_name = src.file_name().map(|n| n.to_string_lossy().into_owned());
            state.store.update(job_id, |job| {
                job.meta = Some(meta.clone());
                job.source = file_name.clone();
                Ok(())
            })?;
            state.store.log(
                job_id,
                format!(
                    "Video: {}x{}, {:.0} detik{}",
                    meta.width,
                    meta.height,
                    meta.duration,
                    if meta.has_audio { "" } else { " (tanpa audio)" }
                ),
            );
            meta
        }
    };
    ensure_thumbnail(state, job_id, &ffmpeg_bin, &src, &meta, cancel).await;
    Ok((src, meta))
}

/// Gallery cover, once per project. Failure never stops the pipeline.
pub async fn ensure_thumbnail(
    state: &AppState,
    job_id: &str,
    ffmpeg_bin: &Path,
    src: &Path,
    meta: &Meta,
    cancel: &CancellationToken,
) {
    let Ok(dst) = state.paths.job_file(job_id, ffmpeg::THUMBNAIL_NAME) else { return };
    let has = state.store.get(job_id).map(|j| j.thumbnail.is_some()).unwrap_or(false);
    if has && dst.is_file() {
        return;
    }
    if dst.is_file() || ffmpeg::make_thumbnail(ffmpeg_bin, src, &dst, meta.duration, cancel).await {
        let _ = state.store.update(job_id, |job| {
            job.thumbnail = Some(ffmpeg::THUMBNAIL_NAME.into());
            Ok(())
        });
    }
}

async fn download(state: &Arc<AppState>, job_id: &str, url: &str, cancel: &CancellationToken) -> AppResult<PathBuf> {
    let ytdlp_bin = state.tools.path(Tool::YtDlp).ok_or_else(|| {
        AppError::msg("yt-dlp belum terpasang, jadi video dari link tidak bisa diunduh. Pasang lewat Pengaturan → System Doctor, atau pilih file video dari komputer.")
    })?;
    state.store.update(job_id, |job| {
        job.status = status::DOWNLOADING.into();
        job.stage = Some("Mengunduh video…".into());
        job.progress = 0.0;
        Ok(())
    })?;
    state.store.log(job_id, format!("Mengunduh dari {url}"));
    let settings = state.settings()?;
    let cookies = ytdlp::Cookies {
        file: settings.ytdlp_cookies_file.as_deref().map(PathBuf::from).filter(|p| p.is_file()),
        from_browser: settings.ytdlp_cookies_from_browser.clone().filter(|b| !b.trim().is_empty()),
    };
    let dir = state.paths.job_dir(job_id)?;
    let last = Mutex::new(Instant::now() - Duration::from_secs(5));
    let store = state.store.clone();
    let on_progress = move |fraction: f64, speed: Option<&str>| {
        let mut last = last.lock().unwrap_or_else(|p| p.into_inner());
        // The stage text carries the speed, so throttle here (the store only throttles same-text updates).
        if last.elapsed() < Duration::from_millis(700) && fraction < 1.0 {
            return;
        }
        *last = Instant::now();
        let stage = match speed {
            Some(s) => format!("Mengunduh video… {s}"),
            None => "Mengunduh video…".to_string(),
        };
        store.progress(job_id, None, fraction, Some(&stage));
    };
    let ffmpeg_bin = state.tools.path(Tool::Ffmpeg);
    let got = ytdlp::download(&ytdlp_bin, ffmpeg_bin.as_deref(), url, &dir, &cookies, &on_progress, cancel).await?;
    let file_name = got.path.file_name().map(|n| n.to_string_lossy().into_owned());
    state.store.update(job_id, |job| {
        job.source = file_name.clone();
        if let Some(title) = got.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            job.name = title.chars().take(200).collect();
        }
        Ok(())
    })?;
    let size = got.path.metadata().map(|m| m.len() as f64 / 1e6).unwrap_or(0.0);
    state.store.log(job_id, format!("Unduhan selesai ({size:.1} MB)."));
    Ok(got.path)
}
