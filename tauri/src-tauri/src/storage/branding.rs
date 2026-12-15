//! Logos and intro/outro bumpers for rendering (lookup side of `backend/app/branding.py`).
//!
//! Rows live in `branding_assets`; files in `branding/logos` and `branding/bumpers`.
//! A project option of `None` means "library default", `Some("")` means "none for this project",
//! and an id that no longer exists falls back to the default.

use std::path::PathBuf;

use rusqlite::{params, OptionalExtension};
use serde_json::Value;

use crate::error::AppResult;
use crate::media::ffmpeg::{BumperSpec, LogoSpec};
use crate::storage::paths::AppPaths;
use crate::storage::sqlite::Db;

pub const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp"];
pub const VIDEO_EXT: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Logo,
    Intro,
    Outro,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Logo => "logo",
            Kind::Intro => "intro",
            Kind::Outro => "outro",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub id: String,
    pub path: PathBuf,
    pub config: Value,
}

fn row(db: &Db, kind: &Kind, id: Option<&str>) -> AppResult<Option<(String, String, String)>> {
    db.with(|c| {
        let found = match id {
            Some(id) => c
                .query_row(
                    "SELECT id, file_path, config_json FROM branding_assets WHERE kind = ?1 AND id = ?2",
                    params![kind.as_str(), id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?,
            None => c
                .query_row(
                    "SELECT id, file_path, config_json FROM branding_assets WHERE kind = ?1 AND is_default = 1 \
                     ORDER BY created_at LIMIT 1",
                    params![kind.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?,
        };
        Ok(found)
    })
}

/// The asset a project uses, if any. `default_id` is the Settings default for that kind.
pub fn resolve(db: &Db, paths: &AppPaths, kind: Kind, requested: Option<&str>, default_id: Option<&str>) -> AppResult<Option<Asset>> {
    if requested == Some("") {
        return Ok(None);
    }
    let mut found = match requested.or(default_id) {
        Some(id) => row(db, &kind, Some(id))?,
        None => None,
    };
    if found.is_none() {
        found = match default_id.filter(|d| Some(*d) != requested) {
            Some(id) => row(db, &kind, Some(id))?,
            None => None,
        }
        .or(row(db, &kind, None)?);
    }
    let Some((id, file, config)) = found else { return Ok(None) };
    let dir = if kind == Kind::Logo { paths.logos_dir() } else { paths.bumpers_dir() };
    let path = if PathBuf::from(&file).is_absolute() { PathBuf::from(&file) } else { dir.join(&file) };
    if !path.is_file() {
        return Ok(None);
    }
    Ok(Some(Asset { id, path, config: serde_json::from_str(&config).unwrap_or(Value::Null) }))
}

pub fn logo_spec(asset: &Asset) -> LogoSpec {
    let c = &asset.config;
    LogoSpec {
        path: asset.path.clone(),
        size: c["size"].as_f64().unwrap_or(12.0).clamp(2.0, 60.0),
        margin: c["margin"].as_f64().unwrap_or(5.0).clamp(0.0, 30.0),
        position: c["position"].as_str().unwrap_or("bottom-right").to_string(),
        opacity: c["opacity"].as_f64().unwrap_or(0.85).clamp(0.05, 1.0),
    }
}

pub fn is_video(path: &std::path::Path) -> bool {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| VIDEO_EXT.contains(&e.as_str()))
}

/// Bumper spec before probing: video bumpers get their real duration/audio from ffprobe.
pub fn bumper_spec(asset: &Asset) -> BumperSpec {
    let c = &asset.config;
    BumperSpec {
        path: asset.path.clone(),
        is_video: is_video(&asset.path),
        duration: c["duration"].as_f64().unwrap_or(2.5).clamp(0.5, 30.0),
        keep_audio: c["keep_audio"].as_bool().unwrap_or(true),
        has_audio: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(db: &Db, id: &str, kind: &str, file: &str, default: bool) {
        db.with(|c| {
            c.execute(
                "INSERT INTO branding_assets (id, kind, label, file_path, config_json, is_default, created_at) \
                 VALUES (?1, ?2, ?1, ?3, '{\"size\": 20, \"position\": \"top-left\"}', ?4, 1)",
                params![id, kind, file, default as i64],
            )?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn resolves_defaults_none_and_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(dir.path().to_path_buf()).unwrap();
        let db = Db::open_in_memory().unwrap();
        std::fs::write(paths.logos_dir().join("a.png"), b"x").unwrap();
        std::fs::write(paths.logos_dir().join("b.png"), b"x").unwrap();
        insert(&db, "a", "logo", "a.png", true);
        insert(&db, "b", "logo", "b.png", false);
        insert(&db, "gone", "logo", "missing.png", false);

        let pick = |req: Option<&str>, def: Option<&str>| resolve(&db, &paths, Kind::Logo, req, def).unwrap().map(|a| a.id);
        assert_eq!(pick(None, None).as_deref(), Some("a"));
        assert_eq!(pick(Some("b"), None).as_deref(), Some("b"));
        assert_eq!(pick(Some(""), None), None);
        assert_eq!(pick(Some("deleted"), Some("b")).as_deref(), Some("b"));
        assert_eq!(pick(Some("gone"), None), None, "file missing on disk");
        assert!(resolve(&db, &paths, Kind::Intro, None, None).unwrap().is_none());

        let spec = logo_spec(&resolve(&db, &paths, Kind::Logo, Some("b"), None).unwrap().unwrap());
        assert_eq!((spec.size, spec.position.as_str(), spec.opacity), (20.0, "top-left", 0.85));
    }
}
