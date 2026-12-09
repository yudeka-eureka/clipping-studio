//! Download a video from a link with the `yt-dlp` binary (port of `pipeline._download`).
//!
//! Progress and the final file path come from `--progress-template` / `--print` lines on stdout,
//! so no yt-dlp internals are needed. Cookies (file or browser) are passed by reference only.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::sys::env_path;
use crate::sys::process::{self, kill_tree, tail};

/// Best ≤1080p MP4 first, then anything (same preference as the web backend).
const FORMAT: &str =
    "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b";
const PROGRESS_TAG: &str = "__CS_PROGRESS__";
const TITLE_TAG: &str = "__CS_TITLE__";
const FILE_TAG: &str = "__CS_FILE__";

#[derive(Debug, Clone, Default)]
pub struct Cookies {
    /// Netscape cookies.txt chosen by the user.
    pub file: Option<PathBuf>,
    /// `firefox`, `chrome`, ... (yt-dlp reads the browser's cookie store itself).
    pub from_browser: Option<String>,
}

impl Cookies {
    fn is_set(&self) -> bool {
        self.file.is_some() || self.from_browser.is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Downloaded {
    pub path: PathBuf,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Progress { fraction: f64, speed: Option<String> },
    Title(String),
    File(PathBuf),
    Other,
}

fn num(raw: &str) -> Option<f64> {
    raw.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// Parse one stdout line produced by our `--progress-template` / `--print` templates.
pub fn parse_line(line: &str) -> Line {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix(PROGRESS_TAG) {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let done = parts.first().and_then(|v| num(v)).unwrap_or(0.0);
        let total = parts.get(1).and_then(|v| num(v)).or_else(|| parts.get(2).and_then(|v| num(v)));
        let speed = parts.get(3..).map(|s| s.join(" ")).filter(|s| !s.is_empty() && !s.contains("NA") && s != "Unknown B/s");
        let fraction = total.map(|t| (done / t).clamp(0.0, 1.0)).unwrap_or(0.0);
        return Line::Progress { fraction, speed };
    }
    if let Some(title) = line.strip_prefix(TITLE_TAG) {
        let title = title.trim();
        return if title.is_empty() || title == "NA" { Line::Other } else { Line::Title(title.to_string()) };
    }
    if let Some(file) = line.strip_prefix(FILE_TAG) {
        let file = file.trim();
        return if file.is_empty() || file == "NA" { Line::Other } else { Line::File(PathBuf::from(file)) };
    }
    Line::Other
}

/// JavaScript runtimes yt-dlp can use to solve YouTube challenges (it only enables deno itself).
pub fn js_runtimes() -> Vec<(String, PathBuf)> {
    ["deno", "node", "bun", "quickjs"]
        .iter()
        .filter_map(|name| env_path::which(name).map(|p| (name.to_string(), p)))
        .collect()
}

pub fn args(url: &str, out_dir: &Path, ffmpeg: Option<&Path>, cookies: &Cookies, runtimes: &[(String, PathBuf)]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--newline",
        "--no-playlist",
        "--no-mtime",
        "--no-colors",
        "--encoding",
        "utf-8",
        "--socket-timeout",
        "30",
        "--no-simulate",
        "--progress",
        "-f",
        FORMAT,
        "--merge-output-format",
        "mp4",
    ]
    .map(String::from)
    .to_vec();
    args.push("-o".into());
    args.push(out_dir.join("source.%(ext)s").to_string_lossy().into_owned());
    args.push("--progress-template".into());
    args.push(format!(
        "download:{PROGRESS_TAG} %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress._speed_str)s"
    ));
    args.push("--print".into());
    args.push(format!("before_dl:{TITLE_TAG} %(title)s"));
    args.push("--print".into());
    args.push(format!("after_move:{FILE_TAG} %(filepath)s"));
    if let Some(ffmpeg) = ffmpeg {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.to_string_lossy().into_owned());
    }
    for (name, path) in runtimes {
        args.push("--js-runtimes".into());
        args.push(format!("{name}:{}", path.display()));
    }
    if let Some(file) = &cookies.file {
        args.push("--cookies".into());
        args.push(file.to_string_lossy().into_owned());
    } else if let Some(browser) = &cookies.from_browser {
        args.push("--cookies-from-browser".into());
        args.push(browser.clone());
    }
    // `--` so a link can never be read as an option.
    args.push("--".into());
    args.push(url.to_string());
    args
}

/// Turn yt-dlp's stderr into a message the user can act on.
pub fn explain_error(stderr: &str, has_cookies: bool) -> String {
    let normalized = stderr.replace('’', "'").to_lowercase();
    if normalized.contains("confirm you're not a bot") || normalized.contains("sign in to confirm") {
        return if has_cookies {
            "YouTube masih meminta verifikasi bot walau cookies sudah dipakai. Buka YouTube di browser itu, \
             pastikan masih masuk, lalu coba lagi."
                .into()
        } else {
            "YouTube meminta verifikasi bot. Pilih browser yang sudah masuk YouTube di Pengaturan → \
             Pemrosesan → Cookies YouTube, lalu coba lagi."
                .into()
        };
    }
    if normalized.contains("requested format is not available") && js_runtimes().is_empty() {
        return "Format video YouTube tidak tersedia karena yt-dlp butuh runtime JavaScript. Pasang deno atau \
                Node.js, lalu coba lagi."
            .into();
    }
    if normalized.contains("unsupported url") {
        return "Link ini tidak didukung yt-dlp.".into();
    }
    if normalized.contains("private video") || normalized.contains("video unavailable") {
        return "Video tidak bisa diakses (privat, dihapus, atau dibatasi wilayah).".into();
    }
    let errors: Vec<&str> = stderr.lines().filter(|l| l.contains("ERROR")).collect();
    let detail = if errors.is_empty() { tail(stderr, 3) } else { errors[errors.len().saturating_sub(2)..].join("\n") };
    if detail.is_empty() {
        "yt-dlp gagal mengunduh video.".into()
    } else {
        format!("yt-dlp gagal mengunduh video: {}", detail.trim())
    }
}

/// The finished `source.*` file (largest one, ignoring partial downloads).
pub fn find_source(out_dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<(u64, PathBuf)> = std::fs::read_dir(out_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            name.starts_with("source.") && !name.ends_with(".part") && !name.ends_with(".ytdl") && !name.contains(".part-Frag")
        })
        .filter_map(|p| Some((p.metadata().ok().filter(|m| m.is_file() && m.len() > 0)?.len(), p)))
        .collect();
    files.sort();
    files.pop().map(|(_, p)| p)
}

