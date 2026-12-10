//! `claude` (Claude Code CLI). Verified live with 2.1.340:
//! `claude -p --output-format json --json-schema <schema> --restricted --tools Read ...`, prompt on
//! stdin, cwd = `ai_input/`. The envelope carries `structured_output`, `result`, `usage`, and
//! `total_cost_usd`.

use std::path::PathBuf;

use serde_json::Value;

use crate::agents::analysis::{self, extract_json};
use crate::agents::runner::{exit_detail, int_at, Invocation, Parsed, RawOutput, Usage};
use crate::agents::staging::{StagedContext, SCHEMA_FILE};
use crate::agents::{AgentId, AgentInfo, AgentSpec};
use crate::mcp::register::McpTarget;

pub static SPEC: AgentSpec = AgentSpec {
    id: AgentId::Claude,
    label: "Claude Code",
    binaries: &["claude"],
    help_args: &["--help"],
    feature_flags: &[
        "--json-schema",
        "--restricted",
        "--tools",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--disable-slash-commands",
        "dontAsk",
    ],
    supports_video: false,
    verified: true,
    model_presets: &[
        ("", "Bawaan Claude Code"),
        ("sonnet", "Sonnet (seimbang)"),
        ("opus", "Opus (lebih teliti, lebih lambat)"),
        ("haiku", "Haiku (cepat dan hemat)"),
    ],
    gui: Some(McpTarget::ClaudeDesktop),
    install_hint: "Pasang Claude Code (claude.com/claude-code), lalu jalankan `claude` sekali di terminal untuk masuk.",
    login_hint: "Claude Code terpasang tapi belum terlihat masuk. Jalankan `claude` di terminal, lalu masuk.",
};

pub fn invocation(bin: PathBuf, agent: &AgentInfo, model: Option<&str>, ctx: &StagedContext, repair: Option<&str>) -> Invocation {
    let mut args: Vec<String> = vec!["-p".into(), "--output-format".into(), "json".into()];
    if agent.has("--json-schema") {
        // Inline JSON. Each staged folder carries its own schema (analysis or translation).
        let schema = std::fs::read_to_string(ctx.file(SCHEMA_FILE))
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_else(|| analysis::schema(false));
        args.push("--json-schema".into());
        args.push(schema.to_string());
    }
    // Restricted mode drops every command-running tool and confines file tools to the folder.
    if agent.has("--restricted") {
        args.push("--restricted".into());
    }
    if agent.has("--tools") {
        args.extend(["--tools".into(), "Read".into()]);
    } else {
        args.extend(["--allowedTools".into(), "Read".into()]);
        args.extend(["--disallowedTools".into(), "Bash,Edit,Write,NotebookEdit,WebFetch,WebSearch".into()]);
    }
    if agent.has("dontAsk") {
        args.extend(["--permission-mode".into(), "dontAsk".into()]);
    }
    for flag in ["--strict-mcp-config", "--no-session-persistence", "--disable-slash-commands"] {
        if agent.has(flag) {
            args.push(flag.into());
        }
    }
    if let Some(m) = model {
        args.extend(["--model".into(), m.into()]);
    }
    let mut prompt = ctx.prompt.clone();
    if let Some(fix) = repair {
        prompt.push_str("\n\n");
        prompt.push_str(fix);
    }
    Invocation { program: bin, args, stdin: Some(prompt), cwd: ctx.dir.clone(), output_file: None }
}

