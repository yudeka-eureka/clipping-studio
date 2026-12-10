//! Stage 2: let an installed AI agent pick the clips.
//!
//! transcript (whisper.cpp) + keyframes (+ a 360p proxy for agents that can watch video) are
//! staged in `ai_input/`, then either a CLI agent runs headlessly, or the job waits for a GUI
//! agent to submit its analysis over MCP.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::agents::runner::{self, RunRequest};
use crate::agents::scanner::{self, ScanReport};
use crate::agents::staging::{self, FrameSource, StageInput};
use crate::agents::{AgentId, AgentInfo, AgentStatus};
use crate::error::{AppError, AppResult};
use crate::events;
use crate::media::{ffmpeg, whisper};
use crate::models::{now_secs, short_id, status, Meta, UsageRecord, Word};
use crate::state::AppState;
use crate::sys::tools::Tool;

pub const MCP_AGENT: &str = "mcp";
pub const SOURCE_WORDS: &str = "source.words.json";

pub enum Outcome {
    /// New clips, ready to render.
    Clips(Vec<String>),
    /// Staged; a GUI agent will submit over MCP (see `watch_mcp_submissions`).
    AwaitingMcp,
}

pub enum Choice {
    Mcp,
    Cli(Box<AgentInfo>),
}

fn pick(report: &ScanReport, wanted: Option<AgentId>) -> Option<AgentInfo> {
    match wanted {
        Some(id) => report.agents.iter().find(|a| a.id == id && a.runnable()).cloned(),
        None => report
            .agents
            .iter()
            .find(|a| a.status == AgentStatus::Ready && a.verified && a.runnable())
            .or_else(|| report.agents.iter().find(|a| a.status == AgentStatus::Ready && a.runnable()))
            .cloned(),
    }
}

/// The agent a job asked for (or the best ready one). Rescans once before giving up, since the
/// user may have installed it after the last scan.
pub async fn resolve_agent(state: &AppState, wanted: Option<&str>) -> AppResult<Choice> {
    let wanted = wanted.map(str::trim).filter(|w| !w.is_empty());
    if wanted == Some(MCP_AGENT) {
        return Ok(Choice::Mcp);
    }
    let id = match wanted {
        Some(raw) => Some(AgentId::parse(raw).ok_or_else(|| AppError::Invalid(format!("Agen AI tidak dikenal: {raw}")))?),
        None => None,
    };
    if let Some(found) = state.cached_agents().as_ref().and_then(|r| pick(r, id)) {
        return Ok(Choice::Cli(Box::new(found)));
    }
    let report = scanner::scan(&state.paths.data_dir).await;
    state.set_agents(report.clone());
    if let Some(found) = pick(&report, id) {
        return Ok(Choice::Cli(Box::new(found)));
    }
    Err(match id {
        Some(id) => {
            let spec = id.spec();
            AppError::msg(format!(
                "{} tidak ditemukan sebagai CLI di komputer ini. {} Atau pilih agen lain di Pengaturan → Agen AI.",
                spec.label, spec.install_hint
            ))
        }
        None => AppError::msg(
            "Belum ada agen AI yang siap. Pasang atau pilih agen di Pengaturan → Agen AI, \
             atau pilih \"Aplikasi AI (via MCP)\" saat membuat proyek.",
        ),
    })
}

/// whisper-cli with the configured model (downloaded on first use). `None` when whisper-cli is
/// not installed.
pub async fn whisper_for(state: &AppState, job_id: &str, cancel: &CancellationToken) -> AppResult<Option<whisper::Whisper>> {
    let Some(cli) = state.tools.path(Tool::WhisperCli) else { return Ok(None) };
    let ffmpeg_bin = state.tools.require(Tool::Ffmpeg)?;
    let settings = state.settings()?;
    let language = state.store.get(job_id)?.options.spoken_language(&settings.whisper_language);
    let name = settings.whisper_model.clone();
    if !whisper::model_ready(&state.paths.models_dir, &name) {
        let size = whisper::model_info(&name).map(|m| m.size as f64 / 1e6).unwrap_or(0.0);
        state.store.log(job_id, format!("⬇️ Mengunduh model Whisper \"{name}\" ({size:.0} MB, sekali saja)…"));
    }
    let stage = format!("Mengunduh model Whisper ({name})…");
    let events = state.events.clone();
    let store = state.store.clone();
    let model_name = name.clone();
    let on_progress = move |done: u64, total: u64| {
        let fraction = if total > 0 { done as f64 / total as f64 } else { 0.0 };
        store.progress(job_id, None, fraction, Some(&stage));
        events.emit_json(
            events::MODEL_DOWNLOAD,
            serde_json::json!({ "model": model_name, "downloaded": done, "total": total }),
        );
    };
    let model = whisper::ensure_model(&state.http, &state.paths.models_dir, &name, &on_progress, cancel).await?;
    Ok(Some(whisper::Whisper {
        cli,
        ffmpeg: ffmpeg_bin,
        model,
        model_name: name,
        language,
        translate: false,
    }))
}