fn remove_partials(out_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(out_dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("source.") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

pub async fn download(
    ytdlp: &Path,
    ffmpeg: Option<&Path>,
    url: &str,
    out_dir: &Path,
    cookies: &Cookies,
    on_progress: &(dyn Fn(f64, Option<&str>) + Send + Sync),
    cancel: &CancellationToken,
) -> AppResult<Downloaded> {
    std::fs::create_dir_all(out_dir)?;
    remove_partials(out_dir);
    let mut cmd = process::command(ytdlp);
    cmd.args(args(url, out_dir, ffmpeg, cookies, &js_runtimes()));
    cmd.current_dir(out_dir).env("PYTHONIOENCODING", "utf-8").env("NO_COLOR", "1");
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("yt-dlp tidak bisa dijalankan: {e}")))?;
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
    let mut title = None;
    let mut file = None;
    let work = async {
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match parse_line(&line) {
                    Line::Progress { fraction, speed } => on_progress(fraction, speed.as_deref()),
                    Line::Title(t) => title = Some(t),
                    Line::File(f) => file = Some(f),
                    Line::Other => {}
                }
            }
        }
        child.wait().await
    };
    let status = tokio::select! {
        status = work => status?,
        _ = cancel.cancelled() => {
            kill_tree(pid);
            remove_partials(out_dir);
            return Err(AppError::Cancelled);
        }
    };
    let stderr = err_task.await.unwrap_or_default();
    if !status.success() {
        remove_partials(out_dir);
        return Err(AppError::msg(explain_error(&stderr, cookies.is_set())));
    }
    let path = file.filter(|p| p.is_file()).or_else(|| find_source(out_dir)).ok_or_else(|| {
        AppError::msg("Video gagal diunduh: yt-dlp selesai tanpa menghasilkan file.")
    })?;
    Ok(Downloaded { path, title })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_template_lines() {
        assert_eq!(
            parse_line("__CS_PROGRESS__ 512 1024 NA 1.20MiB/s"),
            Line::Progress { fraction: 0.5, speed: Some("1.20MiB/s".into()) }
        );
        // Unknown total → estimate; nothing known → 0.
        assert_eq!(
            parse_line("__CS_PROGRESS__ 300 NA 1200 NA"),
            Line::Progress { fraction: 0.25, speed: None }
        );
        assert_eq!(parse_line("__CS_PROGRESS__ 300 NA NA NA"), Line::Progress { fraction: 0.0, speed: None });
        assert_eq!(parse_line("__CS_TITLE__ Podcast #12: Tamu Spesial"), Line::Title("Podcast #12: Tamu Spesial".into()));
        assert_eq!(parse_line("__CS_FILE__ /j/source.mp4"), Line::File("/j/source.mp4".into()));
        assert_eq!(parse_line("[youtube] abc: Downloading webpage"), Line::Other);
    }

    #[test]
    fn builds_safe_arguments() {
        let cookies = Cookies { file: None, from_browser: Some("firefox".into()) };
        let a = args("https://youtu.be/x", Path::new("/j"), Some(Path::new("/usr/bin/ffmpeg")), &cookies, &[("node".into(), "/usr/bin/node".into())]);
        assert_eq!(&a[a.len() - 2..], ["--", "https://youtu.be/x"]);
        assert!(a.windows(2).any(|w| w == ["--cookies-from-browser", "firefox"]));
        assert!(a.windows(2).any(|w| w == ["--js-runtimes", "node:/usr/bin/node"]));
        assert!(a.windows(2).any(|w| w == ["--ffmpeg-location", "/usr/bin/ffmpeg"]));
        assert!(a.windows(2).any(|w| w[0] == "-o" && w[1].ends_with("source.%(ext)s")));
        let file = Cookies { file: Some("/c/cookies.txt".into()), from_browser: Some("chrome".into()) };
        let a = args("u", Path::new("/j"), None, &file, &[]);
        assert!(a.windows(2).any(|w| w == ["--cookies", "/c/cookies.txt"]));
        assert!(!a.iter().any(|x| x == "--cookies-from-browser"));
    }

    #[test]
    fn explains_common_failures() {
        let bot = "ERROR: [youtube] x: Sign in to confirm you’re not a bot.";
        assert!(explain_error(bot, false).contains("Cookies YouTube"));
        assert!(explain_error(bot, true).contains("walau cookies"));
        assert!(explain_error("ERROR: Unsupported URL: https://x", false).contains("tidak didukung"));
        assert_eq!(
            explain_error("WARNING: a\nERROR: HTTP Error 404: Not Found\n", false),
            "yt-dlp gagal mengunduh video: ERROR: HTTP Error 404: Not Found"
        );
    }

    /// `CLIPPING_YTDLP_URL=http://127.0.0.1:8765/clip.mp4 cargo test live_ytdlp -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_ytdlp() {
        let url = std::env::var("CLIPPING_YTDLP_URL").expect("CLIPPING_YTDLP_URL");
        let ytdlp = which::which("yt-dlp").expect("yt-dlp on PATH");
        let ffmpeg = which::which("ffmpeg").ok();
        let dir = tempfile::tempdir().unwrap();
        let seen = std::sync::Mutex::new(Vec::new());
        let got = download(
            &ytdlp,
            ffmpeg.as_deref(),
            &url,
            dir.path(),
            &Cookies::default(),
            &|f, speed| seen.lock().unwrap().push((f, speed.map(str::to_string))),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        let seen = seen.into_inner().unwrap();
        eprintln!("{got:?}, {} progress lines, last {:?}", seen.len(), seen.last());
        assert!(got.path.starts_with(dir.path()) && got.path.is_file());
        assert!(got.path.file_name().unwrap().to_string_lossy().starts_with("source."));
        assert!(seen.iter().any(|(f, _)| *f >= 0.99));
    }

    #[test]
    fn finds_the_finished_source() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("source.mp4.part"), vec![0; 50]).unwrap();
        assert!(find_source(dir.path()).is_none());
        std::fs::write(dir.path().join("source.f137.mp4"), vec![0; 10]).unwrap();
        std::fs::write(dir.path().join("source.mp4"), vec![0; 20]).unwrap();
        assert_eq!(find_source(dir.path()).unwrap(), dir.path().join("source.mp4"));
        remove_partials(dir.path());
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}
