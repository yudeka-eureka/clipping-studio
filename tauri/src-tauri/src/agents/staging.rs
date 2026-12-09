//! `jobs/<id>/ai_input/`: the only folder an agent sees. Rebuilt from scratch for every run so a
//! previous attempt (or a misbehaving agent) cannot leave anything behind.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;

use crate::agents::analysis::{self, PromptContext};
use crate::error::AppResult;
use crate::models::{Job, Word};

pub const DIR: &str = "ai_input";
pub const PROMPT_FILE: &str = "prompt.md";
pub const SCHEMA_FILE: &str = "schema.json";
pub const STRICT_SCHEMA_FILE: &str = "schema.strict.json";
pub const TRANSCRIPT_FILE: &str = "transcript.txt";
pub const PROXY_FILE: &str = "proxy.mp4";
/// Largest transcript handed to an agent (~30k tokens).
pub const MAX_TRANSCRIPT_CHARS: usize = 120_000;

/// A keyframe (or contact sheet) already extracted by the media pipeline.
#[derive(Debug, Clone)]
pub struct FrameSource {
    pub path: PathBuf,
    /// Seconds from the start of the video (first tile for a contact sheet).
    pub t: f64,
}

#[derive(Debug, Clone, Default)]
pub struct StageInput<'a> {
    pub words: Option<&'a [Word]>,
    pub frames: Vec<FrameSource>,
    /// The 360p analysis proxy; staged only when the agent can watch video.
    pub proxy: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StagedFrame {
    pub file: String,
    pub t: f64,
}

/// What ended up in `ai_input/`, for building the command line and the MCP context.
#[derive(Debug, Clone, Serialize)]
pub struct StagedContext {
    pub dir: PathBuf,
    pub prompt: String,
    pub has_transcript: bool,
    pub frames: Vec<StagedFrame>,
    pub has_video: bool,
    pub duration: f64,
}

