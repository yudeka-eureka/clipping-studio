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

/// Language of the report's text (the UI language the Settings page passes in).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Id,
    En,
}

impl Lang {
    /// `id…` is Indonesian; any other language tag (`en`, `en_US.UTF-8`, `de`) is English.
    pub fn parse(raw: Option<&str>) -> Lang {
        match raw.map(str::trim) {
            Some(code) if !code.is_empty() && !code.to_ascii_lowercase().starts_with("id") => Lang::En,
            _ => Lang::Id,
        }
    }

    fn pick(self, id: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Id => id,
            Lang::En => en,
        }
    }
}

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

async fn check_ffmpeg(state: &AppState, lang: Lang) -> (Check, bool, bool) {
    let mut check = Check::new("ffmpeg", "FFmpeg", true);
    let Some(tool) = state.tools.resolve(Tool::Ffmpeg) else {
        check.detail = lang.pick("Tidak ditemukan.", "Not found.").into();
        check.hint = Some(install_hint("ffmpeg", lang));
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
        check.detail = lang.pick("Ditemukan tapi gagal dijalankan.", "Found, but it fails to run.").into();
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
        check.detail = lang.pick("H.264 + subtitle siap.", "H.264 and subtitles ready.").into();
    } else {
        check.status = CheckStatus::Warning;
        check.detail = format!("{} {}.", lang.pick("Tidak ada", "Missing"), missing.join(", "));
        check.hint = Some(
            lang.pick(
                "Pakai build FFmpeg lengkap (mis. dari gyan.dev / evermeet / paket distro).",
                "Use a full FFmpeg build (for example from gyan.dev, evermeet or your distro's package).",
            )
            .into(),
        );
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
    lang: Lang,
) -> Check {
    let mut check = Check::new(id, label, required);
    let Some(found) = state.tools.resolve(tool) else {
        check.detail = lang.pick("Tidak ditemukan.", "Not found.").into();
        check.hint = Some(install_hint(tool.bin_name(), lang));
        return check;
    };
    check.path = Some(found.path.display().to_string());
    check.source = Some(found.source);
    match capture(&found.path, version_args, PROBE_TIMEOUT).await {
        Some((true, out, err)) => {
            check.status = CheckStatus::Ok;
            check.version = first_line(&out).or_else(|| first_line(&err));
            check.detail = lang.pick("Siap.", "Ready.").into();
        }
        _ => {
            check.status = CheckStatus::Error;
            check.detail = lang.pick("Ditemukan tapi gagal dijalankan.", "Found, but it fails to run.").into();
        }
    }
    check
}

async fn check_whisper(state: &AppState, model: &str, lang: Lang) -> (Check, Check) {
    let mut cli = Check::new("whisper-cli", "Whisper (whisper.cpp)", false);
    match state.tools.resolve(Tool::WhisperCli) {
        Some(found) => {
            cli.path = Some(found.path.display().to_string());
            cli.source = Some(found.source);
            cli.status = CheckStatus::Ok;
            cli.detail = lang.pick("Siap untuk transkrip & subtitle per kata.", "Ready for transcripts and word-timed subtitles.").into();
        }
        None => {
            cli.detail = lang
                .pick(
                    "Tidak ditemukan: subtitle memakai waktu perkiraan AI, dan agen yang tidak bisa menonton \
                     video (Claude, Codex) tidak bisa memilih klip dari video bersuara.",
                    "Not found: subtitles use the AI's estimated timing, and agents that cannot watch video \
                     (Claude, Codex) cannot pick clips from spoken video.",
                )
                .into();
            cli.hint = Some(install_hint("whisper-cli", lang));
        }
    }
    let mut model_check = Check::new("whisper-model", lang.pick("Model Whisper", "Whisper model"), false);
    let path = whisper_model_path(state, model);
    model_check.path = Some(path.display().to_string());
    if crate::media::whisper::model_ready(&state.paths.models_dir, model) {
        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
        model_check.status = CheckStatus::Ok;
        model_check.detail = format!("{model} ({:.0} MB)", size as f64 / 1e6);
    } else {
        let size = crate::media::whisper::model_info(model).map(|m| m.size as f64 / 1e6).unwrap_or(0.0);
        model_check.detail = match lang {
            Lang::Id => format!("Model {model} belum diunduh."),
            Lang::En => format!("The {model} model is not downloaded yet."),
        };
        model_check.hint = Some(match lang {
            Lang::Id => format!("Diunduh otomatis saat transkrip pertama (sekali saja, sekitar {size:.0} MB)."),
            Lang::En => format!("It downloads on the first transcript (once, about {size:.0} MB)."),
        });
    }
    (cli, model_check)
}

async fn check_facetrack(state: &AppState, lang: Lang) -> (Check, bool) {
    let mut check = Check::new("facetrack", lang.pick("Pelacak wajah (MediaPipe)", "Face tracker (MediaPipe)"), false);
    let Some(found) = state.tools.resolve(Tool::Facetrack) else {
        check.detail = lang
            .pick(
                "Pelacak wajah tidak ada di instalasi ini: tata letak \"Fokus wajah\" dinonaktifkan.",
                "The face tracker is not part of this install, so the \"Face focus\" layout is off.",
            )
            .into();
        check.hint = Some(
            if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
                lang.pick(
                    "MediaPipe belum tersedia untuk Mac Intel. Pakai tata letak Crop atau Blur.",
                    "MediaPipe is not available for Intel Macs. Use the Crop or Blur layout.",
                )
            } else {
                lang.pick(
                    "Pasang ulang Clipping Studio dari installer resmi (pelacak wajah ikut di dalamnya), atau pakai tata letak Crop/Blur.",
                    "Reinstall Clipping Studio from the official installer (it includes the face tracker), or use the Crop or Blur layout.",
                )
            }
            .into(),
        );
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
                check.detail = lang.pick("Siap.", "Ready.").into();
            } else {
                check.status = CheckStatus::Error;
                check.detail = report
                    .as_ref()
                    .and_then(|r| r.get("error"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .or_else(|| first_line(&err))
                    .unwrap_or_else(|| lang.pick("Pemeriksaan gagal.", "The check failed.").into());
            }
            (check.clone(), ready)
        }
        None => {
            check.status = CheckStatus::Error;
            check.detail = lang.pick("Tidak merespons pemeriksaan (--check).", "No answer to the check (--check).").into();
            (check, false)
        }
    }
}

