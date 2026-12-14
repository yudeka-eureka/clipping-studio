//! `AppState` is created once at startup and handed to every Tauri command via `State<Arc<AppState>>`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::error::AppResult;
use crate::events::SharedEvents;
use crate::storage::jobs::JobStore;
use crate::storage::paths::AppPaths;
use crate::storage::secrets::Secrets;
use crate::storage::settings::AppSettings;
use crate::storage::sqlite::Db;
use crate::sys::tools::ToolResolver;

/// Slow-to-probe capabilities, cached after the first System Doctor run.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Capabilities {
    pub face_tracking: bool,
    pub subtitles_supported: bool,
    pub ffmpeg: bool,
}

/// Concurrency limits and per-job cancellation (the Rust side of `pipeline_lock` / `render_lock`).
pub struct PipelineRuntime {
    pub job_slots: Arc<Semaphore>,
    pub render_slots: Arc<Semaphore>,
    cancels: Mutex<HashMap<String, CancellationToken>>,
}

impl PipelineRuntime {
    pub fn new(max_jobs: u32, max_renders: u32) -> PipelineRuntime {
        PipelineRuntime {
            job_slots: Arc::new(Semaphore::new(max_jobs.max(1) as usize)),
            render_slots: Arc::new(Semaphore::new(max_renders.max(1) as usize)),
            cancels: Mutex::new(HashMap::new()),
        }
    }

    /// The job's cancellation token, created on first use.
    pub fn token(&self, job_id: &str) -> CancellationToken {
        let mut map = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        map.entry(job_id.to_string()).or_default().clone()
    }

    /// Cancel everything running for the job; the next `token()` call starts fresh.
    pub fn cancel(&self, job_id: &str) {
        let mut map = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(token) = map.remove(job_id) {
            token.cancel();
        }
    }
}

pub struct AppState {
    pub paths: AppPaths,
    pub db: Db,
    pub store: Arc<JobStore>,
    pub secrets: Arc<Secrets>,
    pub tools: ToolResolver,
    pub events: SharedEvents,
    pub runtime: Arc<PipelineRuntime>,
    pub http: reqwest::Client,
    /// The account server (`settings::server_url()`); empty in tests, so nothing goes out.
    pub server_url: String,
    pub capabilities: RwLock<Option<Capabilities>>,
    /// Last installed-agent scan (Settings → Agen AI); `None` until the first scan.
    pub agents: RwLock<Option<crate::agents::scanner::ScanReport>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf, events: SharedEvents) -> AppResult<Arc<AppState>> {
        AppState::with_server(data_dir, events, crate::storage::settings::server_url())
    }

    pub fn with_server(data_dir: PathBuf, events: SharedEvents, server_url: String) -> AppResult<Arc<AppState>> {
        let paths = AppPaths::new(data_dir)?;
        let db = Db::open(&paths.db_path)?;
        let settings = AppSettings::load(&db)?;
        let store = Arc::new(JobStore::new(db.clone(), paths.clone(), events.clone()));
        let http = reqwest::Client::builder()
            .user_agent(concat!("ClippingStudio/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(15))
            .build()?;
        Ok(Arc::new(AppState {
            secrets: Arc::new(Secrets::new(&paths.data_dir)),
            tools: ToolResolver::new(paths.bin_dir.clone()),
            runtime: Arc::new(PipelineRuntime::new(settings.max_concurrent_jobs, settings.max_concurrent_renders)),
            paths,
            db,
            store,
            events,
            http,
            server_url,
            capabilities: RwLock::new(None),
            agents: RwLock::new(None),
        }))
    }

    pub fn settings(&self) -> AppResult<AppSettings> {
        AppSettings::load(&self.db)
    }

    pub fn cached_capabilities(&self) -> Option<Capabilities> {
        self.capabilities.read().ok().and_then(|c| c.clone())
    }

    pub fn cached_agents(&self) -> Option<crate::agents::scanner::ScanReport> {
        self.agents.read().ok().and_then(|a| a.clone())
    }

    pub fn set_agents(&self, report: crate::agents::scanner::ScanReport) {
        if let Ok(mut slot) = self.agents.write() {
            *slot = Some(report);
        }
    }

    pub fn set_capabilities(&self, caps: Capabilities) {
        if let Ok(mut slot) = self.capabilities.write() {
            *slot = Some(caps);
        }
    }
}

/// Test helper: an `AppState` in a temporary data folder that is deleted when dropped.
#[cfg(test)]
pub(crate) mod testing {
    use std::ops::Deref;
    use std::sync::Arc;

    use super::AppState;
    use crate::events::NoopEvents;

    pub(crate) struct TestState {
        state: Arc<AppState>,
        _dir: tempfile::TempDir,
    }

    impl Deref for TestState {
        type Target = Arc<AppState>;
        fn deref(&self) -> &Arc<AppState> {
            &self.state
        }
    }

    pub(crate) fn test_state() -> TestState {
        test_state_with_server("")
    }

    pub(crate) fn test_state_with_server(server_url: &str) -> TestState {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = AppState::with_server(dir.path().to_path_buf(), Arc::new(NoopEvents), server_url.into())
            .expect("state");
        TestState { state, _dir: dir }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_resets_token() {
        let rt = PipelineRuntime::new(1, 1);
        let first = rt.token("a");
        assert!(!first.is_cancelled());
        rt.cancel("a");
        assert!(first.is_cancelled());
        assert!(!rt.token("a").is_cancelled());
    }
}
