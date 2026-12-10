//! Subtitle translation by the AI agent, for every target language except English (whisper
//! translates speech into English itself). One headless run per clip, staged in its own
//! `translate/<clip>/ai_input/` folder with the same read-only restrictions as clip analysis, and
//! cached next to the clip so re-renders do not spend quota again.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::agents::runner::{self, StructuredRequest};
use crate::agents::staging::{StagedContext, PROMPT_FILE, SCHEMA_FILE, STRICT_SCHEMA_FILE};
use crate::error::{AppError, AppResult};
use crate::media::languages;
use crate::models::{now_secs, short_id, Caption, Clip, Job, UsageRecord};
use crate::pipeline::analyze::{self, Choice, MCP_AGENT};
use crate::state::AppState;

/// Whether the agent has to translate: a target is set, it differs from the language heard, and
/// whisper has not already produced English.
pub fn needs_agent(target: &str, heard: Option<&str>, whisper_translated: bool) -> bool {
    !target.is_empty() && heard != Some(target) && !(target == "en" && whisper_translated)
}

pub fn schema() -> Value {
    // Already strict (everything required, nothing extra), so it also serves Codex.
    json!({
        "type": "object",
        "properties": {
            "lines": { "type": "array", "items": { "type": "string" } }
        },
        "required": ["lines"],
        "additionalProperties": false
    })
}

pub fn build_prompt(lines: &[String], target: &str, title: &str) -> String {
    let language = languages::name(target).unwrap_or(target);
    let numbered = serde_json::to_string_pretty(lines).unwrap_or_else(|_| "[]".into());
    format!(
        "Translate the subtitle lines of a short video into {language} (`{target}`).\n\n\
         Video title, for context only: {title}\n\n\
         Rules:\n\
         - Answer with ONE JSON object `{{\"lines\": [...]}}` that matches `schema.json`, with exactly {n} strings, in the same order.\n\
         - One input line = one output line. Never merge, split, drop or reorder lines.\n\
         - Natural, short subtitle wording, not word-for-word.\n\
         - Keep names of people, brands and places as they are.\n\
         - A line that is already in {language} is copied unchanged.\n\
         - No notes, explanations or quotation marks around lines.\n\n\
         Lines:\n{numbered}\n",
        n = lines.len(),
    )
}

pub fn validate(value: &Value, n: usize) -> Result<Vec<String>, String> {
    let lines = value.get("lines").and_then(Value::as_array).ok_or("jawaban tidak berisi `lines`")?;
    if lines.len() != n {
        return Err(format!("`lines` berisi {} baris, seharusnya {n}", lines.len()));
    }
    lines
        .iter()
        .map(|l| l.as_str().map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).ok_or("`lines` harus berisi teks"))
        .collect::<Result<_, _>>()
        .map_err(str::to_string)
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct CacheFile {
    target: String,
    source: Vec<String>,
    lines: Vec<String>,
}

fn cached(path: &Path, target: &str, source: &[String]) -> Option<Vec<String>> {
    let data: CacheFile = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (data.target == target && data.source == source && data.lines.len() == source.len()).then_some(data.lines)
}

