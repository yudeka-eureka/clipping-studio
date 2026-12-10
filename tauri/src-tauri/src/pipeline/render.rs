//! Stage 3: render clips (port of `pipeline.render`): optional face-following crop, word-level
//! subtitles, silence removal, title, logo and bumpers. Concurrency is capped by `render_slots`.

use std::path::Path;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::doctor;
use crate::error::{AppError, AppResult};
use crate::media::ffmpeg::{self, FaceCrop, RenderSpec};
use crate::media::{facetrack, languages, whisper};
use crate::models::{clip_status, status, Caption, Clip, Job, Meta};
use crate::pipeline::{analyze, silence, subtitles, translate};
use crate::state::AppState;
use crate::storage::branding::{self, Kind};
use crate::sys::tools::Tool;

/// Weighted progress of one clip made of several steps (face, subtitles, render).
struct ClipProgress {
    store: Arc<crate::storage::jobs::JobStore>,
    job_id: String,
    clip_id: String,
    steps: Vec<(&'static str, &'static str, f64, f64)>,
}

impl ClipProgress {
    fn new(state: &AppState, job_id: &str, clip_id: &str, steps: &[(&'static str, &'static str, f64)]) -> ClipProgress {
        let total: f64 = steps.iter().map(|s| s.2).sum();
        let mut acc = 0.0;
        let steps = steps
            .iter()
            .map(|(key, label, w)| {
                let step = (*key, *label, acc / total, w / total);
                acc += w;
                step
            })
            .collect();
        ClipProgress { store: state.store.clone(), job_id: job_id.into(), clip_id: clip_id.into(), steps }
    }

    fn set(&self, key: &str, p: f64) {
        if let Some((_, label, base, weight)) = self.steps.iter().find(|s| s.0 == key) {
            self.store.progress(&self.job_id, Some(&self.clip_id), base + p.clamp(0.0, 1.0) * weight, Some(label));
        }
    }

    /// A one-off label at the end of the subtitles step (translation).
    fn stage(&self, label: &str) {
        if let Some((_, _, base, weight)) = self.steps.iter().find(|s| s.0 == "subs") {
            self.store.progress(&self.job_id, Some(&self.clip_id), base + weight, Some(label));
        }
    }
}

/// Render the given clips (all queued ones when empty), at most `max_concurrent_renders` at once.
pub async fn render_many(state: &Arc<AppState>, job_id: &str, clip_ids: &[String], cancel: &CancellationToken) {
    let ids: Vec<String> = if clip_ids.is_empty() {
        state
            .store
            .get(job_id)
            .map(|j| j.clips.iter().filter(|c| clip_status::is_busy(&c.status)).map(|c| c.id.clone()).collect())
            .unwrap_or_default()
    } else {
        clip_ids.to_vec()
    };
    let tasks = ids.iter().map(|clip_id| render_queued(state, job_id, clip_id, cancel));
    futures_util::future::join_all(tasks).await;
}

async fn render_queued(state: &Arc<AppState>, job_id: &str, clip_id: &str, cancel: &CancellationToken) {
    let permit = tokio::select! {
        p = state.runtime.render_slots.clone().acquire_owned() => p.ok(),
        _ = cancel.cancelled() => None,
    };
    let Some(_permit) = permit else { return };
    if cancel.is_cancelled() {
        return;
    }
    let title = state.store.get(job_id).ok().and_then(|j| j.clip(clip_id).map(|c| c.title.clone())).unwrap_or_default();
    match render_clip(state, job_id, clip_id, cancel).await {
        Ok(()) => state.store.log(job_id, format!("✅ Klip siap: {title}")),
        // Cancel/delete already updated the job.
        Err(AppError::Cancelled) => {}
        Err(AppError::NotFound(_)) => {}
        Err(err) => {
            let message = err.to_string();
            state.store.log(job_id, format!("❌ Gagal render \"{title}\": {message}"));
            let _ = state.store.update_clip(job_id, clip_id, |clip| {
                clip.status = clip_status::ERROR.into();
                clip.error = Some(message.clone());
                clip.stage = None;
                Ok(())
            });
        }
    }
}

/// After renders: a job in the render phase with nothing busy becomes done (or failed when no
/// clip made it). Jobs still analyzing or waiting for MCP are left alone.
pub fn finalize(state: &AppState, job_id: &str) -> AppResult<()> {
    state.store.update(job_id, |job| {
        if job.status != status::RENDERING || job.has_busy_clips() {
            return Ok(());
        }
        let ready = job.clips.iter().filter(|c| c.status == clip_status::READY).count();
        let first_error = job.clips.iter().find(|c| c.status == clip_status::ERROR).and_then(|c| c.error.clone());
        if ready == 0 && first_error.is_some() {
            job.status = status::ERROR.into();
            job.stage = Some("Gagal".into());
            job.error = first_error;
        } else {
            job.status = status::DONE.into();
            job.stage = Some(format!("Selesai — {ready} klip siap"));
            job.progress = 1.0;
            job.error = None;
        }
        Ok(())
    })?;
    Ok(())
}

