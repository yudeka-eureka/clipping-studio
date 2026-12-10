//! Runs one agent CLI on a staged `ai_input/` and returns a validated `Analysis`.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::agents::analysis::{self, Analysis};
use crate::agents::staging::StagedContext;
use crate::agents::{agy, claude, codex, gemini, AgentId, AgentInfo};
use crate::error::{AppError, AppResult};
use crate::models::JobOptions;
use crate::sys::process;

/// Everything needed to start the CLI.
#[derive(Debug, Clone)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin: Option<String>,
    pub cwd: PathBuf,
    /// Some CLIs (`codex -o`) write the final answer to a file instead of stdout.
    pub output_file: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct RawOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub output_file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
}

/// What an adapter found in the CLI output.
#[derive(Debug, Clone, Default)]
pub struct Parsed {
    /// The analysis object, when one was found.
    pub value: Option<Value>,
    /// Model text, shown back to the agent in a repair turn.
    pub text: String,
    pub usage: Usage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    RateLimited,
    AuthExpired,
    Other,
}

#[derive(Debug)]
pub struct AgentResult {
    pub analysis: Analysis,
    pub usage: Usage,
    pub attempts: u32,
}

pub struct RunRequest<'a> {
    pub agent: &'a AgentInfo,
    pub model: Option<&'a str>,
    pub ctx: &'a StagedContext,
    pub opts: &'a JobOptions,
    pub timeout: Duration,
    pub cancel: &'a CancellationToken,
    /// Progress/log lines for the job log.
    pub log: &'a (dyn Fn(&str) + Send + Sync),
}

pub(crate) fn invocation(agent: &AgentInfo, model: Option<&str>, ctx: &StagedContext, repair: Option<&str>) -> AppResult<Invocation> {
    let bin = agent.cli_path.as_ref().map(PathBuf::from).ok_or_else(|| {
        AppError::Invalid(format!("{} belum terpasang sebagai CLI di komputer ini.", agent.label))
    })?;
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    Ok(match agent.id {
        AgentId::Claude => claude::invocation(bin, agent, model, ctx, repair),
        AgentId::Agy => agy::invocation(bin, agent, model, ctx, repair),
        AgentId::Codex => codex::invocation(bin, agent, model, ctx, repair),
        AgentId::Gemini => gemini::invocation(bin, agent, model, ctx, repair),
    })
}

fn parse(id: AgentId, out: &RawOutput) -> Result<Parsed, String> {
    match id {
        AgentId::Claude => claude::parse(out),
        AgentId::Agy => agy::parse(out),
        AgentId::Codex => codex::parse(out),
        AgentId::Gemini => gemini::parse(out),
    }
}

pub async fn execute(inv: &Invocation, timeout: Duration, cancel: &CancellationToken) -> AppResult<RawOutput> {
    if let Some(file) = &inv.output_file {
        let _ = std::fs::remove_file(file);
    }
    let mut cmd = process::command(&inv.program);
    cmd.args(&inv.args)
        .current_dir(&inv.cwd)
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .stdin(if inv.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("Gagal menjalankan {}: {e}", inv.program.display())))?;
    let pid = child.id();
    if let (Some(text), Some(mut stdin)) = (inv.stdin.clone(), child.stdin.take()) {
        tokio::spawn(async move {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }
    let out = tokio::select! {
        out = child.wait_with_output() => out?,
        _ = tokio::time::sleep(timeout) => {
            process::kill_tree(pid);
            return Err(AppError::Timeout(format!(
                "Agen AI tidak selesai dalam {} menit. Coba lagi, atau naikkan batas waktu AI di Pengaturan.",
                timeout.as_secs().div_ceil(60)
            )));
        }
        _ = cancel.cancelled() => {
            process::kill_tree(pid);
            return Err(AppError::Cancelled);
        }
    };
    Ok(RawOutput {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        output_file: inv.output_file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()),
    })
}

