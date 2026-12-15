//! Speaker-following crop: runs the optional `clipping-facetrack` sidecar (MediaPipe) and turns
//! its camera path into an ffmpeg `sendcmd` file (port of `facetrack.write_sendcmd`).
//!
//! Sidecar protocol (stdout, JSON lines): `{"progress": 0.4}` ... `{"result": {"keys", "stats"}}`,
//! or `{"ok": false, "error": "..."}` with a non-zero exit code.

use std::path::Path;
use std::process::Stdio;

use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::sys::process::{self, kill_tree, tail};

/// Camera path samples per second (must match the sidecar's `SAMPLE_FPS`).
pub const SAMPLE_FPS: f64 = 5.0;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Stats {
    pub coverage: f64,
    pub people: u32,
    pub cuts: u32,
}

/// One key per sample: normalized face centre and whether a hard cut starts here.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Track {
    pub keys: Vec<(f64, f64, bool)>,
    pub stats: Stats,
}

pub struct TrackRequest<'a> {
    pub sidecar: &'a Path,
    pub ffmpeg: &'a Path,
    pub src: &'a Path,
    pub start: f64,
    pub end: f64,
    pub width: u32,
    pub height: u32,
    pub crop: (u32, u32),
}

pub async fn track(
    req: &TrackRequest<'_>,
    on_progress: &(dyn Fn(f64) + Send + Sync),
    cancel: &CancellationToken,
) -> AppResult<Track> {
    let mut cmd = process::command(req.sidecar);
    cmd.arg("track")
        .arg("--src")
        .arg(req.src)
        .args(["--start", &format!("{:.3}", req.start), "--end", &format!("{:.3}", req.end)])
        .args(["--width", &req.width.to_string(), "--height", &req.height.to_string()])
        .args(["--crop-w", &format!("{:.6}", req.crop.0 as f64 / req.width.max(1) as f64)])
        .args(["--crop-h", &format!("{:.6}", req.crop.1 as f64 / req.height.max(1) as f64)])
        .arg("--ffmpeg")
        .arg(req.ffmpeg);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("Pelacak wajah tidak bisa dijalankan: {e}")))?;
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
    let mut result: Option<Track> = None;
    let mut error: Option<String> = None;
    let work = async {
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(p) = msg["progress"].as_f64() {
                    on_progress(p.clamp(0.0, 0.99));
                } else if !msg["result"].is_null() {
                    result = serde_json::from_value(msg["result"].clone()).ok();
                } else if let Some(e) = msg["error"].as_str() {
                    error = Some(e.to_string());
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
    match (status.success(), result) {
        (true, Some(track)) => {
            on_progress(1.0);
            Ok(track)
        }
        _ => Err(AppError::msg(format!(
            "Pelacakan wajah gagal: {}",
            error.unwrap_or_else(|| {
                let t = tail(&stderr, 2);
                if t.is_empty() { "tidak ada hasil".into() } else { t }
            })
        ))),
    }
}

/// Top-left crop position for a face centre; the face sits slightly above the middle.
fn position(cx: f64, cy: f64, iw: u32, ih: u32, cw: u32, ch: u32) -> (u32, u32) {
    let x = (cx * iw as f64 - cw as f64 / 2.0).round();
    let y = (cy * ih as f64 - ch as f64 * 0.42).round();
    let max_x = iw.saturating_sub(cw) as f64;
    let max_y = ih.saturating_sub(ch) as f64;
    (x.clamp(0.0, max_x) as u32, y.clamp(0.0, max_y) as u32)
}

/// Per-frame crop commands (`<t> crop x X, crop y Y;`), interpolating between samples except
/// across cuts. Returns the file body and the initial position.
pub fn sendcmd(keys: &[(f64, f64, bool)], duration: f64, iw: u32, ih: u32, cw: u32, ch: u32, fps: u32) -> (String, (u32, u32)) {
    if keys.is_empty() {
        return (String::new(), position(0.5, 0.45, iw, ih, cw, ch));
    }
    let n = keys.len();
    let mut lines = Vec::new();
    let mut last = None;
    let frames = (duration * fps as f64) as usize;
    for k in 0..=frames {
        let t = k as f64 / fps as f64;
        let s = t * SAMPLE_FPS;
        let i = (s as usize).min(n - 1);
        let j = i + 1;
        let (cx, cy) = if j >= n || keys[j].2 {
            (keys[i].0, keys[i].1)
        } else {
            let f = s - i as f64;
            (keys[i].0 + (keys[j].0 - keys[i].0) * f, keys[i].1 + (keys[j].1 - keys[i].1) * f)
        };
        let p = position(cx, cy, iw, ih, cw, ch);
        if Some(p) != last {
            lines.push(format!("{t:.3} crop x {}, crop y {};", p.0, p.1));
            last = Some(p);
        }
    }
    let mut body = lines.join("\n");
    body.push('\n');
    (body, position(keys[0].0, keys[0].1, iw, ih, cw, ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_crop_commands_like_the_web_backend() {
        let keys = vec![(0.5, 0.5, false), (0.5, 0.5, false), (0.6, 0.5, false), (0.2, 0.5, true)];
        let (body, start) = sendcmd(&keys, 0.8, 1920, 1080, 606, 1080, 10);
        assert_eq!(start, (657, 0));
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines[0], "0.000 crop x 657, crop y 0;");
        // Interpolates from sample 1 to 2 (0.2 s → 0.4 s), then cuts straight to sample 3.
        assert!(lines.iter().any(|l| l.starts_with("0.300 crop x 753")));
        assert!(lines.iter().any(|l| l == &"0.600 crop x 81, crop y 0;"));
        assert_eq!(lines.len(), lines.iter().collect::<std::collections::HashSet<_>>().len());
    }

    #[test]
    fn clamps_to_the_frame_and_handles_no_faces() {
        assert_eq!(position(0.0, 0.0, 1920, 1080, 606, 1080), (0, 0));
        assert_eq!(position(1.0, 1.0, 1920, 1080, 606, 1080), (1314, 0));
        let (body, start) = sendcmd(&[], 3.0, 1920, 1080, 606, 1080, 30);
        assert!(body.is_empty());
        assert_eq!(start, (657, 0));
    }

    #[test]
    fn parses_the_sidecar_result() {
        let v = serde_json::json!({ "keys": [[0.4, 0.45, false], [0.41, 0.45, true]], "stats": { "coverage": 0.9, "people": 2, "cuts": 1 } });
        let t: Track = serde_json::from_value(v).unwrap();
        assert_eq!(t.keys[1], (0.41, 0.45, true));
        assert_eq!(t.stats, Stats { coverage: 0.9, people: 2, cuts: 1 });
    }

    /// `CLIPPING_FACETRACK=... CLIPPING_FACETRACK_VIDEO=... cargo test live_facetrack -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_facetrack() {
        let sidecar = std::env::var("CLIPPING_FACETRACK").expect("CLIPPING_FACETRACK");
        let video = std::env::var("CLIPPING_FACETRACK_VIDEO").expect("CLIPPING_FACETRACK_VIDEO");
        let ffmpeg = which::which("ffmpeg").unwrap();
        let req = TrackRequest {
            sidecar: Path::new(&sidecar),
            ffmpeg: &ffmpeg,
            src: Path::new(&video),
            start: 15.0,
            end: 25.0,
            width: 1280,
            height: 720,
            crop: (404, 720),
        };
        let t = track(&req, &|p| eprintln!("progress {p:.2}"), &CancellationToken::new()).await.unwrap();
        eprintln!("{:?}", t.stats);
        assert_eq!(t.keys.len(), 50);
        assert!(t.stats.coverage > 0.9);
    }
}
