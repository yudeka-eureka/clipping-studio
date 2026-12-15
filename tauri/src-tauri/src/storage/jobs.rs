//! Jobs, clips, logs and usage in SQLite, plus `JobStore`, which pairs every write with the
//! matching frontend event (the Rust version of `backend/app/jobs.py::Store`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::json;

use crate::error::{AppError, AppResult};
use crate::events::{self, SharedEvents};
use crate::models::{
    clip_status, now_secs, Caption, Clip, Job, JobOptions, LogEntry, Meta, SourceType, UsageRecord,
};
use crate::storage::paths::AppPaths;
use crate::storage::sqlite::Db;

/// Logs kept per job; older lines are trimmed on insert.
pub const MAX_LOGS: i64 = 500;
/// Logs returned with a single job (`get_job`, `job:updated`).
pub const DETAIL_LOGS: i64 = 200;
/// Logs returned per job in the gallery list.
pub const LIST_LOGS: i64 = 20;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

fn secs_to_ms(secs: f64) -> i64 {
    (secs * 1000.0).round() as i64
}

fn ms_to_secs(ms: i64) -> f64 {
    ms as f64 / 1000.0
}

fn json_or<T: serde::de::DeserializeOwned + Default>(raw: Option<String>) -> T {
    raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

const JOB_COLUMNS: &str = "id, name, source_type, source_url, source_file, thumbnail_path, status, stage, \
    progress, error, duration_sec, width, height, fps, has_audio, summary, options_json, ai_agent_id, \
    ai_model, is_pinned, requeued_count, created_at, updated_at, retention_hours";

fn job_from_row(row: &Row) -> rusqlite::Result<Job> {
    let duration: Option<f64> = row.get("duration_sec")?;
    let meta = duration.map(|duration| -> rusqlite::Result<Meta> {
        Ok(Meta {
            duration,
            width: row.get::<_, Option<u32>>("width")?.unwrap_or(0),
            height: row.get::<_, Option<u32>>("height")?.unwrap_or(0),
            fps: row.get::<_, Option<f64>>("fps")?.unwrap_or(30.0),
            has_audio: row.get::<_, Option<bool>>("has_audio")?.unwrap_or(false),
        })
    });
    let options: JobOptions = serde_json::from_str(&row.get::<_, String>("options_json")?).unwrap_or_default();
    Ok(Job {
        id: row.get("id")?,
        name: row.get("name")?,
        source_type: SourceType::parse(&row.get::<_, String>("source_type")?),
        source_url: row.get("source_url")?,
        source: row.get("source_file")?,
        thumbnail: row.get("thumbnail_path")?,
        status: row.get("status")?,
        stage: row.get("stage")?,
        progress: row.get("progress")?,
        error: row.get("error")?,
        meta: meta.transpose()?,
        summary: row.get("summary")?,
        options,
        clips: Vec::new(),
        logs: Vec::new(),
        usage: Vec::new(),
        created_at: ms_to_secs(row.get("created_at")?),
        updated_at: ms_to_secs(row.get("updated_at")?),
        retention_hours: row.get("retention_hours")?,
        is_pinned: row.get("is_pinned")?,
        ai_agent_id: row.get("ai_agent_id")?,
        ai_model: row.get("ai_model")?,
        requeued_count: row.get("requeued_count")?,
    })
}

fn clip_from_row(row: &Row) -> rusqlite::Result<(String, Clip)> {
    let job_id: String = row.get("job_id")?;
    let clip = Clip {
        id: row.get("id")?,
        title: row.get("title")?,
        start: row.get("start_sec")?,
        end: row.get("end_sec")?,
        hook: row.get("hook")?,
        reason: row.get("reason")?,
        score: row.get("score")?,
        hashtags: json_or(row.get("hashtags_json")?),
        captions: json_or::<Vec<Caption>>(row.get("captions_json")?),
        ai_captions: json_or::<Vec<Caption>>(row.get("ai_captions_json")?),
        status: row.get("status")?,
        progress: row.get("progress")?,
        error: row.get("error")?,
        stage: row.get("stage")?,
        file: row.get("file_path")?,
        srt: row.get("srt_path")?,
        vtt: row.get("vtt_path")?,
        duration_out: row.get("duration_out")?,
        version: row.get("version")?,
        publish: row.get::<_, Option<String>>("publish_status_json")?.and_then(|s| serde_json::from_str(&s).ok()),
        hosted: row.get::<_, Option<String>>("hosted_json")?.and_then(|s| serde_json::from_str(&s).ok()),
    };
    Ok((job_id, clip))
}

fn usage_from_row(row: &Row) -> rusqlite::Result<UsageRecord> {
    Ok(UsageRecord {
        id: row.get("id")?,
        job_id: row.get("job_id")?,
        agent_id: row.get("agent_id")?,
        model: row.get("model")?,
        input_tokens: row.get("input_tokens")?,
        output_tokens: row.get("output_tokens")?,
        estimated_cost_usd: row.get("estimated_cost_usd")?,
        billing: row.get("billing")?,
        created_at: ms_to_secs(row.get("created_at")?),
    })
}

/// Insert or update the job row and replace its clip list.
pub fn save_job(conn: &Connection, job: &Job) -> AppResult<()> {
    let meta = job.meta.as_ref();
    conn.execute(
        &format!(
            "INSERT INTO jobs ({JOB_COLUMNS}, aspect, layout) VALUES
             (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)
             ON CONFLICT(id) DO UPDATE SET
               name=excluded.name, source_type=excluded.source_type, source_url=excluded.source_url,
               source_file=excluded.source_file, thumbnail_path=excluded.thumbnail_path,
               status=excluded.status, stage=excluded.stage, progress=excluded.progress, error=excluded.error,
               duration_sec=excluded.duration_sec, width=excluded.width, height=excluded.height,
               fps=excluded.fps, has_audio=excluded.has_audio, summary=excluded.summary,
               options_json=excluded.options_json, ai_agent_id=excluded.ai_agent_id, ai_model=excluded.ai_model,
               is_pinned=excluded.is_pinned, requeued_count=excluded.requeued_count,
               updated_at=excluded.updated_at, retention_hours=excluded.retention_hours,
               aspect=excluded.aspect, layout=excluded.layout"
        ),
        params![
            job.id,
            job.name,
            job.source_type.as_str(),
            job.source_url,
            job.source,
            job.thumbnail,
            job.status,
            job.stage,
            job.progress,
            job.error,
            meta.map(|m| m.duration),
            meta.map(|m| m.width),
            meta.map(|m| m.height),
            meta.map(|m| m.fps),
            meta.map(|m| m.has_audio),
            job.summary,
            serde_json::to_string(&job.options)?,
            job.ai_agent_id,
            job.ai_model,
            job.is_pinned,
            job.requeued_count,
            secs_to_ms(job.created_at),
            secs_to_ms(job.updated_at),
            job.retention_hours,
            job.options.aspect,
            job.options.layout,
        ],
    )?;

    let keep: Vec<&str> = job.clips.iter().map(|c| c.id.as_str()).collect();
    {
        let mut stmt = conn.prepare("SELECT id FROM clips WHERE job_id = ?1")?;
        let existing: Vec<String> = stmt.query_map([&job.id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in existing.iter().filter(|id| !keep.contains(&id.as_str())) {
            conn.execute("DELETE FROM clips WHERE job_id = ?1 AND id = ?2", params![job.id, id])?;
        }
    }
    for (order, clip) in job.clips.iter().enumerate() {
        conn.execute(
            "INSERT INTO clips (id, job_id, sort_order, title, start_sec, end_sec, duration_out, hook, reason,
                score, hashtags_json, captions_json, ai_captions_json, status, stage, progress, error,
                file_path, srt_path, vtt_path, publish_status_json, hosted_json, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
             ON CONFLICT(job_id, id) DO UPDATE SET
               sort_order=excluded.sort_order, title=excluded.title, start_sec=excluded.start_sec,
               end_sec=excluded.end_sec, duration_out=excluded.duration_out, hook=excluded.hook,
               reason=excluded.reason, score=excluded.score, hashtags_json=excluded.hashtags_json,
               captions_json=excluded.captions_json, ai_captions_json=excluded.ai_captions_json,
               status=excluded.status, stage=excluded.stage, progress=excluded.progress, error=excluded.error,
               file_path=excluded.file_path, srt_path=excluded.srt_path, vtt_path=excluded.vtt_path,
               publish_status_json=excluded.publish_status_json, hosted_json=excluded.hosted_json,
               version=excluded.version",
            params![
                clip.id,
                job.id,
                order as i64,
                clip.title,
                clip.start,
                clip.end,
                clip.duration_out,
                clip.hook,
                clip.reason,
                clip.score,
                serde_json::to_string(&clip.hashtags)?,
                serde_json::to_string(&clip.captions)?,
                serde_json::to_string(&clip.ai_captions)?,
                clip.status,
                clip.stage,
                clip.progress,
                clip.error,
                clip.file,
                clip.srt,
                clip.vtt,
                clip.publish.as_ref().map(|v| v.to_string()),
                clip.hosted.as_ref().map(|v| v.to_string()),
                clip.version,
            ],
        )?;
    }
    Ok(())
}

fn load_clips(conn: &Connection, job_id: Option<&str>) -> AppResult<HashMap<String, Vec<Clip>>> {
    let mut out: HashMap<String, Vec<Clip>> = HashMap::new();
    let sql = "SELECT * FROM clips WHERE (?1 IS NULL OR job_id = ?1) ORDER BY job_id, sort_order";
    let mut stmt = conn.prepare(sql)?;
    for row in stmt.query_map([job_id], clip_from_row)? {
        let (jid, clip) = row?;
        out.entry(jid).or_default().push(clip);
    }
    Ok(out)
}

fn load_logs(conn: &Connection, job_id: Option<&str>, limit: i64) -> AppResult<HashMap<String, Vec<LogEntry>>> {
    let mut out: HashMap<String, Vec<LogEntry>> = HashMap::new();
    if limit <= 0 {
        return Ok(out);
    }
    let mut stmt = conn.prepare(
        "SELECT job_id, ts, line FROM (
            SELECT job_id, ts, line, id,
                   ROW_NUMBER() OVER (PARTITION BY job_id ORDER BY id DESC) AS rn
            FROM job_logs WHERE (?1 IS NULL OR job_id = ?1)
         ) WHERE rn <= ?2 ORDER BY job_id, id",
    )?;
    let rows = stmt.query_map(params![job_id, limit], |r| {
        Ok((r.get::<_, String>(0)?, LogEntry { t: r.get(1)?, line: r.get(2)? }))
    })?;
    for row in rows {
        let (jid, entry) = row?;
        out.entry(jid).or_default().push(entry);
    }
    Ok(out)
}

fn load_usage(conn: &Connection, job_id: Option<&str>) -> AppResult<HashMap<String, Vec<UsageRecord>>> {
    let mut out: HashMap<String, Vec<UsageRecord>> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT * FROM usage_records WHERE job_id IS NOT NULL AND (?1 IS NULL OR job_id = ?1) ORDER BY created_at",
    )?;
    for row in stmt.query_map([job_id], usage_from_row)? {
        let rec = row?;
        if let Some(jid) = rec.job_id.clone() {
            out.entry(jid).or_default().push(rec);
        }
    }
    Ok(out)
}

pub fn load_job(conn: &Connection, job_id: &str, log_limit: i64) -> AppResult<Option<Job>> {
    let job = conn
        .query_row(&format!("SELECT {JOB_COLUMNS} FROM jobs WHERE id = ?1"), [job_id], job_from_row)
        .optional()?;
    let Some(mut job) = job else { return Ok(None) };
    job.clips = load_clips(conn, Some(job_id))?.remove(job_id).unwrap_or_default();
    job.logs = load_logs(conn, Some(job_id), log_limit)?.remove(job_id).unwrap_or_default();
    job.usage = load_usage(conn, Some(job_id))?.remove(job_id).unwrap_or_default();
    Ok(Some(job))
}

/// All jobs, pinned first, then most recently created.
pub fn list_jobs(conn: &Connection, log_limit: i64) -> AppResult<Vec<Job>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {JOB_COLUMNS} FROM jobs ORDER BY is_pinned DESC, created_at DESC"))?;
    let mut jobs: Vec<Job> = stmt.query_map([], job_from_row)?.collect::<Result<_, _>>()?;
    let mut clips = load_clips(conn, None)?;
    let mut logs = load_logs(conn, None, log_limit)?;
    let mut usage = load_usage(conn, None)?;
    for job in &mut jobs {
        job.clips = clips.remove(&job.id).unwrap_or_default();
        job.logs = logs.remove(&job.id).unwrap_or_default();
        job.usage = usage.remove(&job.id).unwrap_or_default();
    }
    Ok(jobs)
}