impl StagedContext {
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// Hard-link when possible (same disk, no extra space), else copy.
fn link_or_copy(src: &Path, dst: &Path) -> AppResult<()> {
    if fs::hard_link(src, dst).is_err() {
        fs::copy(src, dst)?;
    }
    Ok(())
}

/// At most `max` items spread evenly over the list (keeps the whole video covered when an agent
/// only takes a few images).
pub fn spread<T: Clone>(items: &[T], max: usize) -> Vec<T> {
    if items.len() <= max {
        return items.to_vec();
    }
    (0..max).map(|i| items[i * items.len() / max].clone()).collect()
}

pub fn stage(job_dir: &Path, job: &Job, input: &StageInput) -> AppResult<StagedContext> {
    let dir = job_dir.join(DIR);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(dir.join("frames"))?;

    let meta = job.meta.clone().unwrap_or_default();
    let transcript = input
        .words
        .filter(|w| !w.is_empty())
        .map(|w| analysis::transcript_text(w, MAX_TRANSCRIPT_CHARS));
    if let Some(text) = &transcript {
        fs::write(dir.join(TRANSCRIPT_FILE), text)?;
    }

    let mut frames = Vec::new();
    for (i, frame) in input.frames.iter().enumerate() {
        let ext = frame.path.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
        let name = format!("frames/f_{:03}.{ext}", i + 1);
        link_or_copy(&frame.path, &dir.join(&name))?;
        frames.push(StagedFrame { file: name, t: (frame.t * 10.0).round() / 10.0 });
    }
    fs::write(dir.join("frames/index.json"), serde_json::to_vec_pretty(&frames)?)?;

    let has_video = match &input.proxy {
        Some(proxy) if proxy.is_file() => {
            link_or_copy(proxy, &dir.join(PROXY_FILE))?;
            true
        }
        _ => false,
    };

    let o = &job.options;
    let metadata = json!({
        "duration_seconds": meta.duration,
        "width": meta.width,
        "height": meta.height,
        "fps": meta.fps,
        "has_audio": meta.has_audio,
        "num_clips": o.num_clips,
        "min_len_seconds": o.min_len,
        "max_len_seconds": o.max_len,
        "aspect": o.aspect,
        "subtitles": o.subtitles,
        "instructions": o.instructions,
        "files": {
            "transcript": transcript.is_some().then_some(TRANSCRIPT_FILE),
            "frames": frames.len(),
            "video": has_video.then_some(PROXY_FILE),
        }
    });
    fs::write(dir.join("metadata.json"), serde_json::to_vec_pretty(&metadata)?)?;
    fs::write(dir.join(SCHEMA_FILE), serde_json::to_vec_pretty(&analysis::schema(false))?)?;
    fs::write(dir.join(STRICT_SCHEMA_FILE), serde_json::to_vec_pretty(&analysis::schema(true))?)?;

    let prompt = analysis::build_prompt(
        o,
        &PromptContext {
            duration: meta.duration,
            has_transcript: transcript.is_some(),
            frame_count: frames.len(),
            has_video,
            has_audio: meta.has_audio,
        },
    );
    fs::write(dir.join(PROMPT_FILE), &prompt)?;

    Ok(StagedContext { dir, prompt, has_transcript: transcript.is_some(), frames, has_video, duration: meta.duration })
}

/// Rebuild the context description from an existing `ai_input/` (used by the MCP server).
pub fn load(job_dir: &Path, duration: f64) -> AppResult<StagedContext> {
    let dir = job_dir.join(DIR);
    let prompt = fs::read_to_string(dir.join(PROMPT_FILE))?;
    let frames: Vec<StagedFrame> = fs::read(dir.join("frames/index.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Vec<serde_json::Value>>(&raw).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| {
            let file = v.get("file")?.as_str()?.to_string();
            // Only files that really sit in `ai_input/frames/`.
            let safe = file.starts_with("frames/") && !file.contains("..") && dir.join(&file).is_file();
            safe.then(|| StagedFrame { t: v.get("t").and_then(|t| t.as_f64()).unwrap_or(0.0), file })
        })
        .collect();
    Ok(StagedContext {
        has_transcript: dir.join(TRANSCRIPT_FILE).is_file(),
        has_video: dir.join(PROXY_FILE).is_file(),
        prompt,
        frames,
        duration,
        dir,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::{JobOptions, Meta, SourceType};

    pub(crate) fn sample_job() -> Job {
        Job {
            id: "20261209-101010-abc123".into(),
            name: "Tes".into(),
            source_type: SourceType::Upload,
            source_url: None,
            source: Some("source.mp4".into()),
            thumbnail: None,
            status: "analyzing".into(),
            stage: None,
            progress: 0.0,
            error: None,
            meta: Some(Meta { duration: 30.0, width: 1280, height: 720, fps: 30.0, has_audio: true }),
            summary: None,
            options: JobOptions { num_clips: 2, instructions: "lucu".into(), ..JobOptions::default() },
            clips: vec![],
            logs: vec![],
            usage: vec![],
            created_at: 0.0,
            updated_at: 0.0,
            retention_hours: None,
            is_pinned: false,
            ai_agent_id: None,
            ai_model: None,
            requeued_count: 0,
        }
    }

    #[test]
    fn stages_files_and_reloads_them() {
        let guard = tempfile::tempdir().unwrap();
        let tmp = guard.path().to_path_buf();
        let job_dir = tmp.join("job");
        fs::create_dir_all(&job_dir).unwrap();
        let frame = tmp.join("x.jpg");
        fs::write(&frame, b"\xFF\xD8jpeg").unwrap();
        // Leftover from an earlier attempt must disappear.
        fs::create_dir_all(job_dir.join(DIR)).unwrap();
        fs::write(job_dir.join(DIR).join("stale.txt"), b"old").unwrap();

        let words = vec![Word { start: 0.0, end: 0.5, word: "Halo.".into() }];
        let ctx = stage(
            &job_dir,
            &sample_job(),
            &StageInput {
                words: Some(&words),
                frames: vec![FrameSource { path: frame.clone(), t: 12.34 }],
                proxy: Some(tmp.join("missing.mp4")),
            },
        )
        .unwrap();
        assert!(ctx.has_transcript && !ctx.has_video);
        assert_eq!(ctx.frames[0].file, "frames/f_001.jpg");
        assert_eq!(ctx.frames[0].t, 12.3);
        assert!(!job_dir.join(DIR).join("stale.txt").exists());
        assert_eq!(fs::read_to_string(ctx.file(TRANSCRIPT_FILE)).unwrap(), "[0.0] Halo.");
        let meta: serde_json::Value = serde_json::from_slice(&fs::read(ctx.file("metadata.json")).unwrap()).unwrap();
        assert_eq!(meta["num_clips"], 2);
        assert_eq!(meta["instructions"], "lucu");
        assert!(ctx.prompt.contains("transcript.txt"));

        let again = load(&job_dir, 30.0).unwrap();
        assert_eq!(again.frames.len(), 1);
        assert!(again.has_transcript);
        assert_eq!(again.prompt, ctx.prompt);
        fs::remove_dir_all(&tmp).ok();
    }
}
