//! ffmpeg / ffprobe runners and the clip render filtergraph (port of `backend/app/media.py`).
//!
//! Every run goes through `sys::process::command`, so it gets the augmented PATH, no console
//! window on Windows, and is killed (with its children) on cancel.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::models::{aspect_size, Meta};
use crate::pipeline::silence::Segment;
use crate::sys::process::{self, kill_tree, run_output, tail};

/// Progress callback, 0..1.
pub type Progress<'a> = &'a (dyn Fn(f64) + Send + Sync);

pub const THUMBNAIL_NAME: &str = "thumbnail.png";
pub const PROXY_NAME: &str = "proxy.mp4";
/// Keyframes handed to agents that cannot watch video (same as the web `MAX_FRAMES`).
pub const MAX_FRAMES: usize = 20;
pub const FRAME_WIDTH: u32 = 512;
pub const SAMPLE_RATE: u32 = 16_000;

const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

// ---------- probe ----------

fn parse_rate(raw: &str) -> Option<f64> {
    let (n, d) = raw.split_once('/').unwrap_or((raw, "1"));
    let (n, d): (f64, f64) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
    (d > 0.0 && n > 0.0).then(|| n / d).filter(|r| r.is_finite() && *r > 0.5 && *r < 1000.0)
}

/// Rotation the player applies (phone videos store portrait as rotated landscape).
fn rotation(stream: &Value) -> i64 {
    let from_side = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|d| d["rotation"].as_f64().or_else(|| d["rotation"].as_str()?.parse().ok()));
    let from_tag = stream["tags"]["rotate"].as_str().and_then(|r| r.parse::<f64>().ok());
    from_side.or(from_tag).map(|r| r.round() as i64).unwrap_or(0)
}

/// `ffprobe -print_format json -show_format -show_streams` → `Meta`.
pub fn parse_ffprobe(json: &Value) -> Option<Meta> {
    let streams = json["streams"].as_array()?;
    let duration = json["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
        .or_else(|| streams.iter().find_map(|s| s["duration"].as_str()?.parse().ok()))
        .filter(|d: &f64| d.is_finite() && *d > 0.0)?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1));
    let (mut width, mut height, mut fps) = (0, 0, 30.0);
    if let Some(v) = video {
        width = v["width"].as_u64().unwrap_or(0) as u32;
        height = v["height"].as_u64().unwrap_or(0) as u32;
        if rotation(v).rem_euclid(180) == 90 {
            std::mem::swap(&mut width, &mut height);
        }
        fps = ["avg_frame_rate", "r_frame_rate"]
            .iter()
            .find_map(|k| v[*k].as_str().and_then(parse_rate))
            .unwrap_or(30.0);
    }
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");
    Some(Meta { duration, width, height, fps: (fps * 1000.0).round() / 1000.0, has_audio })
}

/// Fallback when ffprobe is missing: parse `ffmpeg -i` (stderr), like the web backend does.
pub fn parse_ffmpeg_info(text: &str) -> Option<Meta> {
    let dur = regex::Regex::new(r"Duration: (\d+):(\d+):(\d+(?:\.\d+)?)").ok()?.captures(text)?;
    let duration = dur[1].parse::<f64>().ok()? * 3600.0 + dur[2].parse::<f64>().ok()? * 60.0 + dur[3].parse::<f64>().ok()?;
    let video = regex::Regex::new(r"Stream #\S+.*Video:.*?(\d{2,5})x(\d{2,5})").ok()?.captures(text);
    let (width, height) = video.map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0))).unwrap_or((0, 0));
    let fps = regex::Regex::new(r"Stream #\S+.*Video:.*?(\d+(?:\.\d+)?) fps")
        .ok()?
        .captures(text)
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(30.0);
    let has_audio = regex::Regex::new(r"Stream #\S+.*Audio:").ok()?.is_match(text);
    Some(Meta { duration, width, height, fps, has_audio })
}