/// WebKitGTK plays `<video>` through GStreamer; without an H.264 decoder clips show black frames.
async fn check_gstreamer(lang: Lang) -> Option<Check> {
    if os_name() != "linux" {
        return None;
    }
    let gst_hint = lang.pick(
        "Pasang gstreamer1.0-libav (Debian/Ubuntu) atau gst-libav (Arch/Fedora).",
        "Install gstreamer1.0-libav (Debian/Ubuntu) or gst-libav (Arch/Fedora).",
    );
    let mut check = Check::new("gstreamer-h264", lang.pick("Pemutar video (GStreamer H.264)", "Video player (GStreamer H.264)"), false);
    let Some(inspect) = env_path::which("gst-inspect-1.0") else {
        check.status = CheckStatus::Warning;
        check.detail = lang
            .pick(
                "gst-inspect-1.0 tidak ditemukan; tidak bisa memastikan dekoder H.264.",
                "gst-inspect-1.0 not found, so the H.264 decoder cannot be confirmed.",
            )
            .into();
        check.hint = Some(gst_hint.into());
        return Some(check);
    };
    for element in ["avdec_h264", "openh264dec", "vah264dec", "vaapih264dec", "nvh264dec"] {
        if let Some((true, _, _)) = capture(&inspect, &["--exists", element], PROBE_TIMEOUT).await {
            check.status = CheckStatus::Ok;
            check.detail = match lang {
                Lang::Id => format!("Dekoder {element} tersedia."),
                Lang::En => format!("Decoder {element} is available."),
            };
            return Some(check);
        }
    }
    check.detail = lang
        .pick(
            "Tidak ada dekoder H.264: pratinjau klip bisa tampil hitam.",
            "No H.264 decoder: clip previews may play black.",
        )
        .into();
    check.hint = Some(gst_hint.into());
    Some(check)
}

