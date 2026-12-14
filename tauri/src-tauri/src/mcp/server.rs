//! MCP over stdio (newline-delimited JSON-RPC 2.0). stdout carries protocol messages only;
//! diagnostics go to stderr.
//!
//! Tools: `list_pending_jobs`, `get_job_context` (prompt + transcript text and keyframe images),
//! `submit_clip_analysis` (validated, stored in SQLite; the running app picks it up and renders).

use std::sync::Arc;

use base64::Engine;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::agents::analysis;
use crate::agents::staging;
use crate::error::{AppError, AppResult};
use crate::models::status;
use crate::state::AppState;

const SUPPORTED_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Images returned by `get_job_context`; evenly sampled when more frames exist.
const MAX_IMAGES: usize = 12;
const MAX_IMAGE_BYTES: u64 = 1_500_000;

const INSTRUCTIONS: &str = "Clipping Studio memilih momen paling kuat dari video panjang untuk dijadikan klip pendek. \
Alur: panggil list_pending_jobs, lalu get_job_context untuk proyek yang dipilih, baca instruksi, transkrip, \
dan gambar, lalu kirim hasil lewat submit_clip_analysis. Aplikasi Clipping Studio akan merender klipnya.";

#[derive(Default)]
pub struct Session {
    pub client: Option<String>,
}

