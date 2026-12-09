//! Settings → System Doctor: what is installed, where it came from, and what to do if it's missing.
//! Also produces the `Capabilities` that gate the UI (`face_tracking`, `subtitles_supported`).

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::state::{AppState, Capabilities};
use crate::sys::env_path;
use crate::sys::process::{command, run_output};
use crate::sys::tools::{Tool, ToolSource};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// PyInstaller one-file sidecars unpack themselves on first start; give them time.
const FACETRACK_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warning,
    Missing,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub status: CheckStatus,
    pub detail: String,
    pub required: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub source: Option<ToolSource>,
    pub hint: Option<String>,
}

impl Check {
    fn new(id: &'static str, label: &'static str, required: bool) -> Check {
        Check {
            id,
            label,
            status: CheckStatus::Missing,
            detail: String::new(),
            required,
            path: None,
            version: None,
            source: None,
            hint: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskInfo {
    pub total_gb: f64,
    pub free_gb: f64,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub checks: Vec<Check>,
    pub capabilities: Capabilities,
    pub disk: Option<DiskInfo>,
    pub secret_backend: crate::storage::secrets::SecretBackend,
    pub os: &'static str,
    pub arch: &'static str,
    pub data_dir: String,
    pub app_version: &'static str,
}

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

async fn capture(program: &Path, args: &[&str], timeout: Duration) -> Option<(bool, String, String)> {
    let mut cmd = command(program);
    cmd.args(args);
    let out = run_output(&mut cmd, timeout, None).await.ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

fn first_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(120).collect())
}

/// `ffmpeg -filters` / `-encoders` list one entry per line with the name as the second column.
pub fn ffmpeg_lists(listing: &str, name: &str) -> bool {
    listing.lines().any(|line| line.split_whitespace().nth(1) == Some(name))
}

pub fn whisper_model_path(state: &AppState, model: &str) -> std::path::PathBuf {
    crate::media::whisper::model_path(&state.paths.models_dir, model)
}

async fn check_ffmpeg(state: &AppState) -> (Check, bool, bool) {
    let mut check = Check::new("ffmpeg", "FFmpeg", true);
    let Some(tool) = state.tools.resolve(Tool::Ffmpeg) else {
        check.detail = "Tidak ditemukan.".into();
        check.hint = Some(install_hint("ffmpeg"));
        return (check, false, false);
    };
    check.path = Some(tool.path.display().to_string());
    check.source = Some(tool.source);
    let (version, encoders, filters) = tokio::join!(
        capture(&tool.path, &["-hide_banner", "-version"], PROBE_TIMEOUT),
        capture(&tool.path, &["-hide_banner", "-encoders"], PROBE_TIMEOUT),
        capture(&tool.path, &["-hide_banner", "-filters"], PROBE_TIMEOUT),
    );
    let Some((true, version_out, _)) = version else {
        check.status = CheckStatus::Error;
        check.detail = "Ditemukan tapi gagal dijalankan.".into();
        return (check, false, false);
    };
    check.version = first_line(&version_out);
    let has_x264 = encoders.map(|(_, out, _)| ffmpeg_lists(&out, "libx264")).unwrap_or(false);
    let has_subs = filters.map(|(_, out, _)| ffmpeg_lists(&out, "subtitles")).unwrap_or(false);
    let mut missing = Vec::new();
    if !has_x264 {
        missing.push("encoder libx264 (H.264)");
    }
    if !has_subs {
        missing.push("filter subtitles (libass)");
    }
    if missing.is_empty() {
        check.status = CheckStatus::Ok;
        check.detail = "H.264 + subtitle siap.".into();
    } else {
        check.status = CheckStatus::Warning;
        check.detail = format!("Tidak ada {}.", missing.join(", "));
        check.hint = Some("Pakai build FFmpeg lengkap (mis. dari gyan.dev / evermeet / paket distro).".into());
    }
    (check, true, has_subs)
}

async fn check_simple(
    state: &AppState,
    tool: Tool,
    id: &'static str,
    label: &'static str,
    required: bool,
    version_args: &[&str],
) -> Check {
    let mut check = Check::new(id, label, required);
    let Some(found) = state.tools.resolve(tool) else {
        check.detail = "Tidak ditemukan.".into();
        check.hint = Some(install_hint(tool.bin_name()));
        return check;
    };
    check.path = Some(found.path.display().to_string());
    check.source = Some(found.source);
    match capture(&found.path, version_args, PROBE_TIMEOUT).await {
        Some((true, out, err)) => {
            check.status = CheckStatus::Ok;
            check.version = first_line(&out).or_else(|| first_line(&err));
            check.detail = "Siap.".into();
        }
        _ => {
            check.status = CheckStatus::Error;
            check.detail = "Ditemukan tapi gagal dijalankan.".into();
        }
    }
    check
}

async fn check_whisper(state: &AppState, model: &str) -> (Check, Check) {
    let mut cli = Check::new("whisper-cli", "Whisper (whisper.cpp)", false);
    match state.tools.resolve(Tool::WhisperCli) {
        Some(found) => {
            cli.path = Some(found.path.display().to_string());
            cli.source = Some(found.source);
            cli.status = CheckStatus::Ok;
            cli.detail = "Siap untuk transkrip & subtitle per kata.".into();
        }
        None => {
            cli.detail = "Tidak ditemukan: subtitle memakai waktu perkiraan AI, dan agen yang tidak bisa menonton \
                          video (Claude, Codex) tidak bisa memilih klip dari video bersuara."
                .into();
            cli.hint = Some(install_hint("whisper-cli"));
        }
    }
    let mut model_check = Check::new("whisper-model", "Model Whisper", false);
    let path = whisper_model_path(state, model);
    model_check.path = Some(path.display().to_string());
    if crate::media::whisper::model_ready(&state.paths.models_dir, model) {
        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
        model_check.status = CheckStatus::Ok;
        model_check.detail = format!("{model} ({:.0} MB)", size as f64 / 1e6);
    } else {
        let size = crate::media::whisper::model_info(model).map(|m| m.size as f64 / 1e6).unwrap_or(0.0);
        model_check.detail = format!("Model {model} belum diunduh.");
        model_check.hint = Some(format!("Diunduh otomatis saat transkrip pertama (sekali saja, sekitar {size:.0} MB)."));
    }
    (cli, model_check)
}

async fn check_facetrack(state: &AppState) -> (Check, bool) {
    let mut check = Check::new("facetrack", "Pelacak wajah (MediaPipe)", false);
    let Some(found) = state.tools.resolve(Tool::Facetrack) else {
        check.detail = "Add-on clipping-facetrack belum terpasang: tata letak \"Fokus wajah\" dinonaktifkan.".into();
        check.hint = Some("Pasang add-on clipping-facetrack atau pakai tata letak Crop/Blur.".into());
        return (check, false);
    };
    check.path = Some(found.path.display().to_string());
    check.source = Some(found.source);
    match capture(&found.path, &["--check"], FACETRACK_TIMEOUT).await {
        Some((ok, out, err)) => {
            let report: Option<serde_json::Value> = out.lines().rev().find_map(|l| serde_json::from_str(l).ok());
            let ready = ok && report.as_ref().and_then(|r| r.get("ok")).and_then(|v| v.as_bool()).unwrap_or(false);
            check.version = report
                .as_ref()
                .and_then(|r| r.get("mediapipe"))
                .and_then(|v| v.as_str())
                .map(|v| format!("mediapipe {v}"));
            if ready {
                check.status = CheckStatus::Ok;
                check.detail = "Siap.".into();
            } else {
                check.status = CheckStatus::Error;
                check.detail = report
                    .as_ref()
                    .and_then(|r| r.get("error"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| first_line(&err))
                    .unwrap_or_else(|| "Pemeriksaan gagal.".into());
            }
            (check.clone(), ready)
        }
        None => {
            check.status = CheckStatus::Error;
            check.detail = "Tidak merespons pemeriksaan (--check).".into();
            (check, false)
        }
    }
}

/// WebKitGTK plays `<video>` through GStreamer; without an H.264 decoder clips show black frames.
async fn check_gstreamer() -> Option<Check> {
    if os_name() != "linux" {
        return None;
    }
    let mut check = Check::new("gstreamer-h264", "Pemutar video (GStreamer H.264)", false);
    let Some(inspect) = env_path::which("gst-inspect-1.0") else {
        check.status = CheckStatus::Warning;
        check.detail = "gst-inspect-1.0 tidak ditemukan; tidak bisa memastikan dekoder H.264.".into();
        check.hint = Some("Pasang gstreamer1.0-libav (Debian/Ubuntu) atau gst-libav (Arch/Fedora).".into());
        return Some(check);
    };
    for element in ["avdec_h264", "openh264dec", "vah264dec", "vaapih264dec", "nvh264dec"] {
        if let Some((true, _, _)) = capture(&inspect, &["--exists", element], PROBE_TIMEOUT).await {
            check.status = CheckStatus::Ok;
            check.detail = format!("Dekoder {element} tersedia.");
            return Some(check);
        }
    }
    check.detail = "Tidak ada dekoder H.264: pratinjau klip bisa tampil hitam.".into();
    check.hint = Some("Pasang gstreamer1.0-libav (Debian/Ubuntu) atau gst-libav (Arch/Fedora).".into());
    Some(check)
}

fn check_js_runtime() -> Check {
    let mut check = Check::new("js-runtime", "Runtime JS untuk yt-dlp", false);
    let found: Vec<&str> = ["deno", "node", "bun"].into_iter().filter(|n| env_path::which(n).is_some()).collect();
    if found.is_empty() {
        check.status = CheckStatus::Warning;
        check.detail = "Tidak ada deno/node/bun: sebagian video YouTube bisa gagal diunduh.".into();
        check.hint = Some("Pasang Deno atau Node.js.".into());
    } else {
        check.status = CheckStatus::Ok;
        check.detail = found.join(", ");
    }
    check
}

fn disk_info(dir: &Path) -> Option<DiskInfo> {
    let free = fs4::available_space(dir).ok()? as f64 / 1024f64.powi(3);
    let total = fs4::total_space(dir).ok()? as f64 / 1024f64.powi(3);
    let status = if free < 2.0 { "critical" } else if free < 10.0 { "warning" } else { "ok" };
    Some(DiskInfo { total_gb: (total * 100.0).round() / 100.0, free_gb: (free * 100.0).round() / 100.0, status })
}

fn install_hint(tool: &str) -> String {
    let os = os_name();
    match (tool, os) {
        ("ffmpeg" | "ffprobe", "macos") => "brew install ffmpeg".into(),
        ("ffmpeg" | "ffprobe", "windows") => "winget install Gyan.FFmpeg".into(),
        ("ffmpeg" | "ffprobe", _) => "Pasang paket ffmpeg dari package manager distro.".into(),
        ("yt-dlp", "macos") => "brew install yt-dlp".into(),
        ("yt-dlp", "windows") => "winget install yt-dlp.yt-dlp".into(),
        ("yt-dlp", _) => "Pasang paket yt-dlp atau unduh dari github.com/yt-dlp/yt-dlp.".into(),
        ("whisper-cli", "macos") => "brew install whisper-cpp".into(),
        ("whisper-cli", _) => "Bangun whisper.cpp (github.com/ggml-org/whisper.cpp) dan taruh whisper-cli di PATH.".into(),
        _ => format!("Pasang {tool}."),
    }
}

/// Probe everything (a few seconds), cache the capabilities on the state, return the report.
pub async fn run(state: &AppState) -> DoctorReport {
    let settings = state.settings().unwrap_or_default();
    let ((ffmpeg, has_ffmpeg, has_subs), ffprobe, ytdlp, (whisper, model), (facetrack, face_ok), gst) = tokio::join!(
        check_ffmpeg(state),
        check_simple(state, Tool::Ffprobe, "ffprobe", "FFprobe", true, &["-hide_banner", "-version"]),
        check_simple(state, Tool::YtDlp, "yt-dlp", "yt-dlp (unduh dari link)", false, &["--version"]),
        check_whisper(state, &settings.whisper_model),
        check_facetrack(state),
        check_gstreamer(),
    );
    let mut checks = vec![ffmpeg, ffprobe, ytdlp, check_js_runtime(), whisper, model, facetrack];
    checks.extend(gst);
    let capabilities = Capabilities { face_tracking: face_ok, subtitles_supported: has_subs, ffmpeg: has_ffmpeg };
    state.set_capabilities(capabilities.clone());
    DoctorReport {
        checks,
        capabilities,
        disk: disk_info(&state.paths.data_dir),
        secret_backend: state.secrets.backend(),
        os: os_name(),
        arch: std::env::consts::ARCH,
        data_dir: state.paths.data_dir.display().to_string(),
        app_version: env!("CARGO_PKG_VERSION"),
    }
}

/// Capabilities without the full report (cached after the first probe).
pub async fn capabilities(state: &AppState) -> Capabilities {
    if let Some(caps) = state.cached_capabilities() {
        return caps;
    }
    let ((_, has_ffmpeg, has_subs), (_, face_ok)) = tokio::join!(check_ffmpeg(state), check_facetrack(state));
    let caps = Capabilities { face_tracking: face_ok, subtitles_supported: has_subs, ffmpeg: has_ffmpeg };
    state.set_capabilities(caps.clone());
    caps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_listings() {
        let filters = " ... subtitles         V->V       Render text subtitles onto input video using the libass library.\n T.. sendcmd  N->N  Send commands";
        assert!(ffmpeg_lists(filters, "subtitles"));
        assert!(ffmpeg_lists(filters, "sendcmd"));
        assert!(!ffmpeg_lists(filters, "ass"));
        let encoders = " V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC";
        assert!(ffmpeg_lists(encoders, "libx264"));
        assert!(!ffmpeg_lists(encoders, "libx265"));
    }
}
