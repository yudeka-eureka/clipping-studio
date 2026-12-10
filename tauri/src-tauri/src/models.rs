//! Data shapes shared by storage, the pipeline, and the frontend.
//!
//! Field names mirror the web backend's `job.json` (see `frontend/src/lib/api.ts`), so the same
//! React components render jobs coming from FastAPI or from this Rust core.

use serde::{Deserialize, Serialize};

use crate::media::languages;

/// Output aspect ratios and their render size. `None` keeps the source ratio.
pub const ASPECTS: &[(&str, Option<(u32, u32)>)] = &[
    ("9:16", Some((1080, 1920))),
    ("1:1", Some((1080, 1080))),
    ("4:5", Some((1080, 1350))),
    ("16:9", Some((1920, 1080))),
    ("original", None),
];

pub const LAYOUTS: &[&str] = &["face", "crop", "blur"];

pub fn aspect_size(aspect: &str) -> Option<(u32, u32)> {
    ASPECTS.iter().find(|(name, _)| *name == aspect).and_then(|(_, size)| *size)
}

pub fn is_known_aspect(aspect: &str) -> bool {
    ASPECTS.iter().any(|(name, _)| *name == aspect)
}

/// Job lifecycle. Stored as lowercase strings so older rows and the web client agree.
pub mod status {
    pub const QUEUED: &str = "queued";
    pub const PREPARING: &str = "preparing";
    pub const DOWNLOADING: &str = "downloading";
    pub const TRANSCRIBING: &str = "transcribing";
    pub const ANALYZING: &str = "analyzing";
    /// Context is staged; waiting for a GUI agent to call `submit_clip_analysis` over MCP.
    pub const AWAITING_MCP: &str = "awaiting_mcp";
    pub const RENDERING: &str = "rendering";
    pub const DONE: &str = "done";
    pub const ERROR: &str = "error";

    pub fn is_finished(status: &str) -> bool {
        status == DONE || status == ERROR
    }
}

pub mod clip_status {
    pub const PENDING: &str = "pending";
    pub const QUEUED: &str = "queued";
    pub const RENDERING: &str = "rendering";
    pub const READY: &str = "ready";
    pub const ERROR: &str = "error";