pub fn tools() -> Value {
    let mut submit_schema = analysis::schema(false);
    submit_schema["properties"]["job_id"] = json!({ "type": "string", "description": "ID proyek dari list_pending_jobs" });
    submit_schema["required"] = json!(["job_id", "summary", "clips"]);
    json!([
        {
            "name": "list_pending_jobs",
            "title": "Daftar proyek yang menunggu analisis",
            "description": "Proyek Clipping Studio yang menunggu analisis klip dari aplikasi AI ini.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "get_job_context",
            "title": "Ambil bahan analisis proyek",
            "description": "Instruksi, metadata, transkrip bertimestamp, dan gambar diam dari video satu proyek.",
            "inputSchema": {
                "type": "object",
                "properties": { "job_id": { "type": "string", "description": "ID proyek dari list_pending_jobs" } },
                "required": ["job_id"]
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "submit_clip_analysis",
            "title": "Kirim hasil analisis klip",
            "description": "Kirim ringkasan dan daftar klip (detik mulai/selesai dari awal video). Clipping Studio memeriksa lalu merender klipnya.",
            "inputSchema": submit_schema,
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
        }
    ])
}

fn text_result(text: impl Into<String>, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": is_error })
}

fn job_id_arg(args: &Value) -> AppResult<String> {
    args.get("job_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::Invalid("Parameter `job_id` wajib diisi.".into()))
}

/// The job must exist and be waiting for an MCP analysis.
fn pending_job(state: &AppState, job_id: &str) -> AppResult<crate::models::Job> {
    let job = state.store.get(job_id)?;
    if job.status != status::AWAITING_MCP {
        return Err(AppError::Conflict(format!(
            "Proyek \"{}\" tidak sedang menunggu analisis (status: {}). Panggil list_pending_jobs untuk melihat yang menunggu.",
            job.name, job.status
        )));
    }
    Ok(job)
}

fn list_pending(state: &AppState) -> AppResult<Value> {
    let jobs: Vec<Value> = state
        .store
        .list()?
        .into_iter()
        .filter(|j| j.status == status::AWAITING_MCP)
        .map(|j| {
            json!({
                "job_id": j.id,
                "name": j.name,
                "duration_seconds": j.meta.as_ref().map(|m| m.duration),
                "num_clips": j.options.num_clips,
                "min_len_seconds": j.options.min_len,
                "max_len_seconds": j.options.max_len,
                "created_at": chrono::DateTime::from_timestamp(j.created_at as i64, 0).map(|d| d.to_rfc3339()),
            })
        })
        .collect();
    if jobs.is_empty() {
        return Ok(text_result(
            "Tidak ada proyek yang menunggu analisis. Di Clipping Studio, buat proyek dengan agen \"Aplikasi AI (via MCP)\" terlebih dahulu.",
            false,
        ));
    }
    Ok(text_result(serde_json::to_string_pretty(&jobs)?, false))
}

fn context(state: &AppState, args: &Value) -> AppResult<Value> {
    let job_id = job_id_arg(args)?;
    let job = pending_job(state, &job_id)?;
    let job_dir = state.paths.job_dir(&job.id)?;
    let duration = job.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
    let ctx = staging::load(&job_dir, duration).map_err(|_| {
        AppError::NotFound("Bahan analisis proyek ini belum siap. Coba lagi sebentar lagi.".into())
    })?;
    let read = |name: &str| std::fs::read_to_string(ctx.file(name)).unwrap_or_default();

    let images = staging::spread(&ctx.frames, MAX_IMAGES);
    let mut text = format!(
        "# Proyek: {name}\njob_id: {id}\n\n{prompt}\n\nSaat selesai, panggil `submit_clip_analysis` dengan job_id \"{id}\", `summary`, dan `clips`.\n\n## metadata.json\n{meta}\n",
        name = job.name,
        id = job.id,
        prompt = ctx.prompt,
        meta = read("metadata.json"),
    );
    if ctx.has_transcript {
        text.push_str("\n## transcript.txt\n");
        text.push_str(&read(staging::TRANSCRIPT_FILE));
        text.push('\n');
    }
    if !images.is_empty() {
        text.push_str("\n## Gambar diam (urutan sama dengan gambar terlampir)\n");
        for f in &images {
            text.push_str(&format!("- {} = detik {:.1}\n", f.file, f.t));
        }
    }
    if ctx.has_video {
        text.push_str("\nVideo kecil (proxy.mp4) tidak dikirim lewat MCP; gunakan transkrip dan gambar.\n");
    }

    let mut content = vec![json!({ "type": "text", "text": text })];
    for f in &images {
        let path = ctx.file(&f.file);
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.len() > MAX_IMAGE_BYTES {
            continue;
        }
        let bytes = std::fs::read(&path)?;
        let mime = if f.file.ends_with(".png") { "image/png" } else { "image/jpeg" };
        content.push(json!({
            "type": "image",
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
            "mimeType": mime
        }));
    }
    Ok(json!({ "content": content, "isError": false }))
}

fn submit(state: &AppState, session: &Session, args: &Value) -> AppResult<Value> {
    let job_id = job_id_arg(args)?;
    let job = pending_job(state, &job_id)?;
    let duration = job.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
    let result = match analysis::validate(args, duration, &job.options) {
        Ok(a) => a,
        Err(problem) => {
            return Ok(text_result(format!("Analisis belum valid: {problem} Perbaiki lalu kirim ulang."), true));
        }
    };
    let value = serde_json::to_value(&result)?;
    state.db.with(|c| crate::storage::jobs::set_ai_output(c, &job.id, Some(&value)))?;
    let client = session.client.as_deref().unwrap_or("aplikasi AI");
    state.store.log(&job.id, format!("Analisis diterima dari {client} lewat MCP: {} klip.", result.clips.len()));
    Ok(text_result(
        format!(
            "Diterima {} klip untuk \"{}\". Clipping Studio akan mulai merender; buka aplikasinya untuk melihat progres.",
            result.clips.len(),
            job.name
        ),
        false,
    ))
}

fn call_tool(state: &AppState, session: &Session, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let result = match name {
        "list_pending_jobs" => list_pending(state),
        "get_job_context" => context(state, &args),
        "submit_clip_analysis" => submit(state, session, &args),
        _ => Err(AppError::NotFound(format!("Tool tidak dikenal: {name}"))),
    };
    result.unwrap_or_else(|e| text_result(e.to_string(), true))
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Handle one JSON-RPC message; `None` for notifications.
pub fn handle(state: &AppState, session: &mut Session, line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return Some(error(Value::Null, -32700, "Parse error")),
    };
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let id = id?; // notifications (`notifications/initialized`, ...) get no reply
    let result = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = SUPPORTED_VERSIONS.iter().find(|v| **v == requested).copied().unwrap_or(SUPPORTED_VERSIONS[0]);
            session.client = params
                .pointer("/clientInfo/title")
                .or_else(|| params.pointer("/clientInfo/name"))
                .and_then(Value::as_str)
                .map(|s| s.chars().take(60).collect());
            // So Settings → MCP can show which app connected; never fails the handshake.
            match crate::mcp::clients::remember(&state.db, params.get("clientInfo"), crate::models::now_secs()) {
                Ok(Some(client)) => session.client = Some(client.display_name()),
                Ok(None) => {}
                Err(err) => eprintln!("clipping-studio mcp: could not record the client: {err}"),
            }
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "clipping-studio", "title": "Clipping Studio", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => call_tool(state, session, &params),
        _ => return Some(error(id, -32601, &format!("Method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub async fn serve(state: Arc<AppState>) -> i32 {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    let mut session = Session::default();
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return 0,
            Err(err) => {
                eprintln!("clipping-studio mcp: stdin: {err}");
                return 1;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let state = state.clone();
        let response = match tokio::task::block_in_place(|| handle(&state, &mut session, &line)) {
            Some(r) => r,
            None => continue,
        };
        let mut out = response.to_string();
        out.push('\n');
        if stdout.write_all(out.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
            return 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Meta, SourceType};

    fn state() -> crate::state::testing::TestState {
        crate::state::testing::test_state()
    }

    fn call(state: &AppState, session: &mut Session, id: i64, method: &str, params: Value) -> Value {
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        handle(state, session, &line).unwrap()
    }

    fn pending(state: &AppState) -> String {
        let job = state.store.create("Podcast", SourceType::Upload, None, Default::default()).unwrap();
        let job = state
            .store
            .update(&job.id, |j| {
                j.status = status::AWAITING_MCP.into();
                j.meta = Some(Meta { duration: 120.0, width: 1280, height: 720, fps: 30.0, has_audio: true });
                Ok(())
            })
            .unwrap();
        let dir = state.paths.job_dir(&job.id).unwrap();
        let frame = dir.join("kf.jpg");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&frame, b"\xFF\xD8\xFFjpeg").unwrap();
        let words = vec![crate::models::Word { start: 1.0, end: 1.5, word: "Halo.".into() }];
        staging::stage(
            &dir,
            &job,
            &staging::StageInput { words: Some(&words), frames: vec![staging::FrameSource { path: frame, t: 5.0 }], proxy: None },
        )
        .unwrap();
        job.id
    }

    #[test]
    fn handshake_and_tool_list() {
        let state = state();
        let mut s = Session::default();
        let init = call(&state, &mut s, 1, "initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-ai" } }));
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(s.client.as_deref(), Some("Claude Desktop"));
        let seen = crate::mcp::clients::list(&state.db);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].target, Some(crate::mcp::register::McpTarget::ClaudeDesktop));
        let future = call(&state, &mut s, 2, "initialize", json!({ "protocolVersion": "2099-01-01" }));
        assert_eq!(future["result"]["protocolVersion"], SUPPORTED_VERSIONS[0]);
        assert!(handle(&state, &mut s, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let names: Vec<String> = call(&state, &mut s, 3, "tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, ["list_pending_jobs", "get_job_context", "submit_clip_analysis"]);
        assert_eq!(call(&state, &mut s, 4, "nope", json!({}))["error"]["code"], -32601);
        assert_eq!(handle(&state, &mut s, "{bad").unwrap()["error"]["code"], -32700);
    }

    #[test]
    fn full_loop_list_context_submit() {
        let state = state();
        let mut s = Session { client: Some("Claude Desktop".into()) };
        let job_id = pending(&state);

        let listed = call(&state, &mut s, 1, "tools/call", json!({ "name": "list_pending_jobs" }));
        assert!(listed["result"]["content"][0]["text"].as_str().unwrap().contains(&job_id));

        let ctx = call(&state, &mut s, 2, "tools/call", json!({ "name": "get_job_context", "arguments": { "job_id": job_id } }));
        let content = ctx["result"]["content"].as_array().unwrap();
        let text = content[0]["text"].as_str().unwrap();
        assert!(text.contains("[1.0] Halo.") && text.contains("submit_clip_analysis") && text.contains("detik 5.0"));
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/jpeg");

        let bad = call(&state, &mut s, 3, "tools/call", json!({ "name": "submit_clip_analysis", "arguments": {
            "job_id": job_id, "summary": "s", "clips": [{ "title": "x", "start": 500, "end": 520 }] } }));
        assert_eq!(bad["result"]["isError"], true);
        assert!(bad["result"]["content"][0]["text"].as_str().unwrap().contains("durasi 120.0"));

        let ok = call(&state, &mut s, 4, "tools/call", json!({ "name": "submit_clip_analysis", "arguments": {
            "job_id": job_id, "summary": "Ringkasan", "clips": [
                { "title": "Pembuka", "start": 10, "end": 50, "hook": "h", "reason": "r", "score": 88, "hashtags": ["#a"] }
            ] } }));
        assert_eq!(ok["result"]["isError"], false, "{ok}");
        let ids = state.db.with(|c| crate::storage::jobs::jobs_with_ai_output(c, status::AWAITING_MCP)).unwrap();
        assert_eq!(ids, vec![job_id.clone()]);
        let job = state.store.get(&job_id).unwrap();
        assert!(job.logs.iter().any(|l| l.line.contains("Claude Desktop")));
    }

    #[test]
    fn refuses_jobs_that_are_not_waiting() {
        let state = state();
        let mut s = Session::default();
        let job = state.store.create("Lain", SourceType::Upload, None, Default::default()).unwrap();
        let r = call(&state, &mut s, 1, "tools/call", json!({ "name": "get_job_context", "arguments": { "job_id": job.id } }));
        assert_eq!(r["result"]["isError"], true);
        let traversal = call(&state, &mut s, 2, "tools/call", json!({ "name": "get_job_context", "arguments": { "job_id": "../../etc" } }));
        assert_eq!(traversal["result"]["isError"], true);
    }
}

/// Seeds a job waiting for MCP analysis into `CLIPPING_MCP_SEED_DIR` for a live client test:
/// `CLIPPING_MCP_SEED_DIR=/tmp/x cargo test mcp_seed -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore]
fn mcp_seed() {
    use crate::models::{JobOptions, Meta, SourceType, Word};
    let dir = std::path::PathBuf::from(std::env::var("CLIPPING_MCP_SEED_DIR").expect("CLIPPING_MCP_SEED_DIR"));
    let state = AppState::new(dir, Arc::new(crate::events::NoopEvents)).unwrap();
    let opts = JobOptions { num_clips: 1, min_len: 8, max_len: 15, ..JobOptions::default() };
    let job = state.store.create("Tips kopi susu", SourceType::Upload, None, opts).unwrap();
    let job = state
        .store
        .update(&job.id, |j| {
            j.status = status::AWAITING_MCP.into();
            j.meta = Some(Meta { duration: 30.0, width: 1280, height: 720, fps: 30.0, has_audio: true });
            Ok(())
        })
        .unwrap();
    let words: Vec<Word> = [
        (0.0, "Halo semua, hari ini kita bahas cara membuat kopi susu yang enak di rumah."),
        (6.2, "Rahasianya ada di perbandingan: satu banding tiga antara espresso dan susu."),
        (14.8, "Kesalahan paling umum adalah memakai susu yang terlalu panas sampai mendidih."),
        (22.5, "Terakhir, tambahkan gula aren cair sedikit demi sedikit sampai pas."),
    ]
    .iter()
    .flat_map(|(start, s)| {
        s.split(' ').enumerate().map(move |(i, w)| Word { start: start + i as f64 * 0.45, end: start + i as f64 * 0.45 + 0.4, word: w.into() })
    })
    .collect();
    staging::stage(&state.paths.job_dir(&job.id).unwrap(), &job, &staging::StageInput { words: Some(&words), ..Default::default() }).unwrap();
    println!("SEEDED {}", job.id);
}