pub async fn probe(ffmpeg: &Path, ffprobe: Option<&Path>, src: &Path, cancel: &CancellationToken) -> AppResult<Meta> {
    if let Some(ffprobe) = ffprobe {
        let mut cmd = process::command(ffprobe);
        cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(src);
        let out = run_output(&mut cmd, PROBE_TIMEOUT, Some(cancel)).await?;
        if let Some(meta) = serde_json::from_slice(&out.stdout).ok().as_ref().and_then(parse_ffprobe) {
            return Ok(meta);
        }
    }
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-i"]).arg(src);
    let out = run_output(&mut cmd, PROBE_TIMEOUT, Some(cancel)).await?;
    parse_ffmpeg_info(&String::from_utf8_lossy(&out.stderr))
        .ok_or_else(|| AppError::msg("File bukan video yang valid atau tidak bisa dibaca ffmpeg."))
}

// ---------- running ffmpeg with progress ----------

/// Seconds of output written so far, from one `-progress pipe:1` line.
pub fn progress_seconds(line: &str) -> Option<f64> {
    let (key, value) = line.trim().split_once('=')?;
    match key {
        // `out_time_ms` is microseconds too (long-standing ffmpeg naming bug).
        "out_time_us" | "out_time_ms" => value.parse::<f64>().ok().map(|us| us / 1_000_000.0),
        "out_time" => {
            let mut parts = value.split(':');
            let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
            Some(h.parse::<f64>().ok()? * 3600.0 + m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?)
        }
        _ => None,
    }
    .filter(|t| t.is_finite() && *t >= 0.0)
}

/// Run ffmpeg to completion, reporting progress against `duration` (seconds of output).
pub async fn run(
    ffmpeg: &Path,
    args: &[String],
    cwd: Option<&Path>,
    duration: f64,
    on_progress: Option<Progress<'_>>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"]);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("FFmpeg tidak bisa dijalankan: {e}")))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(err) = stderr.as_mut() {
            let _ = err.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let work = async {
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let (Some(cb), Some(t)) = (on_progress, progress_seconds(&line)) {
                    if duration > 0.0 {
                        cb((t / duration).clamp(0.0, 0.999));
                    }
                }
            }
        }
        child.wait().await
    };
    let status = tokio::select! {
        status = work => status?,
        _ = cancel.cancelled() => {
            kill_tree(pid);
            return Err(AppError::Cancelled);
        }
    };
    let stderr = err_task.await.unwrap_or_default();
    if !status.success() {
        let detail = tail(&stderr, 4);
        return Err(AppError::msg(if detail.is_empty() {
            format!("FFmpeg gagal (kode {}).", status.code().unwrap_or(-1))
        } else {
            format!("FFmpeg gagal: {detail}")
        }));
    }
    if let Some(cb) = on_progress {
        cb(1.0);
    }
    Ok(())
}

fn s(v: impl ToString) -> String {
    v.to_string()
}

fn part_path(dst: &Path) -> PathBuf {
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dst.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    // Keep the real extension last so ffmpeg still picks the right muxer.
    dst.with_file_name(format!("{}.part.{ext}", name.trim_end_matches(&format!(".{ext}"))))
}

