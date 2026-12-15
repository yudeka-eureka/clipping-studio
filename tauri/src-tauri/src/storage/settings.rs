//! Typed view over the `app_settings` key/value table. Each field is stored as its own row so
//! adding a field never needs a schema migration.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppResult;
use crate::storage::sqlite::Db;

pub const WHISPER_MODELS: &[(&str, &str)] = &[
    ("small", "Cepat, akurasi cukup (~490 MB)"),
    ("medium", "Seimbang (~1,5 GB)"),
    ("large-v3-turbo", "Paling akurat, lebih lambat (~1,6 GB)"),
];
pub use crate::media::languages::SPOKEN_LANGUAGES as WHISPER_LANGUAGES;
/// Browsers yt-dlp can read cookies from (`--cookies-from-browser`).
pub const COOKIE_BROWSERS: &[&str] = &["firefox", "chrome", "chromium", "brave", "edge", "opera", "vivaldi", "safari"];

/// The Clipping Studio server (accounts, install heartbeat). Its nginx forwards `/api/*` to the
/// backend. Not a setting: users never type it.
const SERVER_URL: &str = "http://43.173.20.240:18080";

/// The account server: `CLIPPING_VPS_URL` at build time replaces the built-in address; debug
/// builds also read `CLIPPING_STUDIO_SERVER_URL` at run time, for a local backend.
pub fn server_url() -> String {
    let runtime = if cfg!(debug_assertions) { std::env::var("CLIPPING_STUDIO_SERVER_URL").ok() } else { None };
    let url = runtime
        .filter(|u| !u.trim().is_empty())
        .or_else(|| option_env!("CLIPPING_VPS_URL").filter(|u| !u.trim().is_empty()).map(str::to_string))
        .unwrap_or_else(|| SERVER_URL.to_string());
    url.trim().trim_end_matches('/').to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    /// Agent used when a job does not name one: `agy`, `claude`, `codex`, `gemini`, or `mcp`.
    pub default_agent: Option<String>,
    /// Model override per agent id.
    pub agent_models: BTreeMap<String, String>,
    /// `video` sends a 360p proxy to video-capable agents; `keyframes` sends transcript + frames.
    pub analysis_mode: String,
    pub whisper_model: String,
    pub whisper_language: String,
    /// Subtitle language: empty = the spoken language. English comes from whisper's own
    /// translation; any other language is translated line by line by the AI agent.
    pub subtitle_language: String,
    pub max_concurrent_jobs: u32,
    pub max_concurrent_renders: u32,
    pub execution_timeout_minutes: u32,
    pub ai_timeout_minutes: u32,
    /// 0 keeps projects until the user deletes them.
    pub job_retention_hours: u32,
    /// Off by default: copy-prompt / paste-JSON export for web chat surfaces.
    pub manual_prompt_pack: bool,
    pub telemetry_enabled: bool,
    /// `cloudinary`, `r2`, or empty. Credentials themselves live in the keychain.
    pub media_host: String,
    /// Non-secret media host fields (cloud name, R2 account id, bucket, public URL).
    pub media_config: BTreeMap<String, String>,
    pub default_logo: Option<String>,
    pub default_intro: Option<String>,
    pub default_outro: Option<String>,
    pub ytdlp_cookies_file: Option<String>,
    pub ytdlp_cookies_from_browser: Option<String>,
    pub last_agent_scan: Option<f64>,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            default_agent: None,
            agent_models: BTreeMap::new(),
            analysis_mode: "video".into(),
            whisper_model: "small".into(),
            whisper_language: "auto".into(),
            subtitle_language: String::new(),
            max_concurrent_jobs: 1,
            max_concurrent_renders: 1,
            execution_timeout_minutes: 60,
            ai_timeout_minutes: 20,
            job_retention_hours: 0,
            manual_prompt_pack: false,
            telemetry_enabled: true,
            media_host: String::new(),
            media_config: BTreeMap::new(),
            default_logo: None,
            default_intro: None,
            default_outro: None,
            ytdlp_cookies_file: None,
            ytdlp_cookies_from_browser: None,
            last_agent_scan: None,
        }
    }
}

impl AppSettings {
    pub fn load(db: &Db) -> AppResult<AppSettings> {
        let stored = db.all_settings()?;
        let mut base = serde_json::to_value(AppSettings::default())?;
        if let Value::Object(map) = &mut base {
            for (key, value) in stored {
                if map.contains_key(&key) {
                    map.insert(key, value);
                }
            }
        }
        // A corrupt row falls back to defaults instead of locking the user out of settings.
        Ok(serde_json::from_value(base).unwrap_or_default())
    }