pub fn append_log(conn: &Connection, job_id: &str, line: &str) -> AppResult<LogEntry> {
    let entry = LogEntry { t: now_secs(), line: line.to_string() };
    conn.execute("INSERT INTO job_logs(job_id, ts, line) VALUES (?1, ?2, ?3)", params![job_id, entry.t, entry.line])?;
    conn.execute(
        "DELETE FROM job_logs WHERE job_id = ?1 AND id NOT IN
           (SELECT id FROM job_logs WHERE job_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![job_id, MAX_LOGS],
    )?;
    Ok(entry)
}

pub fn insert_usage(conn: &Connection, rec: &UsageRecord) -> AppResult<()> {
    conn.execute(
        "INSERT INTO usage_records (id, job_id, agent_id, model, input_tokens, output_tokens,
            estimated_cost_usd, billing, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            rec.id,
            rec.job_id,
            rec.agent_id,
            rec.model,
            rec.input_tokens,
            rec.output_tokens,
            rec.estimated_cost_usd,
            rec.billing,
            secs_to_ms(rec.created_at)
        ],
    )?;
    Ok(())
}

/// Raw analysis JSON submitted by a GUI agent over MCP, waiting for the app to pick it up.
pub fn set_ai_output(conn: &Connection, job_id: &str, output: Option<&serde_json::Value>) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET ai_output_json = ?2, updated_at = ?3 WHERE id = ?1",
        params![job_id, output.map(|v| v.to_string()), secs_to_ms(now_secs())],
    )?;
    Ok(())
}

