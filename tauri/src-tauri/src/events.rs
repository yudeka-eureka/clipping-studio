//! Realtime updates to the frontend. Event names replace the web app's WebSocket message types:
//!
//! | event          | payload                                              | web WS `type` |
//! |----------------|------------------------------------------------------|---------------|
//! | `job:updated`  | full `Job`                                           | `job`         |
//! | `job:progress` | `{ job_id, clip_id, progress, value, stage }`        | `progress`    |
//! | `job:log`      | `{ job_id, t, line }`                                | `log`         |
//! | `job:deleted`  | `{ job_id }`                                         | `deleted`     |
//!
//! The pipeline only sees the `EventSink` trait, so unit tests and the `--mcp` process run it
//! without a window.

use std::sync::{Arc, Mutex};

use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub const JOB_UPDATED: &str = "job:updated";
pub const JOB_PROGRESS: &str = "job:progress";
pub const JOB_LOG: &str = "job:log";
pub const JOB_DELETED: &str = "job:deleted";
pub const MODEL_DOWNLOAD: &str = "model:download";

pub trait EventSink: Send + Sync {
    fn emit_json(&self, event: &str, payload: Value);
}

pub struct TauriEvents(pub AppHandle);

impl EventSink for TauriEvents {
    fn emit_json(&self, event: &str, payload: Value) {
        if let Err(err) = self.0.emit(event, payload) {
            log::warn!("emit {event} failed: {err}");
        }
    }
}

pub struct NoopEvents;

impl EventSink for NoopEvents {
    fn emit_json(&self, _event: &str, _payload: Value) {}
}

/// Records events in memory; used by tests to assert what the UI would receive.
#[derive(Default)]
pub struct RecordingEvents(pub Mutex<Vec<(String, Value)>>);

impl RecordingEvents {
    pub fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
    }
}

impl EventSink for RecordingEvents {
    fn emit_json(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}

pub type SharedEvents = Arc<dyn EventSink>;