/// Whole-video transcript, cached in `source.words.json` (reused for subtitles later).
async fn transcribe_source(
    state: &AppState,
    job_id: &str,
    w: &whisper::Whisper,
    src: &Path,
    meta: &Meta,
    cancel: &CancellationToken,
) -> AppResult<Vec<Word>> {
    let job_dir = state.paths.job_dir(job_id)?;
    let cache = job_dir.join(SOURCE_WORDS);
    let key = whisper::CacheKey::new(0.0, meta.duration, &w.model_name, &w.language);
    if let Some((k, t)) = whisper::read_cache(&cache) {
        if k == key {
            return Ok(t.words);
        }
    }
    state.store.update(job_id, |job| {
        job.status = status::TRANSCRIBING.into();
        job.stage = Some("Membuat transkrip video…".into());
        job.progress = 0.0;
        Ok(())
    })?;
    state.store.log(
        job_id,
        format!("Membuat transkrip lokal (Whisper {}); untuk video panjang ini butuh waktu.", w.model_name),
    );
    let store = state.store.clone();
    let on_progress = move |p: f64| store.progress(job_id, None, p, Some("Membuat transkrip video…"));
    let transcript = w.transcribe(src, (0.0, meta.duration), "", &job_dir, &on_progress, cancel).await?;
    whisper::write_cache(&cache, &key, &transcript)?;
    let heard = transcript.language.as_deref().and_then(crate::media::languages::name).map(|n| format!(" ({n})")).unwrap_or_default();
    state.store.log(job_id, format!("Transkrip selesai: {} kata{heard}.", transcript.words.len()));
    Ok(transcript.words)
}

/// Remove large temporary analysis files (the staged prompt/transcript/frames stay for reference).
pub fn cleanup(state: &AppState, job_id: &str) {
    if let Ok(dir) = state.paths.job_dir(job_id) {
        let _ = std::fs::remove_file(dir.join(ffmpeg::PROXY_NAME));
        let _ = std::fs::remove_file(dir.join(staging::DIR).join(staging::PROXY_FILE));
        let _ = std::fs::remove_dir_all(dir.join("frames"));
        let _ = std::fs::remove_dir_all(dir.join(".whisper"));
    }
}

fn set_stage(state: &AppState, job_id: &str, status_value: &str, stage: &str, progress: f64) -> AppResult<()> {
    state.store.update(job_id, |job| {
        job.status = status_value.into();
        job.stage = Some(stage.into());
        job.progress = progress;
        Ok(())
    })?;
    Ok(())
}