    pub fn is_busy(status: &str) -> bool {
        status == QUEUED || status == RENDERING
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SourceType {
    Upload,
    Url,
}

impl SourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceType::Upload => "upload",
            SourceType::Url => "url",
        }
    }

    pub fn parse(value: &str) -> SourceType {
        if value == "url" {
            SourceType::Url
        } else {
            SourceType::Upload
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Meta {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Caption {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// One spoken word with absolute timestamps (seconds from the start of the source video).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub word: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogEntry {
    pub t: f64,
    pub line: String,
}

/// Per-job processing options. Unknown/missing fields fall back to the web defaults.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct JobOptions {
    pub num_clips: u32,
    pub min_len: u32,
    pub max_len: u32,
    pub aspect: String,
    pub layout: String,
    pub subtitles: bool,
    pub remove_silence: bool,
    pub show_title: bool,
    /// `None` = library default, `Some("")` = none for this project, else an asset id.
    pub logo_id: Option<String>,
    pub intro_id: Option<String>,
    pub outro_id: Option<String>,
    /// Buffer targets chosen before rendering: `"accountId:channelId"`.
    pub channels: Vec<String>,
    pub instructions: String,
    pub retention_hours: Option<u32>,
    /// Installed agent that picks the clips (`agy`, `claude`, `codex`, `gemini`, or `mcp`).
    pub agent: Option<String>,
    pub model: Option<String>,
    /// `video` (send a proxy to video-capable agents) or `keyframes` (transcript + frames only).
    pub analysis_mode: Option<String>,
    /// Spoken language for whisper (`auto` or a code). `None` (projects made before this
    /// option existed) means the app setting.
    pub language: Option<String>,
    /// Subtitle language: `Some("")` = the spoken language, `None` = the app setting.
    pub subtitle_language: Option<String>,
}

impl Default for JobOptions {
    fn default() -> Self {
        JobOptions {
            num_clips: 3,
            min_len: 30,
            max_len: 90,
            aspect: "9:16".into(),
            layout: "face".into(),
            subtitles: true,
            remove_silence: true,
            show_title: true,
            logo_id: None,
            intro_id: None,
            outro_id: None,
            channels: Vec::new(),
            instructions: String::new(),
            retention_hours: None,
            agent: None,
            model: None,
            analysis_mode: None,
            language: None,
            subtitle_language: None,
        }
    }
}

impl JobOptions {
    /// Spoken language for whisper: this project's choice, else `fallback` (the app setting).
    pub fn spoken_language(&self, fallback: &str) -> String {
        self.language.clone().unwrap_or_else(|| fallback.to_string())
    }

    /// Subtitle language (`""` = the spoken language): this project's choice, else `fallback`.
    pub fn subtitle_language(&self, fallback: &str) -> String {
        self.subtitle_language.clone().unwrap_or_else(|| fallback.to_string())
    }

    /// Clamp user input the same way the web backend does (`main.py::create_job`).
    pub fn normalized(mut self) -> JobOptions {
        self.num_clips = self.num_clips.clamp(1, 15);
        self.min_len = self.min_len.max(5);
        self.max_len = self.max_len.max(10).max(self.min_len + 5);
        if !is_known_aspect(&self.aspect) {
            self.aspect = "9:16".into();
        }
        if !LAYOUTS.contains(&self.layout.as_str()) {
            self.layout = "face".into();
        }
        self.channels.truncate(20);
        if self.instructions.chars().count() > 1000 {
            self.instructions = self.instructions.chars().take(1000).collect();
        }
        if let Some(mode) = &self.analysis_mode {
            if mode != "video" && mode != "keyframes" {
                self.analysis_mode = None;
            }
        }
        // Unknown codes fall back to the app setting rather than failing the project.
        if self.language.as_deref().is_some_and(|l| !languages::is_spoken(l) || l.is_empty()) {
            self.language = None;
        }
        if self.subtitle_language.as_deref().is_some_and(|l| !l.is_empty() && (l == "auto" || !languages::is_spoken(l))) {
            self.subtitle_language = None;
        }
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Clip {
    pub id: String,
    pub title: String,
    pub start: f64,
    pub end: f64,
    pub hook: String,
    pub reason: String,
    pub score: Option<i64>,
    pub hashtags: Vec<String>,
    pub captions: Vec<Caption>,
    pub ai_captions: Vec<Caption>,
    pub status: String,
    pub progress: f64,
    pub error: Option<String>,
    pub stage: Option<String>,
    pub file: Option<String>,
    pub srt: Option<String>,
    pub vtt: Option<String>,
    pub duration_out: Option<f64>,
    pub version: i64,
    /// Latest Buffer publish attempt (`status`, `progress`, `results[]`, ...).
    pub publish: Option<serde_json::Value>,
    /// Public URL of the current clip version on Cloudinary / R2.
    pub hosted: Option<serde_json::Value>,
}

impl Default for Clip {
    fn default() -> Self {
        Clip {
            id: String::new(),
            title: String::new(),
            start: 0.0,
            end: 0.0,
            hook: String::new(),
            reason: String::new(),
            score: None,
            hashtags: Vec::new(),
            captions: Vec::new(),
            ai_captions: Vec::new(),
            status: clip_status::PENDING.into(),
            progress: 0.0,
            error: None,
            stage: None,
            file: None,
            srt: None,
            vtt: None,
            duration_out: None,
            version: 0,
            publish: None,
            hosted: None,
        }
    }
}

impl Clip {
    pub fn new(start: f64, end: f64, title: impl Into<String>) -> Clip {
        Clip {
            id: short_id(),
            title: title.into(),
            start,
            end,
            status: clip_status::QUEUED.into(),
            stage: Some("Menunggu antrean...".into()),
            ..Clip::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageRecord {
    pub id: String,
    pub job_id: Option<String>,
    pub agent_id: String,
    pub model: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub estimated_cost_usd: Option<f64>,
    /// `cli_session` (covered by the user's own CLI subscription) or `metered`.
    pub billing: String,
    pub created_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub source_type: SourceType,
    pub source_url: Option<String>,
    /// Source file name inside the job folder (`source.mp4`).
    pub source: Option<String>,
    /// Cover image inside the job folder (`thumbnail.png`).
    pub thumbnail: Option<String>,
    pub status: String,
    pub stage: Option<String>,
    pub progress: f64,
    pub error: Option<String>,
    pub meta: Option<Meta>,
    pub summary: Option<String>,
    pub options: JobOptions,
    pub clips: Vec<Clip>,
    pub logs: Vec<LogEntry>,
    pub usage: Vec<UsageRecord>,
    pub created_at: f64,
    pub updated_at: f64,
    pub retention_hours: Option<u32>,
    pub is_pinned: bool,
    pub ai_agent_id: Option<String>,
    pub ai_model: Option<String>,
    pub requeued_count: i64,
}

impl Job {
    pub fn clip(&self, clip_id: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == clip_id)
    }

    pub fn clip_mut(&mut self, clip_id: &str) -> Option<&mut Clip> {
        self.clips.iter_mut().find(|c| c.id == clip_id)
    }

    pub fn has_busy_clips(&self) -> bool {
        self.clips.iter().any(|c| clip_status::is_busy(&c.status))
    }
}

/// 8 hex characters, like the web backend's `uuid4().hex[:8]`.
pub fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

/// `YYYYMMDD-HHMMSS-xxxxxx`, sortable and identical in shape to web job ids.
pub fn new_job_id() -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let rand = &uuid::Uuid::new_v4().simple().to_string()[..6];
    format!("{stamp}-{rand}")
}

/// Job ids become folder names, so only allow the characters our generator produces.
pub fn is_valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_clamped_like_the_web_backend() {
        let opts = JobOptions {
            num_clips: 99,
            min_len: 1,
            max_len: 3,
            aspect: "3:2".into(),
            layout: "zoom".into(),
            instructions: "x".repeat(1500),
            analysis_mode: Some("audio".into()),
            ..JobOptions::default()
        }
        .normalized();
        assert_eq!(opts.num_clips, 15);
        assert_eq!(opts.min_len, 5);
        assert_eq!(opts.max_len, 10);
        assert_eq!(opts.aspect, "9:16");
        assert_eq!(opts.layout, "face");
        assert_eq!(opts.instructions.chars().count(), 1000);
        assert_eq!(opts.analysis_mode, None);
    }

    #[test]
    fn max_len_keeps_a_five_second_window_above_min_len() {
        let opts = JobOptions { min_len: 60, max_len: 40, ..JobOptions::default() }.normalized();
        assert_eq!(opts.max_len, 65);
    }

    #[test]
    fn job_ids_are_folder_safe() {
        let id = new_job_id();
        assert!(is_valid_job_id(&id), "{id}");
        assert!(!is_valid_job_id("../etc"));
        assert!(!is_valid_job_id("a/b"));
        assert!(!is_valid_job_id(""));
    }

    #[test]
    fn options_deserialize_with_defaults() {
        let opts: JobOptions = serde_json::from_str(r#"{"num_clips": 5, "logo_id": ""}"#).unwrap();
        assert_eq!(opts.num_clips, 5);
        assert_eq!(opts.aspect, "9:16");
        assert_eq!(opts.logo_id.as_deref(), Some(""));
        assert_eq!(opts.intro_id, None);
    }
}