/// Sort a failed run into rate limit / expired login / other, from stderr and error messages
/// (never from the transcript the agent was reading).
pub fn classify(text: &str) -> FailureKind {
    let t = text.to_lowercase();
    const RATE: &[&str] = &[
        "rate limit", "rate_limit", "ratelimit", "too many requests", "429", "overloaded", "resource_exhausted",
        "quota", "usage limit", "capacity",
    ];
    const AUTH: &[&str] = &[
        "not logged in", "please log in", "please login", "/login", "log in again", "unauthorized", "401",
        "invalid api key", "authentication", "oauth", "credentials", "expired token", "token expired", "sign in",
    ];
    if RATE.iter().any(|k| t.contains(k)) {
        FailureKind::RateLimited
    } else if AUTH.iter().any(|k| t.contains(k)) {
        FailureKind::AuthExpired
    } else {
        FailureKind::Other
    }
}

pub fn failure_error(agent: &AgentInfo, detail: &str) -> (FailureKind, AppError) {
    let kind = classify(detail);
    let bin = agent.cli_path.as_deref().and_then(|p| std::path::Path::new(p).file_stem()).and_then(|s| s.to_str()).unwrap_or(agent.id.as_str()).to_string();
    let msg = match kind {
        FailureKind::RateLimited => format!(
            "{} sedang membatasi pemakaian (kuota atau server sibuk). Coba lagi beberapa menit lagi, atau pilih agen lain.",
            agent.label
        ),
        FailureKind::AuthExpired => format!(
            "Sesi {} perlu masuk ulang. Buka terminal, jalankan `{bin}`, lalu masuk. Setelah itu klik Coba Lagi.",
            agent.label
        ),
        FailureKind::Other => format!("{} gagal: {}", agent.label, process::tail(detail, 4)),
    };
    (kind, AppError::msg(msg))
}

/// One headless run with a staged folder, for any JSON answer (clip analysis, subtitle translation).
pub struct StructuredRequest<'a> {
    pub agent: &'a AgentInfo,
    pub model: Option<&'a str>,
    pub ctx: &'a StagedContext,
    pub timeout: Duration,
    pub cancel: &'a CancellationToken,
    pub log: &'a (dyn Fn(&str) + Send + Sync),
}

/// Clip analysis: run → parse → validate, with one repair turn and up to two waits on rate limits.
pub async fn analyze(req: RunRequest<'_>) -> AppResult<AgentResult> {
    let run = StructuredRequest {
        agent: req.agent,
        model: req.model,
        ctx: req.ctx,
        timeout: req.timeout,
        cancel: req.cancel,
        log: req.log,
    };
    let (analysis, usage, attempts) =
        run_structured(&run, "klip yang valid", |v| analysis::validate(v, req.ctx.duration, req.opts)).await?;
    Ok(AgentResult { analysis, usage, attempts })
}