pub async fn analyze(
    state: &Arc<AppState>,
    job_id: &str,
    src: &Path,
    meta: &Meta,
    cancel: &CancellationToken,
) -> AppResult<Outcome> {
    let job = state.store.get(job_id)?;
    let choice = resolve_agent(state, job.options.agent.as_deref()).await?;
    let label = match &choice {
        Choice::Mcp => "Aplikasi AI (MCP)".to_string(),
        Choice::Cli(a) => a.label.to_string(),
    };
    let video_mode = job.options.analysis_mode.as_deref() != Some("keyframes");
    let can_watch = matches!(&choice, Choice::Cli(a) if a.supports_video) && video_mode;
    let ffmpeg_bin = state.tools.require(Tool::Ffmpeg)?;
    let job_dir = state.paths.job_dir(job_id)?;

    // 1. Transcript.
    let mut words: Option<Vec<Word>> = None;
    if meta.has_audio {
        let w = match whisper_for(state, job_id, cancel).await {
            Ok(w) => w,
            Err(AppError::Cancelled) => return Err(AppError::Cancelled),
            Err(err) if can_watch => {
                state.store.log(job_id, format!("⚠️ Whisper tidak bisa dipakai ({err}). {label} akan menonton video saja."));
                None
            }
            Err(err) => return Err(err),
        };
        match w {
            Some(w) => words = Some(transcribe_source(state, job_id, &w, src, meta, cancel).await?),
            None if can_watch => {
                state.store.log(job_id, format!("Whisper belum terpasang: {label} akan menonton video tanpa transkrip."));
            }
            None => {
                return Err(AppError::msg(format!(
                    "Whisper belum terpasang, jadi video ini tidak bisa ditranskripsi dan {label} tidak bisa \
                     menonton video. Pasang whisper-cli lewat Pengaturan → System Doctor, pakai agen yang bisa \
                     menonton video (agy, mode Video), atau buat klip manual."
                )))
            }
        }
        if words.as_ref().is_some_and(|w| w.is_empty()) {
            state.store.log(job_id, "⚠️ Tidak ada ucapan yang terdeteksi; AI memilih dari cuplikan gambar saja.");
        }
    } else {
        state.store.log(job_id, "Video tanpa suara: AI memilih dari cuplikan gambar saja.");
    }

    // 2. Keyframes, and a proxy for agents that watch video.
    set_stage(state, job_id, status::PREPARING, "Menyiapkan bahan untuk AI…", 0.0)?;
    let frames = ffmpeg::sample_frames(&ffmpeg_bin, src, meta.duration, &job_dir.join("frames"), cancel).await?;
    let mut proxy: Option<PathBuf> = None;
    if can_watch {
        let dst = job_dir.join(ffmpeg::PROXY_NAME);
        if !dst.is_file() {
            let store = state.store.clone();
            let on_progress = move |p: f64| store.progress(job_id, None, p, Some("Menyiapkan video untuk AI…"));
            ffmpeg::make_proxy(&ffmpeg_bin, src, &dst, meta.duration, &on_progress, cancel).await?;
            let size = dst.metadata().map(|m| m.len() as f64 / 1e6).unwrap_or(0.0);
            state.store.log(job_id, format!("Proxy siap ({size:.1} MB)."));
        }
        proxy = Some(dst);
    }

    // 3. Stage ai_input/.
    let job = state.store.get(job_id)?;
    let input = StageInput {
        words: words.as_deref(),
        frames: frames.iter().map(|(path, t)| FrameSource { path: path.clone(), t: *t }).collect(),
        proxy,
    };
    let staged = staging::stage(&job_dir, &job, &input)?;
    state.store.log(
        job_id,
        format!(
            "Bahan untuk {label} siap: {} kata transkrip, {} cuplikan gambar{}.",
            words.as_ref().map(Vec::len).unwrap_or(0),
            staged.frames.len(),
            if staged.has_video { ", video 360p" } else { "" }
        ),
    );

    let agent = match choice {
        Choice::Mcp => {
            set_stage(state, job_id, status::AWAITING_MCP, "Menunggu aplikasi AI lewat MCP…", 0.0)?;
            state.store.update(job_id, |job| {
                job.ai_agent_id = Some(MCP_AGENT.into());
                job.ai_model = None;
                Ok(())
            })?;
            state.store.log(
                job_id,
                "Bahan siap. Buka aplikasi AI yang terhubung (Claude Desktop, Codex, atau Antigravity), \
                 lalu minta: \"Analisis proyek Clipping Studio yang menunggu.\"",
            );
            return Ok(Outcome::AwaitingMcp);
        }
        Choice::Cli(agent) => agent,
    };

    // 4. Headless CLI run.
    let model = job.options.model.clone().filter(|m| !m.trim().is_empty());
    let model_label = model.clone().unwrap_or_else(|| "model bawaan".into());
    let stage = format!("{label} ({model_label}) sedang memilih momen…");
    set_stage(state, job_id, status::ANALYZING, &stage, 0.15)?;
    state.store.update(job_id, |job| {
        job.ai_agent_id = Some(agent.id.as_str().into());
        job.ai_model = model.clone();
        Ok(())
    })?;
    let settings = state.settings()?;
    let timeout = Duration::from_secs(u64::from(settings.ai_timeout_minutes.max(1)) * 60);
    let store = state.store.clone();
    let log = move |line: &str| store.log(job_id, line);

    let heartbeat_stop = CancellationToken::new();
    let heartbeat = {
        let store = state.store.clone();
        let stop = heartbeat_stop.clone();
        let job_id = job_id.to_string();
        let stage = stage.clone();
        let est = (meta.duration * 0.25).clamp(20.0, 180.0);
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            loop {
                tokio::select! {
                    _ = stop.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                }
                let elapsed = started.elapsed().as_secs_f64();
                let pct = 0.15 + (0.95 - 0.15) * (1.0 - (-elapsed / est).exp());
                store.progress(&job_id, None, pct.min(0.95), Some(&stage));
            }
        })
    };
    let result = runner::analyze(RunRequest {
        agent: &agent,
        model: model.as_deref(),
        ctx: &staged,
        opts: &job.options,
        timeout,
        cancel,
        log: &log,
    })
    .await;
    heartbeat_stop.cancel();
    let _ = heartbeat.await;
    let result = result?;

    let usage = &result.usage;
    let record = UsageRecord {
        id: short_id(),
        job_id: Some(job_id.to_string()),
        agent_id: agent.id.as_str().into(),
        model: model.clone(),
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        estimated_cost_usd: usage.cost_usd,
        billing: "cli_session".into(),
        created_at: now_secs(),
    };
    if let Err(err) = state.store.record_usage(&record) {
        log::warn!("usage for {job_id}: {err}");
    }
    let tokens = match (usage.input_tokens, usage.output_tokens) {
        (Some(i), Some(o)) => format!("{i} token input + {o} output"),
        _ => "jumlah token tidak dilaporkan".into(),
    };
    let cost = usage.cost_usd.map(|c| format!(", estimasi CLI ≈ ${c:.4}")).unwrap_or_default();
    state.store.log(job_id, format!("🤖 {label} ({model_label}): {tokens}{cost}. Memakai kuota akun CLI Anda."));

    if result.analysis.clips.is_empty() {
        return Err(AppError::msg("AI tidak menemukan momen yang cocok. Coba ubah instruksi atau durasi klip."));
    }
    state.store.log(job_id, format!("AI memilih {} klip.", result.analysis.clips.len()));
    let ids = super::apply_analysis(state, job_id, &result.analysis)?;
    cleanup(state, job_id);
    Ok(Outcome::Clips(ids))
}
