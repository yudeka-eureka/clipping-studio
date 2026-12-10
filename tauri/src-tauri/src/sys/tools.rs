//! Locating the external programs the pipeline runs.
//!
//! Lookup order for each tool:
//! 1. `CLIPPING_STUDIO_<TOOL>` env var (development / power users),
//! 2. a sidecar bundled next to the app executable (Tauri `externalBin`, target triple stripped;
//!    only whisper and face tracking ship this way, under their own `clipping-*` names),
//! 3. a copy downloaded into `<app data>/bin` from Settings → System Doctor,
//! 4. the augmented system `PATH`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::sys::env_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    YtDlp,
    WhisperCli,
    Facetrack,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Ffmpeg, Tool::Ffprobe, Tool::YtDlp, Tool::WhisperCli, Tool::Facetrack];

    pub fn bin_name(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::YtDlp => "yt-dlp",
            Tool::WhisperCli => "whisper-cli",
            Tool::Facetrack => "clipping-facetrack",
        }
    }

    fn env_var(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "CLIPPING_STUDIO_FFMPEG",
            Tool::Ffprobe => "CLIPPING_STUDIO_FFPROBE",
            Tool::YtDlp => "CLIPPING_STUDIO_YTDLP",
            Tool::WhisperCli => "CLIPPING_STUDIO_WHISPER_CLI",
            Tool::Facetrack => "CLIPPING_STUDIO_FACETRACK",
        }
    }

    /// Name of the sidecar a release build puts next to the app executable. Namespaced because a
    /// Linux package installs it into `/usr/bin`, where `whisper-cli` belongs to distro packages
    /// (dpkg refuses two packages owning one file). `None` for tools the app never bundles, so a
    /// system copy that happens to share the app's folder is not reported as bundled.
    fn sidecar_name(self) -> Option<&'static str> {
        match self {
            Tool::WhisperCli => Some("clipping-whisper"),
            Tool::Facetrack => Some("clipping-facetrack"),
            Tool::Ffmpeg | Tool::Ffprobe | Tool::YtDlp => None,
        }
    }

    /// Other names the same tool ships under (Homebrew's whisper-cpp, older whisper.cpp builds).
    fn aliases(self) -> &'static [&'static str] {
        match self {
            Tool::WhisperCli => &["whisper-cpp", "whisper.cpp"],
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    Env,
    Bundled,
    Downloaded,
    System,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedTool {
    pub path: PathBuf,
    pub source: ToolSource,
}

#[derive(Debug, Clone)]
pub struct ToolResolver {
    exe_dir: Option<PathBuf>,
    bin_dir: PathBuf,
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn is_file(path: &Path) -> bool {
    path.metadata().map(|m| m.is_file()).unwrap_or(false)
}

impl ToolResolver {
    pub fn new(bin_dir: PathBuf) -> ToolResolver {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        ToolResolver { exe_dir, bin_dir }
    }

    pub fn bin_dir(&self) -> &Path {
        &self.bin_dir
    }

    pub fn resolve(&self, tool: Tool) -> Option<ResolvedTool> {
        if let Some(raw) = std::env::var_os(tool.env_var()) {
            let path = PathBuf::from(raw);
            if is_file(&path) {
                return Some(ResolvedTool { path, source: ToolSource::Env });
            }
        }
        if let (Some(dir), Some(name)) = (&self.exe_dir, tool.sidecar_name()) {
            let path = dir.join(exe_name(name));
            if is_file(&path) {
                return Some(ResolvedTool { path, source: ToolSource::Bundled });
            }
        }
        let path = self.bin_dir.join(exe_name(tool.bin_name()));
        if is_file(&path) {
            return Some(ResolvedTool { path, source: ToolSource::Downloaded });
        }
        std::iter::once(tool.bin_name())
            .chain(tool.aliases().iter().copied())
            .find_map(env_path::which)
            .map(|path| ResolvedTool { path, source: ToolSource::System })
    }

    pub fn path(&self, tool: Tool) -> Option<PathBuf> {
        self.resolve(tool).map(|r| r.path)
    }

    /// Path or a clear, actionable error for the job log.
    pub fn require(&self, tool: Tool) -> crate::error::AppResult<PathBuf> {
        self.path(tool).ok_or_else(|| {
            crate::error::AppError::msg(format!(
                "{} tidak ditemukan. Pasang lewat Pengaturan → System Doctor atau package manager OS.",
                tool.bin_name()
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_copy_is_found() {
        let tmp = tempfile::tempdir().unwrap();
        let resolver = ToolResolver { exe_dir: None, bin_dir: tmp.path().to_path_buf() };
        let fake = tmp.path().join(exe_name("clipping-facetrack"));
        std::fs::write(&fake, b"#!/bin/sh\n").unwrap();
        let found = resolver.resolve(Tool::Facetrack).unwrap();
        assert_eq!(found.path, fake);
        assert_eq!(found.source, ToolSource::Downloaded);
    }

    #[test]
    fn bundled_wins_over_downloaded() {
        let exe = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let sidecar = exe.path().join(exe_name("clipping-whisper"));
        std::fs::write(&sidecar, b"x").unwrap();
        std::fs::write(bin.path().join(exe_name("whisper-cli")), b"x").unwrap();
        let resolver = ToolResolver { exe_dir: Some(exe.path().to_path_buf()), bin_dir: bin.path().to_path_buf() };
        let found = resolver.resolve(Tool::WhisperCli).unwrap();
        assert_eq!((found.path, found.source), (sidecar, ToolSource::Bundled));
    }

    #[test]
    fn unbundled_tools_next_to_the_app_are_not_called_bundled() {
        // After a .deb install the app lives in /usr/bin, next to the distro's ffmpeg and whisper-cli.
        let exe = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        for name in ["yt-dlp", "whisper-cli"] {
            std::fs::write(exe.path().join(exe_name(name)), b"x").unwrap();
        }
        let resolver = ToolResolver { exe_dir: Some(exe.path().to_path_buf()), bin_dir: bin.path().to_path_buf() };
        for tool in [Tool::YtDlp, Tool::WhisperCli] {
            assert_ne!(resolver.resolve(tool).map(|r| r.source), Some(ToolSource::Bundled), "{tool:?}");
        }
    }
}