pub fn parse(out: &RawOutput) -> Result<Parsed, String> {
    let envelope: Value = serde_json::from_str(out.stdout.trim()).map_err(|_| exit_detail(out))?;
    let text = envelope.get("result").and_then(Value::as_str).unwrap_or("").to_string();
    if envelope.get("is_error").and_then(Value::as_bool) == Some(true) {
        return Err(if text.is_empty() { exit_detail(out) } else { text });
    }
    let usage = Usage {
        input_tokens: [
            int_at(&envelope, &["usage", "input_tokens"]),
            int_at(&envelope, &["usage", "cache_creation_input_tokens"]),
            int_at(&envelope, &["usage", "cache_read_input_tokens"]),
        ]
        .into_iter()
        .flatten()
        .reduce(|a, b| a + b),
        output_tokens: int_at(&envelope, &["usage", "output_tokens"]),
        cost_usd: envelope.get("total_cost_usd").and_then(Value::as_f64),
    };
    let value = envelope
        .get("structured_output")
        .filter(|v| v.is_object())
        .cloned()
        .or_else(|| extract_json(&text));
    Ok(Parsed { value, text, usage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentStatus;

    pub(crate) fn info(features: &[&str]) -> AgentInfo {
        AgentInfo {
            id: AgentId::Claude,
            label: "Claude Code",
            status: AgentStatus::Ready,
            cli_path: Some("/bin/claude".into()),
            version: Some("2.1.340".into()),
            logged_in: true,
            supports_video: false,
            verified: true,
            models: vec![],
            features: features.iter().map(|s| s.to_string()).collect(),
            gui: None,
            hint: None,
        }
    }

    fn ctx() -> StagedContext {
        StagedContext {
            dir: "/jobs/x/ai_input".into(),
            prompt: "PROMPT".into(),
            has_transcript: true,
            frames: vec![],
            has_video: false,
            duration: 30.0,
        }
    }

    #[test]
    fn schema_comes_from_the_staged_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SCHEMA_FILE), r#"{"type":"object","required":["lines"]}"#).unwrap();
        let mut staged = ctx();
        staged.dir = dir.path().to_path_buf();
        let inv = invocation("/bin/claude".into(), &info(SPEC.feature_flags), None, &staged, None);
        let at = inv.args.iter().position(|a| a == "--json-schema").unwrap();
        assert!(inv.args[at + 1].contains("\"lines\""));
        // No file: the analysis schema, as before.
        let inv = invocation("/bin/claude".into(), &info(SPEC.feature_flags), None, &ctx(), None);
        let at = inv.args.iter().position(|a| a == "--json-schema").unwrap();
        assert_eq!(inv.args[at + 1], analysis::schema(false).to_string());
    }

    #[test]
    fn modern_cli_gets_restricted_read_only_flags() {
        let all = SPEC.feature_flags;
        let inv = invocation("/bin/claude".into(), &info(all), Some("haiku"), &ctx(), Some("FIX"));
        let a = inv.args.join(" ");
        assert!(a.starts_with("-p --output-format json --json-schema {"));
        assert!(a.contains("--restricted") && a.contains("--tools Read") && a.contains("--permission-mode dontAsk"));
        assert!(a.contains("--strict-mcp-config") && a.contains("--no-session-persistence"));
        assert!(a.ends_with("--model haiku"));
        assert!(!a.contains("additionalProperties"), "relaxed schema only");
        assert_eq!(inv.stdin.as_deref(), Some("PROMPT\n\nFIX"));
        assert_eq!(inv.cwd, PathBuf::from("/jobs/x/ai_input"));
    }

    #[test]
    fn older_cli_falls_back_to_allowed_tools() {
        let inv = invocation("/bin/claude".into(), &info(&[]), None, &ctx(), None);
        let a = inv.args.join(" ");
        assert!(a.contains("--allowedTools Read") && a.contains("--disallowedTools Bash"));
        assert!(!a.contains("--json-schema") && !a.contains("--model"));
    }

    #[test]
    fn parses_live_envelopes() {
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"{\"summary\":\"s\",\"clips\":[]}","total_cost_usd":0.0015,"usage":{"input_tokens":16,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":50},"structured_output":{"summary":"S","clips":[{"title":"t"}]}}"#;
        let p = parse(&RawOutput { code: Some(0), stdout: ok.into(), stderr: String::new(), output_file: None }).unwrap();
        assert_eq!(p.value.unwrap()["summary"], "S");
        assert_eq!(p.usage, Usage { input_tokens: Some(1116), output_tokens: Some(50), cost_usd: Some(0.0015) });

        // No structured_output (schema rejected): fall back to JSON inside `result`.
        let fallback = r#"{"is_error":false,"result":"Hasil:\n```json\n{\"summary\":\"R\",\"clips\":[]}\n```"}"#;
        let p = parse(&RawOutput { code: Some(0), stdout: fallback.into(), stderr: String::new(), output_file: None }).unwrap();
        assert_eq!(p.value.unwrap()["summary"], "R");

        let err = r#"{"is_error":true,"result":"Invalid API key · Please run /login"}"#;
        let e = parse(&RawOutput { code: Some(1), stdout: err.into(), stderr: String::new(), output_file: None }).unwrap_err();
        assert!(e.contains("/login"));
        let crash = parse(&RawOutput { code: Some(2), stdout: String::new(), stderr: "boom".into(), output_file: None }).unwrap_err();
        assert!(crash.contains("kode 2") && crash.contains("boom"));
    }
}