    pub fn save(&self, db: &Db) -> AppResult<()> {
        if let Value::Object(map) = serde_json::to_value(self.clone().sanitized())? {
            for (key, value) in map {
                db.set_setting(&key, &value)?;
            }
        }
        Ok(())
    }

    /// Apply a partial JSON patch from the frontend (only known keys), then validate.
    pub fn patched(&self, patch: &Value) -> AppResult<AppSettings> {
        let mut current = serde_json::to_value(self)?;
        if let (Value::Object(cur), Value::Object(p)) = (&mut current, patch) {
            for (key, value) in p {
                if cur.contains_key(key) {
                    cur.insert(key.clone(), value.clone());
                }
            }
        }
        let next: AppSettings = serde_json::from_value(current)
            .map_err(|e| crate::error::AppError::Invalid(format!("Pengaturan tidak valid: {e}")))?;
        Ok(next.sanitized())
    }

    pub fn sanitized(mut self) -> AppSettings {
        if !WHISPER_MODELS.iter().any(|(m, _)| *m == self.whisper_model) {
            self.whisper_model = "small".into();
        }
        if !WHISPER_LANGUAGES.iter().any(|(l, _)| *l == self.whisper_language) {
            self.whisper_language = "auto".into();
        }
        if !crate::media::languages::subtitle_languages().iter().any(|(l, _)| *l == self.subtitle_language) {
            self.subtitle_language.clear();
        }
        if self.analysis_mode != "video" && self.analysis_mode != "keyframes" {
            self.analysis_mode = "video".into();
        }
        self.max_concurrent_jobs = self.max_concurrent_jobs.clamp(1, 4);
        self.max_concurrent_renders = self.max_concurrent_renders.clamp(1, 8);
        self.execution_timeout_minutes = self.execution_timeout_minutes.clamp(5, 24 * 60);
        self.ai_timeout_minutes = self.ai_timeout_minutes.clamp(1, 6 * 60);
        if self.media_host != "cloudinary" && self.media_host != "r2" {
            self.media_host.clear();
        }
        self.ytdlp_cookies_from_browser =
            self.ytdlp_cookies_from_browser.filter(|b| COOKIE_BROWSERS.contains(&b.as_str()));
        self.ytdlp_cookies_file = self.ytdlp_cookies_file.filter(|f| !f.trim().is_empty());
        self
    }

    pub fn model_for(&self, agent: &str) -> Option<String> {
        self.agent_models.get(agent).filter(|m| !m.trim().is_empty()).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_when_empty_and_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let loaded = AppSettings::load(&db).unwrap();
        assert_eq!(loaded, AppSettings::default());
        let mut s = loaded.clone();
        s.default_agent = Some("claude".into());
        s.agent_models.insert("claude".into(), "sonnet".into());
        s.save(&db).unwrap();
        let again = AppSettings::load(&db).unwrap();
        assert_eq!(again.default_agent.as_deref(), Some("claude"));
        assert_eq!(again.model_for("claude").as_deref(), Some("sonnet"));
    }

    #[test]
    fn patch_ignores_unknown_keys_and_sanitizes() {
        let s = AppSettings::default()
            .patched(&json!({
                "whisper_model": "tiny",
                "max_concurrent_jobs": 50,
                "vps_url": "43.173.20.240:18080",
                "not_a_setting": true,
                "manual_prompt_pack": true
            }))
            .unwrap();
        assert_eq!(s.whisper_model, "small");
        assert_eq!(s.max_concurrent_jobs, 4);
        assert!(!serde_json::to_value(&s).unwrap().as_object().unwrap().contains_key("vps_url"), "the server is not a setting");
        assert!(s.manual_prompt_pack);
    }

    #[test]
    fn the_built_in_server_is_a_full_url() {
        let url = reqwest::Url::parse(&server_url()).expect("parses without a base");
        assert!(matches!(url.scheme(), "http" | "https"));
        assert!(url.host_str().is_some_and(|h| !h.is_empty()));
        assert!(!server_url().ends_with('/'));
    }

    #[test]
    fn an_old_stored_server_address_is_ignored() {
        let db = Db::open_in_memory().unwrap();
        db.set_setting("vps_url", &json!("43.173.20.240:18080")).unwrap();
        assert_eq!(AppSettings::load(&db).unwrap(), AppSettings::default());
    }

    #[test]
    fn patch_with_wrong_type_is_rejected() {
        assert!(AppSettings::default().patched(&json!({ "max_concurrent_jobs": "many" })).is_err());
    }
}