/// Write to `<name>.part.<ext>` and rename on success, so a cancelled run never leaves a file that
/// looks finished.
async fn run_to(
    ffmpeg: &Path,
    args_before_out: Vec<String>,
    dst: &Path,
    duration: f64,
    on_progress: Option<Progress<'_>>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let tmp = part_path(dst);
    let mut args = args_before_out;
    args.push(tmp.to_string_lossy().into_owned());
    let result = run(ffmpeg, &args, None, duration, on_progress, cancel).await;
    match result {
        Ok(()) => {
            std::fs::rename(&tmp, dst)?;
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
}

// ---------- helpers used by the pipeline ----------

/// Gallery cover (480x270 crop) from about 2 s in. Best effort.
pub async fn make_thumbnail(ffmpeg: &Path, src: &Path, dst: &Path, duration: f64, cancel: &CancellationToken) -> bool {
    let at = if duration > 4.0 { 2.0 } else { (duration / 2.0).max(0.0) };
    let args = vec![
        s("-ss"),
        format!("{at:.2}"),
        s("-i"),
        src.to_string_lossy().into_owned(),
        s("-frames:v"),
        s("1"),
        s("-vf"),
        s("scale=480:270:force_original_aspect_ratio=increase,crop=480:270"),
        s("-an"),
    ];
    run_to(ffmpeg, args, dst, 0.0, None, cancel).await.is_ok()
}

/// 360p / 5 fps / mono proxy for agents that can watch video.
pub async fn make_proxy(
    ffmpeg: &Path,
    src: &Path,
    dst: &Path,
    duration: f64,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let args = [
        "-i", &src.to_string_lossy(), "-vf", "scale=-2:360,fps=5", "-c:v", "libx264", "-preset", "veryfast",
        "-crf", "32", "-c:a", "aac", "-ac", "1", "-b:a", "64k", "-movflags", "+faststart",
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    run_to(ffmpeg, args, dst, duration, Some(on_progress), cancel).await
}

/// Seconds between keyframes so `count` frames cover the video (at least 5 s apart).
pub fn frame_interval(duration: f64, count: usize) -> f64 {
    (duration / count.max(1) as f64).max(5.0)
}

/// Up to `MAX_FRAMES` small JPEGs spread over the video, for agents that read images.
/// Returns `(path, seconds)` pairs, oldest first.
pub async fn sample_frames(
    ffmpeg: &Path,
    src: &Path,
    duration: f64,
    out_dir: &Path,
    cancel: &CancellationToken,
) -> AppResult<Vec<(PathBuf, f64)>> {
    if duration <= 0.0 {
        return Ok(Vec::new());
    }
    let _ = std::fs::remove_dir_all(out_dir);
    std::fs::create_dir_all(out_dir)?;
    let interval = frame_interval(duration, MAX_FRAMES);
    let args = vec![
        s("-i"),
        src.to_string_lossy().into_owned(),
        s("-vf"),
        format!("fps=1/{interval:.3},scale={FRAME_WIDTH}:-2"),
        s("-frames:v"),
        s(MAX_FRAMES),
        s("-q:v"),
        s("6"),
        out_dir.join("f_%03d.jpg").to_string_lossy().into_owned(),
    ];
    run(ffmpeg, &args, None, duration, None, cancel).await?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(out_dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
        .collect();
    files.sort();
    Ok(files.into_iter().take(MAX_FRAMES).enumerate().map(|(i, p)| (p, i as f64 * interval)).collect())
}

/// 16 kHz mono WAV of `[start, end)` for whisper.cpp.
pub async fn extract_wav(
    ffmpeg: &Path,
    src: &Path,
    start: f64,
    end: f64,
    dst: &Path,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let args = vec![
        s("-ss"),
        format!("{start:.3}"),
        s("-i"),
        src.to_string_lossy().into_owned(),
        s("-t"),
        format!("{:.3}", (end - start).max(0.05)),
        s("-vn"),
        s("-ac"),
        s("1"),
        s("-ar"),
        s(SAMPLE_RATE),
        s("-c:a"),
        s("pcm_s16le"),
    ];
    run_to(ffmpeg, args, dst, end - start, None, cancel).await
}

/// Mono float samples of `[start, end)` (for energy-based silence detection).
pub async fn load_pcm(
    ffmpeg: &Path,
    src: &Path,
    start: f64,
    end: f64,
    cancel: &CancellationToken,
) -> AppResult<Vec<f32>> {
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss", &format!("{start:.3}"), "-i"])
        .arg(src)
        .args(["-t", &format!("{:.3}", (end - start).max(0.05)), "-vn", "-ac", "1", "-ar"])
        .arg(SAMPLE_RATE.to_string())
        .args(["-f", "s16le", "pipe:1"]);
    let timeout = Duration::from_secs(120 + (end - start).max(0.0) as u64);
    let out = run_output(&mut cmd, timeout, Some(cancel)).await?;
    if !out.status.success() {
        return Err(AppError::msg(format!("FFmpeg gagal membaca audio: {}", tail(&String::from_utf8_lossy(&out.stderr), 3))));
    }
    Ok(out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect())
}

// ---------- render ----------

/// Largest crop with the target ratio that fits inside the source (even sizes).
pub fn crop_size(iw: u32, ih: u32, aspect: &str) -> Option<(u32, u32)> {
    let (w, h) = aspect_size(aspect)?;
    if iw == 0 || ih == 0 {
        return None;
    }
    let r = w as f64 / h as f64;
    let cw = (iw.min((ih as f64 * r) as u32)) / 2 * 2;
    let ch = (ih.min((iw as f64 / r) as u32)) / 2 * 2;
    Some((cw, ch))
}

pub fn output_size(iw: u32, ih: u32, aspect: &str) -> (u32, u32) {
    aspect_size(aspect).unwrap_or((iw / 2 * 2, ih / 2 * 2))
}

/// Snap cut points to the frame grid so audio and video are cut at the same instant.
pub fn snap_segments(segments: Option<&[Segment]>, fps: f64) -> Option<Vec<Segment>> {
    let segments = segments.filter(|s| !s.is_empty())?;
    let fps = if fps > 0.0 { fps } else { 30.0 };
    let snapped: Vec<Segment> = segments
        .iter()
        .map(|(s, e)| ((s * fps).round() / fps, (e * fps).round() / fps))
        .filter(|(s, e)| e > s)
        .collect();
    (!snapped.is_empty()).then_some(snapped)
}

/// Half-open `[s, e)` ranges so each segment holds exactly `e - s` worth of frames/samples.
fn between(segments: &[Segment], shift: f64) -> String {
    segments
        .iter()
        .map(|(s, e)| format!("gte(t,{:.4})*lt(t,{:.4})", s - shift, e - shift))
        .collect::<Vec<_>>()
        .join("+")
}

fn fmt_g(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Moving crop that follows the speaker (positions come from a `sendcmd` file).
#[derive(Debug, Clone, PartialEq)]
pub struct FaceCrop {
    /// File name inside the clips folder (ffmpeg runs there, so no escaping is needed).
    pub cmd_file: String,
    pub cw: u32,
    pub ch: u32,
    pub x0: u32,
    pub y0: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogoSpec {
    pub path: PathBuf,
    /// Width as % of the video width.
    pub size: f64,
    /// Edge distance as % of the video width.
    pub margin: f64,
    /// `top-left`, `top-right`, `bottom-left` or `bottom-right`.
    pub position: String,
    pub opacity: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BumperSpec {
    pub path: PathBuf,
    pub is_video: bool,
    pub duration: f64,
    pub keep_audio: bool,
    pub has_audio: bool,
}

#[derive(Debug, Clone)]
pub struct RenderSpec {
    pub src: PathBuf,
    /// Output file name inside the clips folder (the working directory of the ffmpeg run).
    pub out_name: String,
    pub start: f64,
    pub end: f64,
    pub aspect: String,
    pub layout: String,
    pub has_audio: bool,
    pub fps: f64,
    pub ass_name: Option<String>,
    pub face: Option<FaceCrop>,
    pub segments: Option<Vec<Segment>>,
    pub out_size: (u32, u32),
    pub logo: Option<LogoSpec>,
    pub intro: Option<BumperSpec>,
    pub outro: Option<BumperSpec>,
}

fn video_filter(spec: &RenderSpec, segments: Option<&[Segment]>) -> String {
    let fps = if spec.fps > 0.0 { spec.fps } else { 30.0 };
    // Constant frame rate so cutting pauses stays in sync.
    let src = format!("[0:v]fps={}", fmt_g(fps));
    let size = aspect_size(&spec.aspect);
    let chain = match (size, &spec.face) {
        (Some((w, h)), Some(face)) => format!(
            "{src},sendcmd=f={},crop=w={}:h={}:x={}:y={},scale={w}:{h},setsar=1[base]",
            face.cmd_file, face.cw, face.ch, face.x0, face.y0
        ),
        (None, _) => format!("{src},scale=trunc(iw/2)*2:trunc(ih/2)*2,setsar=1[base]"),
        (Some((w, h)), None) if spec.layout == "blur" => format!(
            "{src},split[a][b];\
             [a]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},boxblur=25:3[bg];\
             [b]scale={w}:{h}:force_original_aspect_ratio=decrease[fg];\
             [bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1[base]"
        ),
        (Some((w, h)), None) => {
            let r = w as f64 / h as f64;
            format!("{src},crop=w='min(iw,ih*{r:.6})':h='min(ih,iw/{r:.6})',scale={w}:{h},setsar=1[base]")
        }
    };
    // The face crop follows the original timeline, so pauses are cut after it. Compare at the
    // middle of a frame so pts rounding cannot shift the cut by one frame.
    let mut tail = match segments {
        Some(segs) => format!("select='{}',setpts=N/FRAME_RATE/TB", between(segs, 0.5 / fps)),
        None => "null".to_string(),
    };
    if let Some(ass) = &spec.ass_name {
        tail.push_str(&format!(",subtitles=filename={ass}"));
    }
    format!("{chain};[base]{tail}[vclip]")
}

fn logo_chain(logo: &LogoSpec, index: usize, width: u32, src_label: &str, out_label: &str) -> String {
    let w = ((width as f64 * logo.size / 100.0).round() as u32 / 2 * 2).max(2);
    let margin = (width as f64 * logo.margin / 100.0).round() as u32;
    let x = if logo.position.contains("left") { margin.to_string() } else { format!("W-w-{margin}") };
    let y = if logo.position.contains("top") { margin.to_string() } else { format!("H-h-{margin}") };
    format!(
        "[{index}:v]scale={w}:-1,format=rgba,colorchannelmixer=aa={:.3}[lg];[{src_label}][lg]overlay={x}:{y}:format=auto[{out_label}]",
        logo.opacity.clamp(0.0, 1.0)
    )
}

fn bumper_chains(index: usize, tag: &str, size: (u32, u32), fps: f64, audio_src: Option<&str>) -> Vec<String> {
    let (w, h) = size;
    let mut chains = vec![format!(
        "[{index}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,fps={},format=yuv420p[v{tag}]",
        fmt_g(fps)
    )];
    if let Some(a) = audio_src {
        chains.push(format!("{a}aformat=sample_rates=48000:channel_layouts=stereo[a{tag}]"));
    }
    chains
}

fn path_arg(p: &Path) -> String {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned()
}

/// ffmpeg arguments for one clip, plus the output duration (for progress).
/// Run them with the clips folder as the working directory.
pub fn render_args(spec: &RenderSpec) -> (Vec<String>, f64) {
    let duration = (spec.end - spec.start).max(0.1);
    let segments = snap_segments(spec.segments.as_deref(), spec.fps);
    let mut out_duration = segments.as_ref().map(|s| s.iter().map(|(a, b)| b - a).sum()).unwrap_or(duration);
    let fps = if spec.fps > 0.0 { spec.fps } else { 30.0 };

    // Input 0 is the source; -ss/-t before -i so they apply to that input only.
    let mut inputs = vec![
        s("-ss"),
        format!("{:.3}", spec.start),
        s("-t"),
        format!("{duration:.3}"),
        s("-i"),
        path_arg(&spec.src),
    ];
    let mut chains = vec![video_filter(spec, segments.as_deref())];
    let mut video_label = "vclip".to_string();
    let mut next_index = 1;

    if let Some(logo) = &spec.logo {
        inputs.extend([s("-i"), path_arg(&logo.path)]);
        chains.push(logo_chain(logo, next_index, spec.out_size.0, &video_label, "vlogo"));
        video_label = "vlogo".into();
        next_index += 1;
    }

    let mut audio_label = None;
    if spec.has_audio {
        // Split audio into 256-sample packets so the cut points are precise.
        let cut = match &segments {
            Some(segs) => format!("asetnsamples=n=256:p=0,aselect='{}',asetpts=N/SR/TB", between(segs, 0.0)),
            None => "anull".into(),
        };
        chains.push(format!("[0:a:0]{cut},aformat=sample_rates=48000:channel_layouts=stereo[aclip]"));
        audio_label = Some("aclip".to_string());
    }

    let bumpers: Vec<(&BumperSpec, &str)> =
        [(spec.intro.as_ref(), "in"), (spec.outro.as_ref(), "out")].into_iter().filter_map(|(b, t)| Some((b?, t))).collect();
    if !bumpers.is_empty() {
        for (bumper, tag) in &bumpers {
            let index = next_index;
            if bumper.is_video {
                inputs.extend([s("-i"), path_arg(&bumper.path)]);
            } else {
                inputs.extend([s("-loop"), s("1"), s("-t"), format!("{:.2}", bumper.duration), s("-i"), path_arg(&bumper.path)]);
            }
            next_index += 1;
            let mut audio_src = None;
            if audio_label.is_some() {
                if bumper.is_video && bumper.keep_audio && bumper.has_audio {
                    audio_src = Some(format!("[{index}:a]"));
                } else {
                    // A silent bumper still needs an audio track to be concatenated.
                    inputs.extend([
                        s("-f"),
                        s("lavfi"),
                        s("-t"),
                        format!("{:.2}", bumper.duration),
                        s("-i"),
                        s("anullsrc=channel_layout=stereo:sample_rate=48000"),
                    ]);
                    audio_src = Some(format!("[{next_index}:a]"));
                    next_index += 1;
                }
            }
            chains.extend(bumper_chains(index, tag, spec.out_size, fps, audio_src.as_deref()));
            out_duration += bumper.duration;
        }
        chains.push(format!("[{video_label}]null[vbody]"));
        if let Some(a) = &audio_label {
            chains.push(format!("[{a}]anull[abody]"));
        }
        let mut order = Vec::new();
        if spec.intro.is_some() {
            order.push("in");
        }
        order.push("body");
        if spec.outro.is_some() {
            order.push("out");
        }
        let with_audio = audio_label.is_some();
        let labels: String =
            order.iter().map(|t| if with_audio { format!("[v{t}][a{t}]") } else { format!("[v{t}]") }).collect();
        chains.push(format!(
            "{labels}concat=n={}:v=1:a={}[v]{}",
            order.len(),
            u8::from(with_audio),
            if with_audio { "[a]" } else { "" }
        ));
        video_label = "v".into();
        audio_label = audio_label.map(|_| "a".to_string());
    }

    let mut args = inputs;
    args.extend([s("-filter_complex"), chains.join(";"), s("-map"), format!("[{video_label}]")]);
    if let Some(a) = audio_label {
        args.extend([s("-map"), format!("[{a}]"), s("-c:a"), s("aac"), s("-b:a"), s("160k")]);
    }
    args.extend(
        ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]
            .map(String::from),
    );
    (args, out_duration)
}

/// Render one clip into `clips_dir/<spec.out_name>` (via a `.part` file).
pub async fn render_clip(
    ffmpeg: &Path,
    clips_dir: &Path,
    spec: &RenderSpec,
    on_progress: Progress<'_>,
    cancel: &CancellationToken,
) -> AppResult<f64> {
    let (mut args, out_duration) = render_args(spec);
    let dst = clips_dir.join(&spec.out_name);
    let tmp = part_path(&dst);
    args.push(tmp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let result = run(ffmpeg, &args, Some(clips_dir), out_duration, Some(on_progress), cancel).await;
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    std::fs::rename(&tmp, &dst)?;
    Ok(out_duration)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ffprobe_json_with_rotation_and_cover_art() {
        let probe = json!({
            "format": { "duration": "62.500000" },
            "streams": [
                { "codec_type": "video", "width": 600, "height": 600, "disposition": { "attached_pic": 1 } },
                { "codec_type": "video", "width": 1920, "height": 1080, "avg_frame_rate": "30000/1001",
                  "side_data_list": [{ "rotation": -90 }] },
                { "codec_type": "audio" }
            ]
        });
        let meta = parse_ffprobe(&probe).unwrap();
        assert_eq!((meta.width, meta.height), (1080, 1920));
        assert!((meta.fps - 29.97).abs() < 0.001);
        assert!((meta.duration - 62.5).abs() < 1e-9);
        assert!(meta.has_audio);

        let audio_only = json!({ "format": { "duration": "5" }, "streams": [{ "codec_type": "audio" }] });
        let meta = parse_ffprobe(&audio_only).unwrap();
        assert_eq!((meta.width, meta.height, meta.fps), (0, 0, 30.0));
        assert!(parse_ffprobe(&json!({ "format": {}, "streams": [] })).is_none());
        // 0/0 frame rates (some webm files) fall back to r_frame_rate.
        let webm = json!({ "format": { "duration": "1" }, "streams": [
            { "codec_type": "video", "width": 640, "height": 360, "avg_frame_rate": "0/0", "r_frame_rate": "25/1" }] });
        assert_eq!(parse_ffprobe(&webm).unwrap().fps, 25.0);
    }

    #[test]
    fn parses_ffmpeg_banner_like_the_web_backend() {
        let text = "Input #0, mov,mp4 from 'a.mp4':\n  Duration: 00:01:02.50, start: 0.000000\n  \
            Stream #0:0[0x1](und): Video: h264 (High), yuv420p(tv), 1280x720 [SAR 1:1 DAR 16:9], 2000 kb/s, 25 fps\n  \
            Stream #0:1[0x2](und): Audio: aac (LC), 44100 Hz, stereo";
        let meta = parse_ffmpeg_info(text).unwrap();
        assert_eq!((meta.width, meta.height, meta.fps), (1280, 720, 25.0));
        assert!((meta.duration - 62.5).abs() < 1e-9);
        assert!(meta.has_audio);
        assert!(parse_ffmpeg_info("not a video").is_none());
    }

    #[test]
    fn reads_progress_lines() {
        assert_eq!(progress_seconds("out_time_us=1500000"), Some(1.5));
        assert_eq!(progress_seconds("out_time_ms=2000000"), Some(2.0));
        assert_eq!(progress_seconds("out_time=00:01:02.500000"), Some(62.5));
        assert_eq!(progress_seconds("out_time_us=N/A"), None);
        assert_eq!(progress_seconds("frame=10"), None);
    }

    #[test]
    fn part_files_keep_the_extension() {
        assert_eq!(part_path(Path::new("/j/proxy.mp4")), Path::new("/j/proxy.part.mp4"));
        assert_eq!(part_path(Path::new("/j/thumbnail.png")), Path::new("/j/thumbnail.part.png"));
    }

    #[test]
    fn crop_and_output_sizes_match_the_web_backend() {
        assert_eq!(crop_size(1920, 1080, "9:16"), Some((606, 1080)));
        assert_eq!(crop_size(1920, 1080, "1:1"), Some((1080, 1080)));
        assert_eq!(crop_size(1080, 1920, "16:9"), Some((1080, 606)));
        assert_eq!(crop_size(1920, 1080, "original"), None);
        assert_eq!(output_size(1919, 1081, "original"), (1918, 1080));
        assert_eq!(output_size(1920, 1080, "4:5"), (1080, 1350));
        assert_eq!(frame_interval(60.0, 20), 5.0);
        assert_eq!(frame_interval(3600.0, 20), 180.0);
    }

    #[test]
    fn snaps_segments_to_frames() {
        let segs = [(0.01, 1.01), (1.5, 1.51), (2.0, 3.333)];
        let snapped = snap_segments(Some(&segs), 30.0).unwrap();
        assert_eq!(snapped.len(), 2);
        assert!((snapped[0].0 - 0.0).abs() < 1e-9 && (snapped[0].1 - 1.0).abs() < 1e-9);
        assert!((snapped[1].1 - 100.0 / 30.0).abs() < 1e-9);
        assert!(snap_segments(None, 30.0).is_none());
        assert!(snap_segments(Some(&[]), 30.0).is_none());
    }

    pub(crate) fn spec() -> RenderSpec {
        RenderSpec {
            src: PathBuf::from("/jobs/a/source.mp4"),
            out_name: "clip_x.mp4".into(),
            start: 10.0,
            end: 40.0,
            aspect: "9:16".into(),
            layout: "crop".into(),
            has_audio: true,
            fps: 30.0,
            ass_name: Some("clip_x.ass".into()),
            face: None,
            segments: None,
            out_size: (1080, 1920),
            logo: None,
            intro: None,
            outro: None,
        }
    }

    fn graph(args: &[String]) -> &str {
        let i = args.iter().position(|a| a == "-filter_complex").unwrap();
        &args[i + 1]
    }

    #[test]
    fn crop_render_matches_the_web_filtergraph() {
        let (args, dur) = render_args(&spec());
        assert_eq!(dur, 30.0);
        assert_eq!(&args[..6], ["-ss", "10.000", "-t", "30.000", "-i", "/jobs/a/source.mp4"]);
        assert_eq!(
            graph(&args),
            "[0:v]fps=30,crop=w='min(iw,ih*0.562500)':h='min(ih,iw/0.562500)',scale=1080:1920,setsar=1[base];\
             [base]null,subtitles=filename=clip_x.ass[vclip];\
             [0:a:0]anull,aformat=sample_rates=48000:channel_layouts=stereo[aclip]"
        );
        assert!(args.windows(2).any(|w| w == ["-map", "[vclip]"]));
        assert!(args.windows(2).any(|w| w == ["-map", "[aclip]"]));
    }

    #[test]
    fn face_crop_and_silence_cuts() {
        let mut sp = spec();
        sp.face = Some(FaceCrop { cmd_file: "clip_x.cmd".into(), cw: 606, ch: 1080, x0: 657, y0: 0 });
        sp.segments = Some(vec![(0.0, 2.0), (3.0, 5.0)]);
        sp.ass_name = None;
        let (args, dur) = render_args(&sp);
        assert_eq!(dur, 4.0);
        let g = graph(&args);
        assert!(g.starts_with("[0:v]fps=30,sendcmd=f=clip_x.cmd,crop=w=606:h=1080:x=657:y=0,scale=1080:1920,setsar=1[base]"));
        assert!(g.contains("[base]select='gte(t,-0.0167)*lt(t,1.9833)+gte(t,2.9833)*lt(t,4.9833)',setpts=N/FRAME_RATE/TB[vclip]"));
        assert!(g.contains("[0:a:0]asetnsamples=n=256:p=0,aselect='gte(t,0.0000)*lt(t,2.0000)+gte(t,3.0000)*lt(t,5.0000)',asetpts=N/SR/TB"));
    }

    #[test]
    fn blur_original_logo_and_bumpers() {
        let mut sp = spec();
        sp.layout = "blur".into();
        assert!(graph(&render_args(&sp).0).contains("boxblur=25:3[bg]"));

        sp.aspect = "original".into();
        assert!(graph(&render_args(&sp).0).starts_with("[0:v]fps=30,scale=trunc(iw/2)*2:trunc(ih/2)*2,setsar=1[base]"));

        let mut sp = spec();
        sp.logo = Some(LogoSpec {
            path: "/b/logo.png".into(),
            size: 12.0,
            margin: 3.0,
            position: "top-right".into(),
            opacity: 0.8,
        });
        sp.intro = Some(BumperSpec { path: "/b/in.png".into(), is_video: false, duration: 2.5, keep_audio: true, has_audio: false });
        sp.outro = Some(BumperSpec { path: "/b/out.mp4".into(), is_video: true, duration: 3.0, keep_audio: true, has_audio: true });
        let (args, dur) = render_args(&sp);
        assert_eq!(dur, 35.5);
        let g = graph(&args);
        assert!(g.contains("[1:v]scale=130:-1,format=rgba,colorchannelmixer=aa=0.800[lg];[vclip][lg]overlay=W-w-32:32:format=auto[vlogo]"));
        // intro image = input 2 (+ silent audio input 3), outro video = input 4 with its own audio
        assert!(args.windows(6).any(|w| w == ["-loop", "1", "-t", "2.50", "-i", "/b/in.png"]));
        assert!(g.contains("[3:a]aformat=sample_rates=48000:channel_layouts=stereo[ain]"));
        assert!(g.contains("[4:a]aformat=sample_rates=48000:channel_layouts=stereo[aout]"));
        assert!(g.ends_with("[vin][ain][vbody][abody][vout][aout]concat=n=3:v=1:a=1[v][a]"));
        assert!(args.windows(2).any(|w| w == ["-map", "[v]"]));

        // No audio in the source: bumpers are concatenated video-only.
        sp.has_audio = false;
        let (args, _) = render_args(&sp);
        assert!(graph(&args).ends_with("[vin][vbody][vout]concat=n=3:v=1:a=0[v]"));
        assert!(!args.iter().any(|a| a == "anullsrc=channel_layout=stereo:sample_rate=48000"));
    }
}
