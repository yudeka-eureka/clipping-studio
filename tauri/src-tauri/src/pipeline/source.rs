//! Local source files: validation and import into the job folder.
//!
//! The desktop app receives a path (file dialog or drag-drop), not an upload. The file is
//! hard-linked into `jobs/<id>/source.<ext>` when source and data dir share a filesystem (instant,
//! no extra disk), otherwise copied in chunks with progress and cancellation.

use std::path::{Path, PathBuf};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{AppError, AppResult};
use crate::models::status;
use crate::state::AppState;

/// Same list as the web backend (`security.ALLOWED_VIDEO_EXTENSIONS`).
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv"];

const COPY_CHUNK: usize = 8 * 1024 * 1024;

pub fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase())
}

/// Port of `security.detect_video_mime`: recognise MP4/MOV/WebM/MKV containers by magic bytes.
pub fn sniff_container(header: &[u8]) -> Option<&'static str> {
    if header.len() < 8 {
        return None;
    }
    if header.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        let sample = &header[..header.len().min(128)];
        let has = |needle: &[u8]| sample.windows(needle.len()).any(|w| w == needle);
        return Some(if has(b"matroska") { "video/x-matroska" } else { "video/webm" });
    }
    let box_type = &header[4..8];
    if box_type == b"ftyp" {
        let brand = header.get(8..12).unwrap_or(&[]);
        return Some(if brand == b"qt  " { "video/quicktime" } else { "video/mp4" });
    }
    if [b"moov", b"wide", b"mdat", b"free", b"skip"].iter().any(|t| box_type == *t) {
        return Some("video/quicktime");
    }
    None
}

/// Check a user-picked file before a job is created for it. Returns its display name.
pub fn validate_local(path: &Path) -> AppResult<String> {
    let ext = extension(path).unwrap_or_default();
    if !VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(AppError::Invalid(format!(
            "Format file '.{}' tidak didukung. Gunakan MP4, MOV, M4V, WebM, atau MKV.",
            if ext.is_empty() { "?" } else { &ext }
        )));
    }
    let meta = std::fs::metadata(path)
        .map_err(|_| AppError::Invalid("File video tidak ditemukan atau tidak bisa dibaca.".into()))?;
    if !meta.is_file() {
        return Err(AppError::Invalid("Pilih sebuah file video, bukan folder.".into()));
    }
    if meta.len() == 0 {
        return Err(AppError::Invalid("Berkas video kosong.".into()));
    }
    let mut header = [0u8; 128];
    let read = {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        file.read(&mut header)?
    };
    if sniff_container(&header[..read]).is_none() {
        return Err(AppError::Invalid(
            "Berkas bukan video yang valid. Hanya MP4, WebM, QuickTime (MOV), dan Matroska (MKV) yang didukung."
                .into(),
        ));
    }
    Ok(path.file_name().and_then(|n| n.to_str()).unwrap_or("video").to_string())
}

/// The job's source file, if it was imported already.
pub fn existing_source(state: &AppState, job_id: &str) -> Option<PathBuf> {
    let dir = state.paths.job_dir(job_id).ok()?;
    VIDEO_EXTENSIONS.iter().map(|ext| dir.join(format!("source.{ext}"))).find(|p| p.is_file())
}

/// Link or copy `src` into the job folder and record it on the job.
pub async fn import_local(state: &AppState, job_id: &str, src: &Path) -> AppResult<PathBuf> {
    let ext = extension(src).unwrap_or_else(|| "mp4".into());
    let file_name = format!("source.{ext}");
    let dest = state.paths.job_file(job_id, &file_name)?;
    let partial = dest.with_extension(format!("{ext}.part"));

    state.store.update(job_id, |job| {
        job.status = status::PREPARING.into();
        job.stage = Some("Menyiapkan video…".into());
        Ok(())
    })?;

    if dest.is_file() {
        // Retried before the pipeline got further: keep what is there.
    } else if std::fs::hard_link(src, &dest).is_ok() {
        state.store.log(job_id, "Video sumber ditautkan ke folder proyek.");
    } else {
        state.store.log(job_id, "Menyalin video sumber ke folder proyek…");
        if let Err(err) = copy_with_progress(state, job_id, src, &partial).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(err);
        }
        tokio::fs::rename(&partial, &dest).await?;
    }

    state.store.update(job_id, |job| {
        job.source = Some(file_name.clone());
        Ok(())
    })?;
    Ok(dest)
}

async fn copy_with_progress(state: &AppState, job_id: &str, src: &Path, dest: &Path) -> AppResult<()> {
    let total = tokio::fs::metadata(src).await?.len().max(1);
    let mut reader = tokio::fs::File::open(src).await?;
    let mut writer = tokio::fs::File::create(dest).await?;
    let mut buf = vec![0u8; COPY_CHUNK];
    let mut copied: u64 = 0;
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n]).await?;
        copied += n as u64;
        state.store.progress(job_id, None, copied as f64 / total as f64, Some("Menyalin video…"));
    }
    writer.flush().await?;
    writer.sync_all().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_header() -> Vec<u8> {
        let mut h = vec![0, 0, 0, 0x20];
        h.extend_from_slice(b"ftypisom");
        h.resize(64, 0);
        h
    }

    #[test]
    fn sniffs_common_containers() {
        assert_eq!(sniff_container(&mp4_header()), Some("video/mp4"));
        let mut mov = vec![0, 0, 0, 0x14];
        mov.extend_from_slice(b"ftypqt  ");
        assert_eq!(sniff_container(&mov), Some("video/quicktime"));
        let mut mkv = vec![0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0];
        mkv.extend_from_slice(b"....matroska");
        assert_eq!(sniff_container(&mkv), Some("video/x-matroska"));
        assert_eq!(sniff_container(b"<!DOCTYPE html><html>"), None);
        assert_eq!(sniff_container(b"abc"), None);
    }

    #[test]
    fn validates_extension_content_and_emptiness() {
        let tmp = tempfile::tempdir().unwrap();
        let good = tmp.path().join("Talk Show.MP4");
        std::fs::write(&good, mp4_header()).unwrap();
        assert_eq!(validate_local(&good).unwrap(), "Talk Show.MP4");

        let fake = tmp.path().join("fake.mp4");
        std::fs::write(&fake, b"this is not a video at all").unwrap();
        assert!(matches!(validate_local(&fake), Err(AppError::Invalid(_))));

        let wrong_ext = tmp.path().join("notes.txt");
        std::fs::write(&wrong_ext, mp4_header()).unwrap();
        assert!(validate_local(&wrong_ext).unwrap_err().to_string().contains(".txt"));

        let empty = tmp.path().join("empty.mp4");
        std::fs::write(&empty, b"").unwrap();
        assert!(validate_local(&empty).unwrap_err().to_string().contains("kosong"));

        assert!(validate_local(&tmp.path().join("missing.mp4")).is_err());
    }
}
