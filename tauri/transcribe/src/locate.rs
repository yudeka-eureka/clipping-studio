//! Finding whisper-cli, ffmpeg and the model, in the same places the desktop app uses.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

/// The desktop app's identifier: its data folder holds the downloaded models and tools.
const APP_ID: &str = "com.clippingstudio.desktop";

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn is_file(path: &Path) -> bool {
    path.metadata().map(|m| m.is_file()).unwrap_or(false)
}

pub fn which(name: &str) -> Option<PathBuf> {
    let file = exe(name);
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(&file)).find(|p| is_file(p))
}

fn env_file(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| is_file(p))
}

/// The app's data folder: `CLIPPING_STUDIO_DATA_DIR`, else the OS data folder + app id.
pub fn app_data_dir() -> Option<PathBuf> {
    std::env::var_os("CLIPPING_STUDIO_DATA_DIR").map(PathBuf::from).or_else(|| dirs::data_dir().map(|d| d.join(APP_ID)))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// `--whisper`, `CLIPPING_STUDIO_WHISPER_CLI`, the sidecar installed next to this program,
/// the app's downloaded copy, then `PATH`.
pub fn whisper(arg: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = arg {
        if is_file(path) {
            return Ok(path.to_path_buf());
        }
        bail!("--whisper {}: file not found", path.display());
    }
    let found = env_file("CLIPPING_STUDIO_WHISPER_CLI")
        .or_else(|| exe_dir().map(|d| d.join(exe("clipping-whisper"))).filter(|p| is_file(p)))
        .or_else(|| app_data_dir().map(|d| d.join("bin").join(exe("whisper-cli"))).filter(|p| is_file(p)))
        .or_else(|| ["whisper-cli", "whisper-cpp", "whisper.cpp"].into_iter().find_map(which));
    match found {
        Some(path) => Ok(path),
        None => bail!(
            "whisper-cli not found. Install Clipping Studio (it ships one), put whisper.cpp's whisper-cli on PATH, \
             or pass --whisper /path/to/whisper-cli"
        ),
    }
}

/// `--ffmpeg`, `CLIPPING_STUDIO_FFMPEG`, then `PATH`. `None` is fine for files whisper-cli
/// decodes itself.
pub fn ffmpeg(arg: Option<&Path>) -> Result<Option<PathBuf>> {
    if let Some(path) = arg {
        if is_file(path) {
            return Ok(Some(path.to_path_buf()));
        }
        bail!("--ffmpeg {}: file not found", path.display());
    }
    Ok(env_file("CLIPPING_STUDIO_FFMPEG").or_else(|| which("ffmpeg")))
}

/// Audio whisper-cli can read without ffmpeg.
pub fn whisper_reads(input: &Path) -> bool {
    matches!(
        input.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("wav" | "mp3" | "flac" | "ogg")
    )
}

/// A path to a GGML model, or a name (`small`, `medium`, `large-v3-turbo`, `base`…) looked up as
/// `ggml-<name>.bin` in the app's model folder.
pub fn model(arg: &str) -> Result<PathBuf> {
    let path = Path::new(arg);
    if is_file(path) {
        return Ok(path.to_path_buf());
    }
    let looks_like_path = arg.contains('/') || arg.contains('\\') || arg.ends_with(".bin");
    if !looks_like_path {
        if let Some(dir) = app_data_dir().map(|d| d.join("models")) {
            let candidate = dir.join(format!("ggml-{arg}.bin"));
            if is_file(&candidate) {
                return Ok(candidate);
            }
            bail!(
                "model \"{arg}\" is not downloaded ({} missing). Download it in Clipping Studio \
                 (Settings → Transcription model), or pass -m /path/to/ggml-{arg}.bin",
                candidate.display()
            );
        }
    }
    bail!("model file not found: {arg}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_models_by_name_or_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ggml-tiny.bin");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(model(file.to_str().unwrap()).unwrap(), file);
        assert!(model("/no/such/ggml.bin").unwrap_err().to_string().contains("not found"));
        assert!(whisper_reads(Path::new("a.FLAC")) && !whisper_reads(Path::new("a.mp4")));
    }
}