fn write_cache(path: &Path, target: &str, source: &[String], lines: &[String]) -> AppResult<()> {
    let data = CacheFile { target: target.into(), source: source.to_vec(), lines: lines.to_vec() };
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, serde_json::to_vec(&data)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// A fresh `<work>/ai_input/` with the prompt and both schema files.
pub fn stage(work: &Path, lines: &[String], target: &str, title: &str) -> AppResult<StagedContext> {
    let _ = std::fs::remove_dir_all(work);
    let dir = work.join("ai_input");
    std::fs::create_dir_all(&dir)?;
    let prompt = build_prompt(lines, target, title);
    std::fs::write(dir.join(PROMPT_FILE), &prompt)?;
    let schema = serde_json::to_vec_pretty(&schema())?;
    std::fs::write(dir.join(SCHEMA_FILE), &schema)?;
    std::fs::write(dir.join(STRICT_SCHEMA_FILE), &schema)?;
    Ok(StagedContext { dir, prompt, has_transcript: false, frames: Vec::new(), has_video: false, duration: 0.0 })
}

/// Same timing, translated text. `Err` leaves the decision (keep the original) to the caller.
pub async fn translate_captions(
    state: &AppState,
    job: &Job,
    clip: &Clip,
    captions: &[Caption],
    target: &str,
    cancel: &CancellationToken,
) -> AppResult<Vec<Caption>> {
    let source: Vec<String> = captions.iter().map(|c| c.text.clone()).collect();
    if source.is_empty() {
        return Ok(Vec::new());
    }
    let job_dir = state.paths.job_dir(&job.id)?;
    let cache = job_dir.join("clips").join(format!("clip_{}.subs.{target}.json", clip.id));
    let apply = |lines: Vec<String>| {
        captions.iter().zip(lines).map(|(c, text)| Caption { start: c.start, end: c.end, text }).collect::<Vec<_>>()
    };
    if let Some(lines) = cached(&cache, target, &source) {
        return Ok(apply(lines));
    }

    // The agent that analysed the job; a GUI (MCP) job falls back to any ready CLI agent.
    let wanted = job.ai_agent_id.clone().or_else(|| job.options.agent.clone()).filter(|a| a != MCP_AGENT);
    let agent = match analyze::resolve_agent(state, wanted.as_deref()).await? {
        Choice::Cli(agent) => agent,
        Choice::Mcp => return Err(AppError::msg("terjemahan subtitle butuh agen AI CLI")),
    };
    let settings = state.settings()?;
    let model = if job.ai_agent_id.as_deref() == Some(agent.id.as_str()) {
        job.ai_model.clone().or_else(|| job.options.model.clone())
    } else {
        settings.model_for(agent.id.as_str())
    }
    .filter(|m| !m.trim().is_empty());

    let work = job_dir.join("translate").join(&clip.id);
    let ctx = stage(&work, &source, target, &clip.title)?;

    let job_log = |line: &str| state.store.log(&job.id, line);
    let request = StructuredRequest {
        agent: &agent,
        model: model.as_deref(),
        ctx: &ctx,
        timeout: Duration::from_secs(u64::from(settings.ai_timeout_minutes.max(1)) * 60),
        cancel,
        log: &job_log,
    };
    let result = runner::run_structured(&request, "terjemahan subtitle yang valid", |v| validate(v, source.len())).await;
    let _ = std::fs::remove_dir_all(&work);
    let (lines, usage, _) = result?;

    let record = UsageRecord {
        id: short_id(),
        job_id: Some(job.id.clone()),
        agent_id: agent.id.as_str().into(),
        model: model.clone(),
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        estimated_cost_usd: usage.cost_usd,
        billing: "cli_session".into(),
        created_at: now_secs(),
    };
    if let Err(err) = state.store.record_usage(&record) {
        log::warn!("translation usage for {}: {err}", job.id);
    }
    write_cache(&cache, target, &source, &lines)?;
    Ok(apply(lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decides_when_the_agent_translates() {
        assert!(!needs_agent("", Some("ja"), false), "no target");
        assert!(!needs_agent("id", Some("id"), false), "already in the target language");
        assert!(!needs_agent("en", Some("ja"), true), "whisper already translated to English");
        assert!(needs_agent("en", Some("ja"), false), "no whisper words: the agent translates");
        assert!(needs_agent("id", Some("ja"), false));
        assert!(needs_agent("id", None, false), "unknown language: let the agent decide");
    }

    #[test]
    fn prompt_and_validation() {
        let lines = vec!["恥じはように名前を呼ぶ".to_string(), "憧れもキスも".to_string()];
        let prompt = build_prompt(&lines, "id", "Lagu");
        assert!(prompt.contains("into Indonesian (`id`)") && prompt.contains("exactly 2 strings"));
        assert!(prompt.contains("\"恥じはように名前を呼ぶ\""));
        assert_eq!(validate(&json!({ "lines": ["a", " b\nc "] }), 2).unwrap(), vec!["a", "b c"]);
        assert!(validate(&json!({ "lines": ["a"] }), 2).unwrap_err().contains("seharusnya 2"));
        assert!(validate(&json!({ "lines": ["a", 1] }), 2).is_err());
        assert!(validate(&json!({ "text": [] }), 0).is_err());
    }

    /// `CLIPPING_LIVE_AGENTS=claude,agy [CLIPPING_LIVE_MODEL=haiku] cargo test live_translate -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_translate() {
        let wanted = std::env::var("CLIPPING_LIVE_AGENTS").unwrap_or_default();
        let model = std::env::var("CLIPPING_LIVE_MODEL").ok();
        let lines: Vec<String> =
            ["恥じはように名前を呼ぶ", "喉通ったセリフには", "初めて知る感情", "憧れもキスもすべて今"].map(String::from).to_vec();
        let report = crate::agents::scanner::scan(&std::env::temp_dir()).await;
        for agent in report.agents.iter().filter(|a| wanted.split(',').any(|w| w == a.id.as_str())) {
            let work = tempfile::tempdir().unwrap();
            let ctx = stage(work.path(), &lines, "id", "Kanjou Glass").unwrap();
            let model = model.as_deref().filter(|_| agent.id.as_str() == "claude");
            let log = |line: &str| println!("  {line}");
            let request = StructuredRequest {
                agent,
                model,
                ctx: &ctx,
                timeout: Duration::from_secs(300),
                cancel: &CancellationToken::new(),
                log: &log,
            };
            let started = std::time::Instant::now();
            let (out, usage, attempts) =
                runner::run_structured(&request, "terjemahan", |v| validate(v, lines.len())).await.unwrap();
            println!("== {} in {:.0?}, {attempts} attempt(s), {usage:?}", agent.label, started.elapsed());
            for (a, b) in lines.iter().zip(&out) {
                println!("  {a}  →  {b}");
            }
            assert_eq!(out.len(), lines.len());
        }
    }

    #[test]
    fn cache_must_match_target_and_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let source = vec!["satu".to_string()];
        write_cache(&path, "ja", &source, &["一".to_string()]).unwrap();
        assert_eq!(cached(&path, "ja", &source), Some(vec!["一".to_string()]));
        assert_eq!(cached(&path, "ko", &source), None);
        assert_eq!(cached(&path, "ja", &["dua".to_string()]), None);
    }
}
