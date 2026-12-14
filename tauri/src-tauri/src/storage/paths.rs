//! Where everything lives on disk.
//!
//! Layout inside the app data dir (the same folder Tauri's `app_data_dir()` returns, so the
//! `--mcp` process finds the same database without a running Tauri app):
//!
//! ```text
//! clipping_studio.db      SQLite (WAL) with jobs, clips, logs, settings
//! jobs/<job_id>/          source video, thumbnail.png, clips/, ai_input/
//! branding/logos/         watermark images
//! branding/bumpers/       intro/outro videos or images
//! models/                 whisper.cpp GGML models
//! bin/                    tools downloaded from Settings → System Doctor
//! ```

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};
use crate::models::is_valid_job_id;

/// Must match `identifier` in tauri.conf.json.
pub const APP_IDENTIFIER: &str = "com.clippingstudio.desktop";
pub const DB_FILE: &str = "clipping_studio.db";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub jobs_dir: PathBuf,
    pub branding_dir: PathBuf,
    pub models_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub db_path: PathBuf,
}

impl AppPaths {
    /// Create the folder layout under `data_dir`.
    pub fn new(data_dir: PathBuf) -> AppResult<AppPaths> {
        let paths = AppPaths {
            jobs_dir: data_dir.join("jobs"),
            branding_dir: data_dir.join("branding"),
            models_dir: data_dir.join("models"),
            bin_dir: data_dir.join("bin"),
            db_path: data_dir.join(DB_FILE),
            data_dir,
        };
        for dir in [
            &paths.data_dir,
            &paths.jobs_dir,
            &paths.models_dir,
            &paths.bin_dir,
            &paths.branding_dir.join("logos"),
            &paths.branding_dir.join("bumpers"),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(paths)
    }

    /// Data dir used when no Tauri `AppHandle` exists (the `--mcp` stdio server).
    /// `CLIPPING_STUDIO_DATA_DIR` overrides it for tests and portable installs.
    pub fn default_data_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("CLIPPING_STUDIO_DATA_DIR") {
            return PathBuf::from(dir);
        }
        AppPaths::standard_data_dir()
    }

    /// The data dir without overrides: the one Tauri's `app_data_dir()` returns.
    pub fn standard_data_dir() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".local/share"))
            .join(APP_IDENTIFIER)
    }

    /// Folder of one job. Rejects ids that could escape `jobs/`.
    pub fn job_dir(&self, job_id: &str) -> AppResult<PathBuf> {
        if !is_valid_job_id(job_id) {
            return Err(AppError::Invalid(format!("Job ID tidak valid: {job_id}")));
        }
        Ok(self.jobs_dir.join(job_id))
    }

    /// Resolve a path stored relative to a job folder (`clips/clip_ab12.mp4`), refusing `..`.
    pub fn job_file(&self, job_id: &str, relative: &str) -> AppResult<PathBuf> {
        let base = self.job_dir(job_id)?;
        let rel = Path::new(relative);
        if rel.is_absolute()
            || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(AppError::Invalid(format!("Path tidak valid: {relative}")));
        }
        Ok(base.join(rel))
    }

    pub fn logos_dir(&self) -> PathBuf {
        self.branding_dir.join("logos")
    }

    pub fn bumpers_dir(&self) -> PathBuf {
        self.branding_dir.join("bumpers")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_layout_and_guards_job_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(tmp.path().join("data")).unwrap();
        assert!(paths.jobs_dir.is_dir());
        assert!(paths.logos_dir().is_dir());
        assert!(paths.job_dir("20260101-000000-abcdef").is_ok());
        assert!(paths.job_dir("../x").is_err());
        assert!(paths.job_file("20260101-000000-abcdef", "clips/a.mp4").is_ok());
        assert!(paths.job_file("20260101-000000-abcdef", "../b").is_err());
        assert!(paths.job_file("20260101-000000-abcdef", "/etc/passwd").is_err());
    }
}