/// Run → parse → `validate`, with one repair turn and up to two waits on rate limits.
/// `what` names the expected answer in the final error ("klip yang valid").
pub async fn run_structured<T>(
    req: &StructuredRequest<'_>,
    what: &str,
    validate: impl Fn(&Value) -> Result<T, String>,
) -> AppResult<(T, Usage, u32)> {
    const RATE_LIMIT_WAITS: [u64; 2] = [30, 90];
    let mut usage = Usage::default();
    let mut repair: Option<String> = None;
    let mut rate_waits = 0usize;
    let mut attempts = 0u32;
    loop {
        attempts += 1;
        if let Some(text) = &repair {
            std::fs::write(req.ctx.file("repair.md"), text)?;
        }
        let inv = invocation(req.agent, req.model, req.ctx, repair.as_deref())?;
        (req.log)(&format!(
            "Menjalankan {}{}…",
            req.agent.label,
            req.model.filter(|m| !m.is_empty()).map(|m| format!(" ({m})")).unwrap_or_default()
        ));
        let out = execute(&inv, req.timeout, req.cancel).await?;
        let parsed = parse(req.agent.id, &out);
        let failure = match parsed {
            Ok(p) => {
                add_usage(&mut usage, &p.usage);
                let problem = match &p.value {
                    Some(v) => match validate(v) {
                        Ok(answer) => return Ok((answer, usage, attempts)),
                        Err(problem) => problem,
                    },
                    None => "jawaban tidak berisi JSON".to_string(),
                };
                if repair.is_none() {
                    (req.log)(&format!("Jawaban AI belum sesuai ({problem}). Meminta perbaikan sekali…"));
                    repair = Some(analysis::repair_prompt(&problem, &p.text));
                    continue;
                }
                return Err(AppError::msg(format!(
                    "{} tidak mengembalikan {what}: {problem}. Coba lagi atau pilih agen lain.",
                    req.agent.label
                )));
            }
            Err(detail) => detail,
        };
        let (kind, err) = failure_error(req.agent, &failure);
        if kind == FailureKind::RateLimited && rate_waits < RATE_LIMIT_WAITS.len() {
            let wait = RATE_LIMIT_WAITS[rate_waits];
            rate_waits += 1;
            (req.log)(&format!("{} sedang sibuk atau kena batas pemakaian. Mencoba lagi dalam {wait} detik…", req.agent.label));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(wait)) => continue,
                _ = req.cancel.cancelled() => return Err(AppError::Cancelled),
            }
        }
        return Err(err);
    }
}

fn add_usage(total: &mut Usage, more: &Usage) {
    let add = |a: Option<i64>, b: Option<i64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    total.input_tokens = add(total.input_tokens, more.input_tokens);
    total.output_tokens = add(total.output_tokens, more.output_tokens);
    total.cost_usd = match (total.cost_usd, more.cost_usd) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };
}

/// Failure text for a CLI that exited non-zero or printed nothing usable.
pub(crate) fn exit_detail(out: &RawOutput) -> String {
    let err = out.stderr.trim();
    let body = if err.is_empty() { out.stdout.trim() } else { err };
    let body: String = body.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect();
    match out.code {
        Some(code) if code != 0 => format!("keluar dengan kode {code}: {body}"),
        _ => body,
    }
}

