//! Posting a clip: upload it to the user's video host (once per clip version), then create one
//! Buffer post per channel. Port of `pipeline.publish` and the web `/publish` endpoints.
//!
//! The attempt lives on the clip as `publish` (`status`: uploading → posting → done | error,
//! `progress`, `results[]`), and the hosted URL as `hosted` (`version`, `provider`, `url`).

pub mod buffer;
pub mod mediahost;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::models::{clip_status, Job};
use crate::state::AppState;

const BUSY: &[&str] = &["uploading", "posting"];

#[derive(Debug, Clone, Deserialize)]
pub struct PublishRequest {
    #[serde(default)]
    pub channel_ids: Vec<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub due_at: Option<String>,
}

fn default_mode() -> String {
    "addToQueue".into()
}

/// A validated attempt, handed to the background task.
struct Plan {
    channels: Vec<Value>,
    text: String,
    mode: String,
    due_at: Option<String>,
    provider: String,
    creds: mediahost::Creds,
}

/// The scheduled time as UTC `...Z`; only for `customScheduled`, and only in the future.
pub fn normalize_due(mode: &str, due_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> AppResult<Option<String>> {
    if mode != "customScheduled" {
        return Ok(None);
    }
    let raw = due_at.unwrap_or("").trim();
    let when = chrono::DateTime::parse_from_rfc3339(raw)
        .map_err(|_| AppError::Invalid("Waktu jadwal tidak valid.".into()))?
        .with_timezone(&chrono::Utc);
    if when <= now {
        return Err(AppError::Invalid("Waktu jadwal harus di masa depan.".into()));
    }
    Ok(Some(when.format("%Y-%m-%dT%H:%M:%SZ").to_string()))
}

/// Channels by `account:channel` key, or by bare id when that id is unique across accounts.
pub fn pick_channels(found: &[Value], ids: &[String]) -> AppResult<Vec<Value>> {
    let mut picked = Vec::new();
    for id in ids {
        let by_key = found.iter().find(|c| c["key"].as_str() == Some(id));
        let by_id: Vec<&Value> = found.iter().filter(|c| c["id"].as_str() == Some(id)).collect();
        let channel = by_key.or(if by_id.len() == 1 { Some(by_id[0]) } else { None });
        match channel {
            Some(c) if c["isDisconnected"] != json!(true) && c["isLocked"] != json!(true) => picked.push(c.clone()),
            _ => {
                return Err(AppError::Invalid(
                    "Ada channel yang tidak ditemukan atau sedang terputus di Buffer.".into(),
                ))
            }
        }
    }
    Ok(picked)
}

fn channel_label(channel: &Value) -> String {
    channel["displayName"].as_str().filter(|s| !s.is_empty()).or(channel["name"].as_str()).unwrap_or("?").to_string()
}

/// Validates everything that can fail fast, marks the clip as uploading and posts in the
/// background. Errors here are shown to the user right away.
pub async fn start(state: &Arc<AppState>, job_id: &str, clip_id: &str, req: PublishRequest) -> AppResult<Job> {
    let job = state.store.get(job_id)?;
    let clip = job.clip(clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan.".into()))?;
    if clip.status != clip_status::READY || clip.file.is_none() {
        return Err(AppError::Invalid("Klip belum siap. Tunggu render selesai.".into()));
    }
    if clip.publish.as_ref().and_then(|p| p["status"].as_str()).is_some_and(|s| BUSY.contains(&s)) {
        return Err(AppError::Conflict("Klip ini sedang diposting.".into()));
    }
    // Empty = the destinations chosen before rendering.
    let ids = if req.channel_ids.is_empty() { job.options.channels.clone() } else { req.channel_ids.clone() };
    if ids.is_empty() {
        return Err(AppError::Invalid("Pilih minimal satu channel.".into()));
    }
    if !buffer::MODES.contains(&req.mode.as_str()) {
        return Err(AppError::Invalid("Mode posting tidak valid.".into()));
    }
    let due_at = normalize_due(&req.mode, req.due_at.as_deref(), chrono::Utc::now())?;
    let (provider, creds) = mediahost::active(state)?;
    let (found, _) = buffer::channels_and_errors(state, false, None).await?;
    let plan = Plan {
        channels: pick_channels(&found, &ids)?,
        text: req.text.trim().to_string(),
        mode: req.mode.clone(),
        due_at: due_at.clone(),
        provider,
        creds,
    };

    // Checked again inside the update, so two quick clicks cannot both start a post.
    let job = state.store.update_clip(job_id, clip_id, |clip| {
        if clip.publish.as_ref().and_then(|p| p["status"].as_str()).is_some_and(|s| BUSY.contains(&s)) {
            return Err(AppError::Conflict("Klip ini sedang diposting.".into()));
        }
        clip.publish = Some(json!({
            "status": "uploading", "progress": 0.0, "error": null, "results": [],
            "mode": req.mode, "due_at": due_at, "started_at": chrono::Utc::now().timestamp(),
        }));
        Ok(())
    })?;
    let (state, job_id, clip_id) = (state.clone(), job_id.to_string(), clip_id.to_string());
    tauri::async_runtime::spawn(async move {
        let title = state.store.get(&job_id).ok().and_then(|j| j.clip(&clip_id).map(|c| c.title.clone()));
        if let Err(err) = run(&state, &job_id, &clip_id, &plan).await {
            let message = err.to_string();
            let _ = set_publish(&state, &job_id, &clip_id, |p| {
                p["status"] = json!("error");
                p["error"] = json!(message);
            });
            state.store.log(&job_id, format!("❌ Gagal posting “{}”: {message}", title.unwrap_or_default()));
        }
    });
    Ok(job)
}

fn set_publish(state: &AppState, job_id: &str, clip_id: &str, f: impl FnOnce(&mut Value)) -> AppResult<Job> {
    state.store.update_clip(job_id, clip_id, |clip| {
        let publish = clip.publish.get_or_insert_with(|| json!({ "results": [] }));
        f(publish);
        Ok(())
    })
}

async fn run(state: &AppState, job_id: &str, clip_id: &str, plan: &Plan) -> AppResult<()> {
    let provider = plan.provider.as_str();
    let job = state.store.get(job_id)?;
    let clip = job.clip(clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan.".into()))?.clone();
    let hosted_url = clip
        .hosted
        .as_ref()
        .filter(|h| h["version"].as_i64() == Some(clip.version) && h["provider"].as_str() == Some(provider))
        .and_then(|h| h["url"].as_str().map(str::to_string));
    let url = match hosted_url {
        Some(url) => url,
        None => {
            state.store.log(job_id, format!("Mengunggah “{}” ke {}…", clip.title, mediahost::provider_name(provider)));
            let path = state.paths.job_file(job_id, clip.file.as_deref().unwrap_or_default())?;
            let key = format!("{job_id}-{clip_id}-v{}", clip.version);
            let last = Mutex::new(Instant::now());
            let on_progress = |p: f64| {
                let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
                if last.elapsed() >= Duration::from_secs(1) {
                    *last = Instant::now();
                    let _ = set_publish(state, job_id, clip_id, |pub_| pub_["progress"] = json!(p));
                }
            };
            let url =
                mediahost::upload(&state.http, provider, &plan.creds, &path, &key, &on_progress, &CancellationToken::new()).await?;
            state.store.update_clip(job_id, clip_id, |c| {
                c.hosted = Some(json!({ "version": clip.version, "provider": provider, "url": url }));
                Ok(())
            })?;
            url
        }
    };
    set_publish(state, job_id, clip_id, |p| {
        p["status"] = json!("posting");
        p["progress"] = json!(1.0);
    })?;

    let mut any_ok = false;
    for ch in &plan.channels {
        let label = channel_label(ch);
        let service = ch["service"].as_str().unwrap_or("").to_string();
        let account = ch["account"].as_str().unwrap_or("").to_string();
        let mut result = json!({
            "channel_id": ch["id"], "channel": label, "service": service,
            "account_id": ch["account_id"], "account": account,
        });
        let where_ = if account.is_empty() { label.clone() } else { format!("{label}, akun {account}") };
        match buffer::create_video_post(state, ch, &plan.text, &url, &clip.title, &plan.mode, plan.due_at.as_deref()).await {
            Ok(post) => {
                any_ok = true;
                result["ok"] = json!(true);
                result["post_id"] = post["id"].clone();
                result["status"] = post["status"].clone();
                result["due_at"] = post["dueAt"].clone();
                result["link"] = post["externalLink"].clone();
                let status = post["status"].as_str().unwrap_or("terkirim");
                state.store.log(job_id, format!("📤 “{}” → {service} ({where_}): {status}", clip.title));
            }
            Err(err) => {
                result["ok"] = json!(false);
                result["error"] = json!(err.to_string());
                state.store.log(job_id, format!("❌ “{}” → {service} ({where_}): {err}", clip.title));
            }
        }
        set_publish(state, job_id, clip_id, |p| {
            if let Some(results) = p["results"].as_array_mut() {
                results.push(result);
            } else {
                p["results"] = json!([result]);
            }
        })?;
    }
    set_publish(state, job_id, clip_id, |p| {
        p["status"] = json!(if any_ok { "done" } else { "error" });
        if !any_ok {
            p["error"] = json!("Tidak ada channel yang berhasil.");
        }
    })?;
    Ok(())
}

/// Latest Buffer status of every successful post of the clip (asked per posting account).
pub async fn refresh(state: &AppState, job_id: &str, clip_id: &str) -> AppResult<Job> {
    let job = state.store.get(job_id)?;
    let clip = job.clip(clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan.".into()))?;
    let publish = clip.publish.clone().ok_or_else(|| AppError::NotFound("Klip ini belum pernah diposting.".into()))?;
    let mut per_account: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for r in publish["results"].as_array().into_iter().flatten() {
        if r["ok"] == json!(true) {
            if let (Some(account), Some(post)) = (r["account_id"].as_str(), r["post_id"].as_str()) {
                per_account.entry(account.to_string()).or_default().push(post.to_string());
            }
        }
    }
    let mut statuses = std::collections::HashMap::new();
    for (account, ids) in &per_account {
        statuses.extend(buffer::post_statuses(state, account, ids).await?);
    }
    set_publish(state, job_id, clip_id, |p| apply_statuses(p, &statuses))
}

pub fn apply_statuses(publish: &mut Value, statuses: &std::collections::HashMap<String, Value>) {
    for r in publish["results"].as_array_mut().into_iter().flatten() {
        let Some(st) = r["post_id"].as_str().and_then(|id| statuses.get(id)) else { continue };
        r["status"] = st["status"].clone();
        r["due_at"] = st["dueAt"].clone();
        r["sent_at"] = st["sentAt"].clone();
        r["link"] = st["externalLink"].clone();
        r["error"] = st["error"]["message"].clone();
    }
}

/// After a restart nothing is uploading any more: mark interrupted attempts as failed.
pub fn recover_interrupted(state: &AppState) -> AppResult<()> {
    for job in state.store.list()? {
        for clip in &job.clips {
            let busy = clip.publish.as_ref().and_then(|p| p["status"].as_str()).is_some_and(|s| BUSY.contains(&s));
            if busy {
                set_publish(state, &job.id, &clip.id, |p| {
                    p["status"] = json!("error");
                    p["error"] = json!("Terputus karena aplikasi ditutup. Coba posting lagi.");
                })?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_only_in_the_future() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-09T10:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(normalize_due("addToQueue", Some("garbage"), now).unwrap(), None);
        assert_eq!(
            normalize_due("customScheduled", Some("2026-12-10T08:30:00+07:00"), now).unwrap().as_deref(),
            Some("2026-12-10T01:30:00Z")
        );
        assert!(normalize_due("customScheduled", Some("2026-12-09T09:00:00Z"), now).is_err());
        assert!(normalize_due("customScheduled", Some("2026-12-10 08:30"), now).is_err());
        assert!(normalize_due("customScheduled", None, now).is_err());
    }

    #[test]
    fn picks_channels_by_key_or_unique_id() {
        let found = vec![
            json!({"id": "c1", "key": "a:c1", "isDisconnected": false, "isLocked": false}),
            json!({"id": "c2", "key": "a:c2", "isDisconnected": true, "isLocked": false}),
            json!({"id": "c3", "key": "a:c3", "isDisconnected": false, "isLocked": false}),
            json!({"id": "c3", "key": "b:c3", "isDisconnected": false, "isLocked": false}),
        ];
        let got = pick_channels(&found, &["a:c1".into(), "c1".into(), "b:c3".into()]).unwrap();
        assert_eq!(got.iter().map(|c| c["key"].as_str().unwrap()).collect::<Vec<_>>(), ["a:c1", "a:c1", "b:c3"]);
        assert!(pick_channels(&found, &["c3".into()]).is_err(), "ambiguous bare id");
        assert!(pick_channels(&found, &["a:c2".into()]).is_err(), "disconnected");
        assert!(pick_channels(&found, &["zz".into()]).is_err());
    }

    #[test]
    fn applies_post_statuses() {
        let mut publish = json!({"results": [
            {"ok": true, "post_id": "p1", "status": "buffer"},
            {"ok": false, "error": "x"},
        ]});
        let statuses = std::collections::HashMap::from([(
            "p1".to_string(),
            json!({"id": "p1", "status": "sent", "sentAt": "2026-12-09T11:00:00Z", "externalLink": "https://x/1", "error": null}),
        )]);
        apply_statuses(&mut publish, &statuses);
        assert_eq!(publish["results"][0]["status"], "sent");
        assert_eq!(publish["results"][0]["link"], "https://x/1");
        assert_eq!(publish["results"][0]["error"], Value::Null);
        assert_eq!(publish["results"][1]["error"], "x");
    }
}