fn wants_face(state: &AppState, job: &Job, meta: &Meta, face_ok: bool) -> bool {
    job.options.layout == "face"
        && face_ok
        && state.tools.path(Tool::Facetrack).is_some()
        && ffmpeg::crop_size(meta.width, meta.height, &job.options.aspect).is_some_and(|s| s != (meta.width, meta.height))
}

async fn face_crop(
    state: &AppState,
    job: &Job,
    clip: &Clip,
    src: &Path,
    clips_dir: &Path,
    prog: &ClipProgress,
    cancel: &CancellationToken,
) -> AppResult<Option<FaceCrop>> {
    let meta = job.meta.clone().unwrap_or_default();
    let Some(crop) = ffmpeg::crop_size(meta.width, meta.height, &job.options.aspect) else { return Ok(None) };
    let (Some(sidecar), Ok(ffmpeg_bin)) = (state.tools.path(Tool::Facetrack), state.tools.require(Tool::Ffmpeg)) else {
        return Ok(None);
    };
    let req = facetrack::TrackRequest {
        sidecar: &sidecar,
        ffmpeg: &ffmpeg_bin,
        src,
        start: clip.start,
        end: clip.end,
        width: meta.width,
        height: meta.height,
        crop,
    };
    let track = match facetrack::track(&req, &|p| prog.set("face", p), cancel).await {
        Ok(t) => t,
        Err(AppError::Cancelled) => return Err(AppError::Cancelled),
        Err(err) => {
            state.store.log(&job.id, format!("⚠️ \"{}\": {err} Memakai crop tengah.", clip.title));
            return Ok(None);
        }
    };
    let st = &track.stats;
    state.store.log(
        &job.id,
        format!(
            "👤 \"{}\": wajah terlihat di {:.0}% frame, {} orang, {} perpindahan kamera.",
            clip.title,
            st.coverage * 100.0,
            st.people,
            st.cuts
        ),
    );
    let (body, (x0, y0)) =
        facetrack::sendcmd(&track.keys, clip.end - clip.start, meta.width, meta.height, crop.0, crop.1, 30);
    let cmd_file = format!("clip_{}.cmd", clip.id);
    std::fs::write(clips_dir.join(&cmd_file), body)?;
    Ok(Some(FaceCrop { cmd_file, cw: crop.0, ch: crop.1, x0, y0 }))
}

/// Word timestamps for the clip: cache / whole-video transcript first, else whisper on the clip.
/// `translate` asks whisper for English words instead of the spoken language.
/// `None` means "use the AI's estimated caption times".
#[allow(clippy::too_many_arguments)]
async fn clip_words(
    state: &AppState,
    job: &Job,
    clip: &Clip,
    src: &Path,
    prog: &ClipProgress,
    allow_transcribe: bool,
    translate: bool,
    cancel: &CancellationToken,
) -> AppResult<Option<whisper::Transcript>> {
    let settings = state.settings()?;
    let spoken = job.options.spoken_language(&settings.whisper_language);
    let job_dir = state.paths.job_dir(&job.id)?;
    let clips_dir = job_dir.join("clips");
    let (exact, lang) = if translate {
        (clips_dir.join(format!("clip_{}.words.en.json", clip.id)), format!("{spoken}>en"))
    } else {
        (clips_dir.join(format!("clip_{}.words.json", clip.id)), spoken)
    };
    let key = whisper::CacheKey::new(clip.start, clip.end, &settings.whisper_model, &lang);
    if let Some(found) = whisper::cached_words(&exact, &job_dir.join(analyze::SOURCE_WORDS), &key) {
        return Ok(Some(found));
    }
    if !allow_transcribe {
        return Ok(None);
    }
    let mut w = match analyze::whisper_for(state, &job.id, cancel).await {
        Ok(Some(w)) => w,
        Ok(None) => {
            state.store.log(&job.id, "Whisper belum terpasang: subtitle memakai waktu perkiraan dari AI.");
            return Ok(None);
        }
        Err(AppError::Cancelled) => return Err(AppError::Cancelled),
        Err(err) => {
            state.store.log(&job.id, format!("⚠️ Whisper tidak bisa dipakai ({err}). Subtitle memakai waktu perkiraan dari AI."));
            return Ok(None);
        }
    };
    w.translate = translate;
    let hint = clip.ai_captions.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
    match w.transcribe(src, (clip.start, clip.end), &hint, &clips_dir, &|p| prog.set("subs", p), cancel).await {
        Ok(transcript) => {
            whisper::write_cache(&exact, &key, &transcript)?;
            Ok(Some(transcript))
        }
        Err(AppError::Cancelled) => Err(AppError::Cancelled),
        Err(err) => {
            state.store.log(&job.id, format!("⚠️ Transkripsi lokal gagal ({err}). Memakai waktu perkiraan dari AI."));
            Ok(None)
        }
    }
}