fn check_js_runtime(lang: Lang) -> Check {
    let mut check = Check::new("js-runtime", lang.pick("Runtime JS untuk yt-dlp", "JS runtime for yt-dlp"), false);
    let found: Vec<&str> = ["deno", "node", "bun"].into_iter().filter(|n| env_path::which(n).is_some()).collect();
    if found.is_empty() {
        check.status = CheckStatus::Warning;
        check.detail = lang
            .pick(
                "Tidak ada deno/node/bun: sebagian video YouTube bisa gagal diunduh.",
                "No deno, node or bun: some YouTube videos may fail to download.",
            )
            .into();
        check.hint = Some(lang.pick("Pasang Deno atau Node.js.", "Install Deno or Node.js.").into());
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

fn install_hint(tool: &str, lang: Lang) -> String {
    let os = os_name();
    match (tool, os) {
        ("ffmpeg" | "ffprobe", "macos") => "brew install ffmpeg".into(),
        ("ffmpeg" | "ffprobe", "windows") => "winget install Gyan.FFmpeg".into(),
        ("ffmpeg" | "ffprobe", _) => lang
            .pick("Pasang paket ffmpeg dari package manager distro.", "Install the ffmpeg package from your distro's package manager.")
            .into(),
        ("yt-dlp", "macos") => "brew install yt-dlp".into(),
        ("yt-dlp", "windows") => "winget install yt-dlp.yt-dlp".into(),
        ("yt-dlp", _) => lang
            .pick(
                "Pasang paket yt-dlp atau unduh dari github.com/yt-dlp/yt-dlp.",
                "Install the yt-dlp package or download it from github.com/yt-dlp/yt-dlp.",
            )
            .into(),
        ("whisper-cli", "macos") => "brew install whisper-cpp".into(),
        ("whisper-cli", _) => lang
            .pick(
                "Bangun whisper.cpp (github.com/ggml-org/whisper.cpp) dan taruh whisper-cli di PATH.",
                "Build whisper.cpp (github.com/ggml-org/whisper.cpp) and put whisper-cli on your PATH.",
            )
            .into(),
        _ => match lang {
            Lang::Id => format!("Pasang {tool}."),
            Lang::En => format!("Install {tool}."),
        },
    }
}

/// Probe everything (a few seconds), cache the capabilities on the state, return the report.
pub async fn run(state: &AppState, lang: Lang) -> DoctorReport {
    let settings = state.settings().unwrap_or_default();
    let ytdlp_label = lang.pick("yt-dlp (unduh dari link)", "yt-dlp (download from a link)");
    let ((ffmpeg, has_ffmpeg, has_subs), ffprobe, ytdlp, (whisper, model), (facetrack, face_ok), gst) = tokio::join!(
        check_ffmpeg(state, lang),
        check_simple(state, Tool::Ffprobe, "ffprobe", "FFprobe", true, &["-hide_banner", "-version"], lang),
        check_simple(state, Tool::YtDlp, "yt-dlp", ytdlp_label, false, &["--version"], lang),
        check_whisper(state, &settings.whisper_model, lang),
        check_facetrack(state, lang),
        check_gstreamer(lang),
    );
    let mut checks = vec![ffmpeg, ffprobe, ytdlp, check_js_runtime(lang), whisper, model, facetrack];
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
    let ((_, has_ffmpeg, has_subs), (_, face_ok)) =
        tokio::join!(check_ffmpeg(state, Lang::Id), check_facetrack(state, Lang::Id));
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

    #[test]
    fn report_language_follows_the_ui() {
        assert_eq!(Lang::parse(Some("en")), Lang::En);
        assert_eq!(Lang::parse(Some("en_US.UTF-8")), Lang::En);
        assert_eq!(Lang::parse(Some("id")), Lang::Id);
        assert_eq!(Lang::parse(Some("id_ID.UTF-8")), Lang::Id);
        assert_eq!(Lang::parse(None), Lang::Id);
        assert_eq!(install_hint("something", Lang::En), "Install something.");
    }

    #[tokio::test]
    async fn english_report_has_no_indonesian_text() {
        let state = crate::state::testing::test_state();
        let report = run(&state, Lang::En).await;
        let indonesian = ["Tidak", "Pasang", "Siap", "Ditemukan", "belum", "dekoder", "unduh", "Pelacak", "Pemutar"];
        for check in &report.checks {
            let text = format!("{} {} {}", check.label, check.detail, check.hint.as_deref().unwrap_or(""));
            assert!(!indonesian.iter().any(|w| text.contains(w)), "{}: {text}", check.id);
        }
    }
}