pub fn take_ai_output(conn: &Connection, job_id: &str) -> AppResult<Option<serde_json::Value>> {
    let raw: Option<String> = conn
        .query_row("SELECT ai_output_json FROM jobs WHERE id = ?1", [job_id], |r| r.get(0))
        .optional()?
        .flatten();
    if raw.is_some() {
        conn.execute("UPDATE jobs SET ai_output_json = NULL WHERE id = ?1", [job_id])?;
    }
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

/// Ids of jobs waiting for an MCP submission that already arrived.
pub fn jobs_with_ai_output(conn: &Connection, status: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM jobs WHERE status = ?1 AND ai_output_json IS NOT NULL")?;
    let ids = stmt.query_map([status], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(ids)
}

/// Writes plus events. Cheap to clone via `Arc`.
pub struct JobStore {
    pub db: Db,
    pub paths: AppPaths,
    events: SharedEvents,
    last_progress: Mutex<HashMap<String, (Instant, Option<String>)>>,
}

impl JobStore {
    pub fn new(db: Db, paths: AppPaths, events: SharedEvents) -> JobStore {
        JobStore { db, paths, events, last_progress: Mutex::new(HashMap::new()) }
    }

    pub fn events(&self) -> &SharedEvents {
        &self.events
    }

    /// Create the job folder and its row.
    pub fn create(
        &self,
        name: &str,
        source_type: SourceType,
        source_url: Option<String>,
        options: JobOptions,
    ) -> AppResult<Job> {
        let id = crate::models::new_job_id();
        std::fs::create_dir_all(self.paths.job_dir(&id)?.join("clips"))?;
        let now = now_secs();
        let job = Job {
            id,
            name: name.to_string(),
            source_type,
            source_url,
            source: None,
            thumbnail: None,
            status: crate::models::status::QUEUED.into(),
            stage: Some("Menunggu antrean...".into()),
            progress: 0.0,
            error: None,
            meta: None,
            summary: None,
            retention_hours: options.retention_hours,
            ai_agent_id: options.agent.clone(),
            ai_model: options.model.clone(),
            options,
            clips: Vec::new(),
            logs: Vec::new(),
            usage: Vec::new(),
            created_at: now,
            updated_at: now,
            is_pinned: false,
            requeued_count: 0,
        };
        self.db.with(|c| save_job(c, &job))?;
        self.emit_job(&job);
        Ok(job)
    }

    pub fn get(&self, job_id: &str) -> AppResult<Job> {
        self.db
            .with(|c| load_job(c, job_id, DETAIL_LOGS))?
            .ok_or_else(|| AppError::NotFound("Proyek tidak ditemukan.".into()))
    }

    pub fn exists(&self, job_id: &str) -> bool {
        self.db
            .with(|c| Ok(c.query_row("SELECT 1 FROM jobs WHERE id = ?1", [job_id], |_| Ok(())).optional()?))
            .ok()
            .flatten()
            .is_some()
    }

    pub fn list(&self) -> AppResult<Vec<Job>> {
        self.db.with(|c| list_jobs(c, LIST_LOGS))
    }

    /// Atomic read-modify-write of one job, then `job:updated`. Concurrent clip renders call this
    /// for the same job; the transaction keeps their edits from overwriting each other.
    pub fn update(&self, job_id: &str, f: impl FnOnce(&mut Job) -> AppResult<()>) -> AppResult<Job> {
        let job = self.db.with_tx(|tx| {
            let mut job = load_job(tx, job_id, DETAIL_LOGS)?
                .ok_or_else(|| AppError::NotFound("Proyek tidak ditemukan.".into()))?;
            f(&mut job)?;
            job.updated_at = now_secs();
            save_job(tx, &job)?;
            Ok(job)
        })?;
        self.emit_job(&job);
        Ok(job)
    }

    /// Same as `update` for one clip; errors when the clip was deleted meanwhile.
    pub fn update_clip(
        &self,
        job_id: &str,
        clip_id: &str,
        f: impl FnOnce(&mut Clip) -> AppResult<()>,
    ) -> AppResult<Job> {
        self.update(job_id, |job| {
            let clip = job.clip_mut(clip_id).ok_or_else(|| AppError::NotFound("Klip tidak ditemukan.".into()))?;
            f(clip)
        })
    }

    pub fn emit_job(&self, job: &Job) {
        match serde_json::to_value(job) {
            Ok(value) => self.events.emit_json(events::JOB_UPDATED, json!({ "job": value })),
            Err(err) => log::warn!("serialize job {}: {err}", job.id),
        }
    }

    /// Append a log line (also mirrored to the app log).
    pub fn log(&self, job_id: &str, line: impl AsRef<str>) {
        let line = line.as_ref();
        log::info!("[{job_id}] {line}");
        match self.db.with(|c| append_log(c, job_id, line)) {
            Ok(entry) => self.events.emit_json(
                events::JOB_LOG,
                json!({ "job_id": job_id, "t": entry.t, "line": entry.line }),
            ),
            Err(err) => log::warn!("log for {job_id} failed: {err}"),
        }
    }

    /// Lightweight progress (0..1) for a job or one of its clips, throttled to ~8 updates/second
    /// unless the stage text changes or the value reaches 1.
    pub fn progress(&self, job_id: &str, clip_id: Option<&str>, value: f64, stage: Option<&str>) {
        let value = value.clamp(0.0, 1.0);
        let key = format!("{job_id}:{}", clip_id.unwrap_or(""));
        {
            let mut map = self.last_progress.lock().unwrap_or_else(|p| p.into_inner());
            let now = Instant::now();
            if let Some((last, last_stage)) = map.get(&key) {
                let stage_changed = stage.is_some() && stage.map(str::to_string) != *last_stage;
                if value < 1.0 && !stage_changed && now.duration_since(*last) < PROGRESS_INTERVAL {
                    return;
                }
            }
            map.insert(key, (now, stage.map(str::to_string)));
        }
        let now_ms = secs_to_ms(now_secs());
        let result = self.db.with(|c| {
            match clip_id {
                Some(cid) => {
                    c.execute(
                        "UPDATE clips SET progress = ?3, stage = COALESCE(?4, stage) WHERE job_id = ?1 AND id = ?2",
                        params![job_id, cid, value, stage],
                    )?;
                    let (avg, ready, total): (f64, i64, i64) = c.query_row(
                        "SELECT COALESCE(AVG(progress), 0), SUM(status = ?2), COUNT(*) FROM clips WHERE job_id = ?1",
                        params![job_id, clip_status::READY],
                        |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0), r.get(2)?)),
                    )?;
                    let job_stage = (ready > 0).then(|| format!("Merender klip ({ready}/{total} selesai)…"));
                    c.execute(
                        "UPDATE jobs SET progress = ?2, stage = COALESCE(?3, stage), updated_at = ?4 WHERE id = ?1",
                        params![job_id, avg, job_stage, now_ms],
                    )?;
                }
                None => {
                    c.execute(
                        "UPDATE jobs SET progress = ?2, stage = COALESCE(?3, stage), updated_at = ?4 WHERE id = ?1",
                        params![job_id, value, stage, now_ms],
                    )?;
                }
            }
            Ok(())
        });
        if let Err(err) = result {
            log::warn!("progress for {job_id} failed: {err}");
            return;
        }
        self.events.emit_json(
            events::JOB_PROGRESS,
            json!({ "job_id": job_id, "clip_id": clip_id, "progress": value, "value": value, "stage": stage }),
        );
    }

    pub fn record_usage(&self, rec: &UsageRecord) -> AppResult<()> {
        self.db.with(|c| insert_usage(c, rec))
    }

    /// Remove the row (clips/logs cascade) and the job folder.
    pub fn delete(&self, job_id: &str) -> AppResult<()> {
        let dir = self.paths.job_dir(job_id)?;
        self.db.with(|c| {
            c.execute("DELETE FROM jobs WHERE id = ?1", [job_id])?;
            c.execute("DELETE FROM usage_records WHERE job_id = ?1", [job_id])?;
            Ok(())
        })?;
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        self.events.emit_json(events::JOB_DELETED, json!({ "job_id": job_id }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::RecordingEvents;
    use crate::models::status;
    use std::sync::Arc;

    fn store() -> (tempfile::TempDir, JobStore, Arc<RecordingEvents>) {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::new(tmp.path().to_path_buf()).unwrap();
        let events = Arc::new(RecordingEvents::default());
        let store = JobStore::new(Db::open_in_memory().unwrap(), paths, events.clone());
        (tmp, store, events)
    }

    #[test]
    fn create_update_and_reload_roundtrip() {
        let (_tmp, store, events) = store();
        let job = store.create("talk.mp4", SourceType::Upload, None, JobOptions::default()).unwrap();
        assert!(store.paths.job_dir(&job.id).unwrap().join("clips").is_dir());

        let updated = store
            .update(&job.id, |j| {
                j.meta = Some(Meta { duration: 120.5, width: 1920, height: 1080, fps: 30.0, has_audio: true });
                j.summary = Some("ringkasan".into());
                let mut clip = Clip::new(10.0, 40.0, "Hook pertama");
                clip.hashtags = vec!["#ai".into()];
                clip.captions = vec![Caption { start: 0.0, end: 1.0, text: "halo".into() }];
                j.clips.push(clip);
                Ok(())
            })
            .unwrap();
        let loaded = store.get(&job.id).unwrap();
        assert_eq!(loaded.meta, updated.meta);
        assert_eq!(loaded.clips.len(), 1);
        assert_eq!(loaded.clips[0].hashtags, vec!["#ai".to_string()]);
        assert_eq!(loaded.clips[0].captions[0].text, "halo");
        assert_eq!(events.names(), vec![events::JOB_UPDATED, events::JOB_UPDATED]);
    }

    #[test]
    fn removed_clips_are_deleted_from_the_table() {
        let (_tmp, store, _) = store();
        let job = store.create("a", SourceType::Url, Some("https://x".into()), JobOptions::default()).unwrap();
        store
            .update(&job.id, |j| {
                j.clips.push(Clip::new(0.0, 5.0, "a"));
                j.clips.push(Clip::new(5.0, 10.0, "b"));
                Ok(())
            })
            .unwrap();
        let job = store.update(&job.id, |j| { j.clips.remove(0); Ok(()) }).unwrap();
        assert_eq!(store.get(&job.id).unwrap().clips.len(), 1);
        assert_eq!(store.get(&job.id).unwrap().clips[0].title, "b");
    }

    #[test]
    fn logs_are_trimmed_and_listed_newest_last() {
        let (_tmp, store, _) = store();
        let job = store.create("a", SourceType::Upload, None, JobOptions::default()).unwrap();
        for i in 0..(MAX_LOGS + 10) {
            store.log(&job.id, format!("line {i}"));
        }
        let total: i64 = store
            .db
            .with(|c| Ok(c.query_row("SELECT COUNT(*) FROM job_logs", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(total, MAX_LOGS);
        let loaded = store.get(&job.id).unwrap();
        assert_eq!(loaded.logs.len() as i64, DETAIL_LOGS);
        assert_eq!(loaded.logs.last().unwrap().line, format!("line {}", MAX_LOGS + 9));
        let listed = store.list().unwrap();
        assert_eq!(listed[0].logs.len() as i64, LIST_LOGS);
    }

    #[test]
    fn clip_progress_rolls_up_to_the_job() {
        let (_tmp, store, events) = store();
        let job = store.create("a", SourceType::Upload, None, JobOptions::default()).unwrap();
        let job = store
            .update(&job.id, |j| {
                j.status = status::RENDERING.into();
                j.clips.push(Clip::new(0.0, 5.0, "a"));
                j.clips.push(Clip::new(5.0, 10.0, "b"));
                Ok(())
            })
            .unwrap();
        let (a, b) = (job.clips[0].id.clone(), job.clips[1].id.clone());
        store.progress(&job.id, Some(&a), 1.0, Some("Merender…"));
        store.progress(&job.id, Some(&b), 0.5, Some("Merender…"));
        let loaded = store.get(&job.id).unwrap();
        assert!((loaded.progress - 0.75).abs() < 1e-9);
        assert_eq!(events.names().iter().filter(|n| *n == events::JOB_PROGRESS).count(), 2);
    }

    #[test]
    fn progress_is_throttled_but_stage_changes_pass() {
        let (_tmp, store, events) = store();
        let job = store.create("a", SourceType::Upload, None, JobOptions::default()).unwrap();
        for i in 0..20 {
            store.progress(&job.id, None, i as f64 / 100.0, Some("Mengunduh…"));
        }
        store.progress(&job.id, None, 0.3, Some("Menganalisis…"));
        let count = events.names().iter().filter(|n| *n == events::JOB_PROGRESS).count();
        assert_eq!(count, 2, "first tick + stage change");
    }

    #[test]
    fn delete_removes_row_folder_and_emits() {
        let (_tmp, store, events) = store();
        let job = store.create("a", SourceType::Upload, None, JobOptions::default()).unwrap();
        let dir = store.paths.job_dir(&job.id).unwrap();
        store.delete(&job.id).unwrap();
        assert!(!dir.exists());
        assert!(matches!(store.get(&job.id), Err(AppError::NotFound(_))));
        assert_eq!(events.names().last().unwrap(), events::JOB_DELETED);
    }

    #[test]
    fn ai_output_handoff() {
        let (_tmp, store, _) = store();
        let job = store.create("a", SourceType::Upload, None, JobOptions::default()).unwrap();
        store.update(&job.id, |j| { j.status = status::AWAITING_MCP.into(); Ok(()) }).unwrap();
        let payload = json!({"summary": "s", "clips": []});
        store.db.with(|c| set_ai_output(c, &job.id, Some(&payload))).unwrap();
        assert_eq!(store.db.with(|c| jobs_with_ai_output(c, status::AWAITING_MCP)).unwrap(), vec![job.id.clone()]);
        assert_eq!(store.db.with(|c| take_ai_output(c, &job.id)).unwrap(), Some(payload));
        assert_eq!(store.db.with(|c| take_ai_output(c, &job.id)).unwrap(), None);
    }
}