async fn bumper(state: &AppState, kind: Kind, requested: Option<&str>, default_id: Option<&str>, cancel: &CancellationToken) -> AppResult<Option<ffmpeg::BumperSpec>> {
    let Some(asset) = branding::resolve(&state.db, &state.paths, kind, requested, default_id)? else { return Ok(None) };
    let mut spec = branding::bumper_spec(&asset);
    if spec.is_video {
        let info = ffmpeg::probe(&state.tools.require(Tool::Ffmpeg)?, state.tools.path(Tool::Ffprobe).as_deref(), &spec.path, cancel).await?;
        spec.duration = info.duration;
        spec.has_audio = info.has_audio;
    }
    Ok(Some(spec))
}

pub async fn render_clip(state: &Arc<AppState>, job_id: &str, clip_id: &str, cancel: &CancellationToken) -> AppResult<()> {
    let job = state.store.update_clip(job_id, clip_id, |clip| {
        clip.status = clip_status::RENDERING.into();
        clip.stage = Some("Merender…".into());
        clip.progress = 0.0;
        clip.error = None;
        Ok(())
    })?;
    let clip = job.clip(clip_id).cloned().ok_or_else(|| AppError::NotFound("Klip tidak ditemukan.".into()))?;
    let meta = job.meta.clone().filter(|m| m.duration > 0.0).ok_or_else(|| AppError::msg("Video sumber belum siap."))?;
    let src = super::prepare::find_existing_source(state, &job).ok_or_else(super::prepare::missing_source_error)?;
    let ffmpeg_bin = state.tools.require(Tool::Ffmpeg)?;
    let opts = job.options.clone();
    let job_dir = state.paths.job_dir(job_id)?;
    let clips_dir = job_dir.join("clips");
    std::fs::create_dir_all(&clips_dir)?;
    let base = format!("clip_{}", clip.id);
    let (srt_path, vtt_path, ass_path) =
        (clips_dir.join(format!("{base}.srt")), clips_dir.join(format!("{base}.vtt")), clips_dir.join(format!("{base}.ass")));
    for p in [&srt_path, &vtt_path, &ass_path] {
        let _ = std::fs::remove_file(p);
    }
    let duration = clip.end - clip.start;
    let caps = doctor::capabilities(state).await;

    let face = wants_face(state, &job, &meta, caps.face_tracking);
    let subs = opts.subtitles && meta.has_audio;
    let trim = opts.remove_silence && meta.has_audio;
    let mut steps = Vec::new();
    if face {
        steps.push(("face", "Mendeteksi wajah…", 0.3));
    }
    if subs {
        steps.push(("subs", "Menyelaraskan subtitle…", 0.35));
    }
    steps.push(("render", "Merender…", 0.5));
    let prog = ClipProgress::new(state, job_id, clip_id, &steps);

    let face_crop = if face { face_crop(state, &job, &clip, &src, &clips_dir, &prog, cancel).await? } else { None };
    let lang_cfg = state.settings()?;
    let spoken = opts.spoken_language(&lang_cfg.whisper_language);
    let target = if subs { opts.subtitle_language(&lang_cfg.subtitle_language) } else { String::new() };
    // English subtitles come from whisper itself, unless the speech is English already.
    let wants_whisper_en = target == "en" && spoken != "en";
    // Spoken words: transcribe the clip only for subtitles in the spoken language; silence removal
    // reuses a transcript if one exists.
    let words = if subs || trim {
        clip_words(state, &job, &clip, &src, &prog, subs && !wants_whisper_en, false, cancel).await?
    } else {
        None
    };
    let configured = (spoken != "auto").then(|| spoken.clone());
    let heard = words.as_ref().and_then(|t| t.language.clone()).or(configured.clone());
    let english = if wants_whisper_en && heard.as_deref() != Some("en") {
        clip_words(state, &job, &clip, &src, &prog, true, true, cancel).await?
    } else {
        None
    };
    let heard = heard.or_else(|| english.as_ref().and_then(|t| t.language.clone())).or(configured);
    let words = words.map(|t| t.words);

    // Pauses: gaps between words when there is a transcript, else audio energy.
    let mut segments = None;
    if trim {
        let audio = match &words {
            Some(w) if !w.is_empty() => None,
            _ => Some(ffmpeg::load_pcm(&ffmpeg_bin, &src, clip.start, clip.end, cancel).await?),
        };
        let raw = silence::keep_segments(
            duration,
            words.as_deref().filter(|w| !w.is_empty()),
            clip.start,
            audio.as_deref().map(|a| (a, ffmpeg::SAMPLE_RATE)),
        );
        segments = ffmpeg::snap_segments(raw.as_deref(), meta.fps);
    }
    let out_duration = segments.as_ref().map(|s| s.iter().map(|(a, b)| b - a).sum()).unwrap_or(duration);
    if let Some(s) = &segments {
        state.store.log(
            job_id,
            format!("✂️ \"{}\": {} jeda dibuang, {duration:.1} → {out_duration:.1} dtk.", clip.title, s.len().saturating_sub(1)),
        );
    }

    let mut captions: Vec<Caption> = Vec::new();
    if subs {
        match english.as_ref().map(|t| &t.words).or(words.as_ref()) {
            Some(w) => {
                captions = subtitles::build_captions(&silence::remap_words(w, segments.as_deref(), clip.start));
                let how = if english.is_some() { " (diterjemahkan Whisper ke English)" } else { "" };
                state.store.log(
                    job_id,
                    format!("💬 \"{}\": {} baris subtitle diselaraskan dengan suara{how}.", clip.title, captions.len()),
                );
            }
            None => captions = silence::remap_captions(&clip.ai_captions, segments.as_deref(), clip.start),
        }
        if !captions.is_empty() && translate::needs_agent(&target, heard.as_deref(), english.is_some()) {
            let name = languages::name(&target).unwrap_or(&target);
            prog.stage(&format!("Menerjemahkan subtitle ke {name}…"));
            match translate::translate_captions(state, &job, &clip, &captions, &target, cancel).await {
                Ok(done) => {
                    captions = done;
                    state.store.log(job_id, format!("🌐 \"{}\": subtitle diterjemahkan ke {name}.", clip.title));
                }
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(err) => state.store.log(
                    job_id,
                    format!("⚠️ \"{}\": subtitle tidak bisa diterjemahkan ke {name} ({err}). Memakai bahasa asli.", clip.title),
                ),
            }
        }
    }
    let has_srt = subs && subtitles::write_srt(&captions, &srt_path)?;
    let has_vtt = subs && subtitles::write_vtt(&captions, &vtt_path)?;

    let (width, height) = ffmpeg::output_size(meta.width, meta.height, &opts.aspect);
    let title = opts.show_title.then_some(clip.title.as_str());
    let has_ass = caps.subtitles_supported && subtitles::write_ass(&ass_path, width, height, out_duration, title, &captions)?;
    if !caps.subtitles_supported && (title.is_some() || !captions.is_empty()) {
        state.store.log(job_id, "⚠️ FFmpeg di komputer ini tidak punya filter subtitles (libass): judul dan subtitle tidak ditempel ke video.");
    }

    let settings = state.settings()?;
    let logo = branding::resolve(&state.db, &state.paths, Kind::Logo, opts.logo_id.as_deref(), settings.default_logo.as_deref())?
        .map(|a| branding::logo_spec(&a));
    let intro = bumper(state, Kind::Intro, opts.intro_id.as_deref(), settings.default_intro.as_deref(), cancel).await?;
    let outro = bumper(state, Kind::Outro, opts.outro_id.as_deref(), settings.default_outro.as_deref(), cancel).await?;
    let extras: Vec<&str> = [(logo.is_some(), "logo"), (intro.is_some(), "bumper pembuka"), (outro.is_some(), "penutup")]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();

    let spec = RenderSpec {
        src: src.clone(),
        out_name: format!("{base}.mp4"),
        start: clip.start,
        end: clip.end,
        aspect: opts.aspect.clone(),
        layout: opts.layout.clone(),
        has_audio: meta.has_audio,
        fps: meta.fps,
        ass_name: has_ass.then(|| format!("{base}.ass")),
        face: face_crop,
        segments,
        out_size: (width, height),
        logo,
        intro,
        outro,
    };
    let rendered = ffmpeg::render_clip(&ffmpeg_bin, &clips_dir, &spec, &|p| prog.set("render", p), cancel).await?;
    if !extras.is_empty() {
        state.store.log(job_id, format!("🎨 \"{}\": {} ditempel.", clip.title, extras.join(" + ")));
    }
    state.store.update_clip(job_id, clip_id, |c| {
        c.status = clip_status::READY.into();
        c.progress = 1.0;
        c.stage = None;
        c.error = None;
        c.file = Some(format!("clips/{base}.mp4"));
        c.srt = has_srt.then(|| format!("clips/{base}.srt"));
        c.vtt = has_vtt.then(|| format!("clips/{base}.vtt"));
        c.duration_out = Some((rendered * 100.0).round() / 100.0);
        c.version += 1;
        c.captions = captions.clone();
        Ok(())
    })?;
    Ok(())
}