/// Read an integer from a JSON path like `usage.input_tokens`.
pub(crate) fn int_at(v: &Value, path: &[&str]) -> Option<i64> {
    let mut cur = v;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_i64().or_else(|| cur.as_f64().map(|f| f as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_failures() {
        assert_eq!(classify("Error: 429 Too Many Requests"), FailureKind::RateLimited);
        assert_eq!(classify("API Error: Overloaded"), FailureKind::RateLimited);
        assert_eq!(classify("Invalid API key · Please run /login"), FailureKind::AuthExpired);
        assert_eq!(classify("OAuth token has expired"), FailureKind::AuthExpired);
        assert_eq!(classify("segmentation fault"), FailureKind::Other);
    }

    #[test]
    fn usage_adds_up() {
        let mut total = Usage::default();
        add_usage(&mut total, &Usage { input_tokens: Some(10), output_tokens: None, cost_usd: Some(0.5) });
        add_usage(&mut total, &Usage { input_tokens: Some(5), output_tokens: Some(2), cost_usd: None });
        assert_eq!(total, Usage { input_tokens: Some(15), output_tokens: Some(2), cost_usd: Some(0.5) });
        let mut none = Usage::default();
        add_usage(&mut none, &Usage::default());
        assert_eq!(none, Usage::default());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_feeds_stdin_and_honours_cancel() {
        let dir = std::env::temp_dir();
        let inv = Invocation {
            program: "cat".into(),
            args: vec![],
            stdin: Some("halo".into()),
            cwd: dir.clone(),
            output_file: None,
        };
        let out = execute(&inv, Duration::from_secs(10), &CancellationToken::new()).await.unwrap();
        assert_eq!(out.stdout, "halo");

        let sleeper = Invocation { program: "sleep".into(), args: vec!["30".into()], stdin: None, cwd: dir, output_file: None };
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            t2.cancel();
        });
        let started = std::time::Instant::now();
        assert!(matches!(execute(&sleeper, Duration::from_secs(20), &token).await, Err(AppError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(5));
        let err = execute(&sleeper, Duration::from_millis(100), &CancellationToken::new()).await.unwrap_err();
        assert!(matches!(err, AppError::Timeout(_)));
    }
}

/// Real CLIs, real logins, a few cents at most. Run with:
/// `CLIPPING_LIVE_AGENTS=claude,agy cargo test live_agent -- --ignored --nocapture`
#[cfg(test)]
mod live {
    use super::*;
    use crate::agents::staging::{stage, StageInput};
    use crate::models::{Job, Meta, Word};

    fn job() -> Job {
        let mut job = crate::agents::staging::tests::sample_job();
        job.name = "Kopi susu".into();
        job.options.instructions.clear();
        job.meta = Some(Meta { duration: 30.0, width: 1280, height: 720, fps: 30.0, has_audio: true });
        job.options.num_clips = 1;
        job.options.min_len = 8;
        job.options.max_len = 15;
        job
    }

    fn words() -> Vec<Word> {
        let text = [
            (0.0, "Halo semua, hari ini kita bahas cara membuat kopi susu yang enak di rumah."),
            (6.2, "Rahasianya ada di perbandingan: satu banding tiga antara espresso dan susu."),
            (14.8, "Kesalahan paling umum adalah memakai susu yang terlalu panas sampai mendidih."),
            (22.5, "Terakhir, tambahkan gula aren cair sedikit demi sedikit sampai pas."),
        ];
        let mut out = Vec::new();
        for (start, sentence) in text {
            let parts: Vec<&str> = sentence.split(' ').collect();
            for (i, w) in parts.iter().enumerate() {
                let t = start + i as f64 * 0.45;
                out.push(Word { start: t, end: t + 0.4, word: (*w).into() });
            }
        }
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_agent() {
        let wanted = std::env::var("CLIPPING_LIVE_AGENTS").unwrap_or_default();
        let report = crate::agents::scanner::scan(&std::env::temp_dir()).await;
        for agent in report.agents.iter().filter(|a| wanted.split(',').any(|w| w == a.id.as_str())) {
            println!("== {} {:?} {:?} features={:?}", agent.label, agent.status, agent.version, agent.features);
            let dir = std::env::temp_dir().join(format!("cs-live-{}-{}", agent.id.as_str(), uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let job = job();
            let words = words();
            let ctx = stage(&dir, &job, &StageInput { words: Some(&words), ..Default::default() }).unwrap();
            let model = match agent.id {
                AgentId::Claude => Some("haiku"),
                AgentId::Agy => Some("gemini-4-hydrogen-low"),
                _ => None,
            };
            let log = |line: &str| println!("   log: {line}");
            let result = analyze(RunRequest {
                agent,
                model,
                ctx: &ctx,
                opts: &job.options,
                timeout: Duration::from_secs(240),
                cancel: &CancellationToken::new(),
                log: &log,
            })
            .await;
            match result {
                Ok(r) => {
                    println!("   attempts={} usage={:?}", r.attempts, r.usage);
                    println!("   {}", serde_json::to_string(&r.analysis).unwrap());
                    let c = &r.analysis.clips[0];
                    assert!(c.end - c.start >= 8.0 - 0.01 && c.end - c.start <= 15.0 + 0.01);
                }
                Err(e) => panic!("{} failed: {e}", agent.label),
            }
            // The agent must not have written anything into its read-only folder.
            let mut files: Vec<String> = walk(&ctx.dir);
            files.sort();
            println!("   ai_input files: {files:?}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    fn walk(dir: &std::path::Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().into_owned());
            }
        }
        out
    }
}
